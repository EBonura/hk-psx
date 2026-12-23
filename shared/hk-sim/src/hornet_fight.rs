//! Greenpath's Hornet as the actor runtime runs it: the boss tree's FSMs (hornet.rs) plus everything the original does natively
//! around them. Written from what the original does at the boundary, not from its code:
//!
//! - the **body**: `Hornet Boss 1`'s Rigidbody2D against the terrain, held in its arena by `ConstrainPosition`, and the
//!   bodies of the objects it throws;
//! - the **senses**: which of the tree's trigger volumes the Knight's body overlaps this step (`Ent::trig`), which sides of the
//!   body touched something (`CheckCollisionSide`), the sprite animators' completion and frame triggers;
//! - the **HealthManager and Recoil**: nail strikes against the boss's collider, `TOOK DAMAGE`, the recoil, `SetInvincible`;
//! - the **DamageHero** boxes of every active hurt object;
//! - the **death**: the corpse prefab's own FSM runs (it writes `hornet1Defeated` and ends by sending `HORNET LEAVE`);
//! - everything an action asked the engine for, as `Effect`s the caller carries out.
//!
//! The caller owns the sprite art, the sounds, the particles and the camera. See docs/FSM-V2-DESIGN.md 2.4.
use crate::fsm3_world::{flag, k, Ent};
use hk_format::fsm3::NONE8;
use crate::hornet::{corpse, fight, Boss};
use crate::hero_attack::AttackType;
use crate::{ActorHealth, EnemyParams, Hit, ONE};

/// Where the fight is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Not started: the tree runs (its Encounter waits for the Knight) and the boss cannot be hurt yet.
    Asleep,
    Fighting,
    /// Dead: the corpse tree runs.
    Dying,
    /// Over: nothing runs.
    Gone,
}

/// What an action asked of the engine. Object handles are the fight tree's; `corpse` effects come from the corpse tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A sound: the cooker's clip id, volume and pitch (Q16.16). `looped` is a voice the state owns.
    Audio { object: u8, clip: i32, volume: i32, pitch: i32, looped: bool },
    AudioStop { object: u8 },
    Music { cue: i32, delay: i32, transition: i32 },
    Snapshot { id: i32 },
    /// A particle emitter on an object: a burst of `emit` (emit > 0), or stopped.
    Particles { object: u8, on: bool, emit: i32 },
    /// A message to something outside the tree (the camera shaker, the gates, the dialogue box): the event id, the delay in
    /// ticks and the delivery mode.
    Message { object: u8, event: i32, ticks: i32, mode: i32 },
    /// A native component call: behaviour and method (cooked string ids) and the first argument.
    Call { object: u8, behaviour: i32, method: i32, arg: i32 },
    /// `DialogueBox.StartConversation`: the cooked id of the conversation's key.
    Conversation { id: i32 },
    /// A pooled object spawned at a place; `handle` is the tree handle the adapter gave it.
    Spawn { pool: i32, at: [i32; 2], handle: u8 },
    /// Pieces of a pool prefab (its tree handle) flung from `at` (`SpawnRandomObjectsV2`): `count` of them, each at a speed in
    /// `speed` (units a second, Q16) and an angle in `angle` (degrees, Q16, counter-clockwise from +x).
    Fling { prefab: i32, count: i32, at: [i32; 2], speed: [i32; 2], angle: [i32; 2] },
    /// `GameManager.FreezeMoment(kind)` (`SendMessage` or `CallMethodProper`): the world's hit stop of that type.
    FreezeMoment { kind: i32 },
    Destroy { object: u8 },
    /// `HeroController.RelinquishControl` / `RegainControl`.
    HeroControl { regain: bool },
    /// A PlayerData field of the tree's reserve changed (index into `HORNET_FIELDS`).
    Persist { field: u8, value: i32 },
    /// The Knight is hurt by an active DamageHero object, by this much, away from `from_x`.
    HeroHurt { damage: u8, from_x: i32 },
    /// The boss was hit and took damage; `hp` is what is left. `HealthManager.TakeDamage` answers every `attack` alike
    /// except that `SoulGain` is the nail's alone (and the effect it spawns: the nail's strike, `fireballHitPrefab` for a
    /// spell).
    Struck { hp: i32, attack: AttackType },
    /// The corpse sent `HORNET LEAVE`: the Cloak Corpse starts to fall.
    CloakLeaves,
    /// The arena's battle gates close on BG CLOSE and the port opens them on departure.
    GatesClose,
    GatesOpen,
    /// `EnemyKillShake` (average: false) or `AverageShake`.
    Shake { average: bool },
    /// The boss died: the corpse tree has been spawned.
    Died,
    /// Needle Tink places Block Hit v2 on the struck face of its trigger.
    Tink { bounds: [i32; 4] },
}

/// Object 8 is `Needle Tink`, the Needle's child (hk-fsm boss `hornet_inputs`). `Setup and Follow` moves it to the
/// Needle's parent and has it follow the Needle, which in the tree it does as the Needle's child; `Throw` turns its
/// collider on and `Throw Recover` and `Stun Start` off.
const NEEDLE_TINK: u8 = 8;

/// Index into the tree's PlayerData reserve, as cooked (`boss::HORNET_FIELDS`).
pub mod field {
    pub const HORNET_GREENPATH: u8 = 0;
    pub const HORNET1_DEFEATED: u8 = 1;
    pub const DISABLE_PAUSE: u8 = 2;
    pub const DREAMER_SCENE1: u8 = 3;
    pub const HAS_DASH: u8 = 4;
    pub const EQUIPPED_CHARM_15: u8 = 5;
}

/// HealthManager.NonFatalHit's evasionByHitRemaining, the IL literal 0.2 s, as for every other HealthManager
/// (false_knight.rs, gruz_mother.rs). Her serialized `invulnerableTime` (0, `fight::INVULNERABLE_TIME`) is read by nothing:
/// with it as the window one slash struck her on every tick it overlapped her, up to four hits a swing.
pub const INVULNERABLE_TICKS: u16 = 12;

/// A strike this tick: the hit's polygon and the direction (0 and 1 horizontal, 2 up, 3 down), with the damage it deals and
/// its `damages_enemy` `magnitudeMult` (Q16; `Recoil.RecoilByDirection` scales the recoil speed by it).
#[derive(Clone, Copy)]
pub struct Strike<'a> {
    pub polygon: &'a [[i32; 2]],
    pub kind: u8,
    pub damage: i32,
    pub facing: i32,
    pub magnitude: i32,
}

/// TinkEffect.OnTriggerEnter2D with useNailPosition off. The slash's
/// transform supplies the other coordinate. Return quarter turns and origin.
pub fn needle_spark(bounds: [i32; 4], nail: [i32; 2], kind: u8, facing: i32) -> (usize, [i32; 2]) {
    let [left, bottom, right, top] = bounds;
    let [x, y] = nail;
    match kind {
        2 => (1, [x, bottom.max(y)]),
        3 => (3, [x, top.min(y)]),
        _ if facing > 0 => (0, [left, y]),
        _ => (2, [right, y]),
    }
}

/// What the world gave the fight this tick.
pub struct Input<'a> {
    /// The Knight's feet, his hurt box (min x, min y, max x, max y) and the camera.
    pub hero: [i32; 2],
    pub hero_body: [i32; 4],
    pub camera: [i32; 3],
    /// Elapsed game and wall time, in Q16.16 ticks (65536 = one 60 Hz tick).
    pub dt_scaled: i32,
    pub dt_real: i32,
    pub strike: Option<Strike<'a>>,
    /// Thorns of Agony's strike this tick (`Thorn Hit`, attack type Generic, untagged); `kind` and `facing` are not read.
    pub thorns: Option<Strike<'a>>,
    /// Vengeful Spirit's ball this tick (attack type Spell, tag `Hero Spell`): its box as a polygon, `facing` its flight
    /// (`damages_enemy` `direction` 0 or 180); `kind` is not read.
    pub spell: Option<Strike<'a>>,
    /// The conversation the last `Effect::Conversation` started has finished.
    pub conversation_done: bool,
}

/// The fight in progress. Large (two trees with their object tables): the actor runtime keeps one, in the room module's data.
pub struct Fight {
    pub boss: Boss,
    pub phase: Phase,
    pub health: ActorHealth,
    params: EnemyParams,
    /// FSM-visible PlayerData as of the last step, to find what a pass wrote.
    pd_seen: [i32; 8],
    /// Bit per object: the Knight was inside its trigger last step.
    inside: u32,
    /// Contact sides of the body last step (bit 0 up, 1 right, 2 down, 3 left).
    contacts: u8,
    corpse_contacts: u8,
    /// Fixed-step accumulator: Unity's 50 Hz against this 60 Hz tick.
    fixed: u32,
    recoil_left: u16,
    recoil_direction: u8,
    /// Unsigned Q16 travel, sampled once for the fixed 50 Hz sweep.
    recoil_step: i32,
    /// Sweep captures collider offset and extents when the hit lands.
    recoil_box: [i32; 4],
    recoil_speed: i32,
    invincible: bool,
    /// Simulation ticks since `begin`.
    pub tick: u32,
    needle_overlap: bool,
    needle_wait: u8,
    /// The Knight's nail gets a recoil or pogo response. Only Struck grants SOUL.
    pub reached: bool,
}

const PD_FIELDS: usize = 8;
/// The bytes of the room's state block (host/code_modules.py `art_hornet`): a Fight lives there, in zeroed pool memory.
pub const STATE_BYTES: usize = 6144;

impl Fight {
    #[cfg_attr(target_arch = "mips", optimize(size))]
    pub const fn blank() -> Self {
        Self {
            boss: Boss::blank(),
            phase: Phase::Gone,
            health: ActorHealth::new(EnemyParams { health: 0, contact_damage: 0, evasion_ticks: 0, invincible: false, damage_override: false }),
            params: EnemyParams { health: 0, contact_damage: 0, evasion_ticks: 0, invincible: false, damage_override: false },
            pd_seen: [0; PD_FIELDS],
            inside: 0,
            contacts: 0,
            corpse_contacts: 0,
            fixed: 0,
            recoil_left: 0,
            recoil_direction: 0,
            recoil_step: 0,
            recoil_box: [0; 4],
            recoil_speed: 0,
            invincible: false,
            tick: 0,
            needle_overlap: false,
            needle_wait: 0,
            reached: false,
        }
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Lay a fight out. `defeated` is the saved `hornet1Defeated`: Hornet is gone for good (`DeactivateIfPlayerdataTrue`), and
    /// nothing runs.
    pub fn begin(&mut self, seed: u32, defeated: bool, pd: [i32; PD_FIELDS]) {
        // SAFETY: every field is plain data for which all-zero bytes are a valid value (null pointers, `Phase::Asleep`, empty
        // tables). Zeroing in place spares the stack a Fight-sized temporary.
        unsafe { core::ptr::write_bytes(self as *mut Self as *mut u8, 0, core::mem::size_of::<Self>()) };
        self.boss.bind(&fight::DATA);
        self.boss.env = crate::fsm3::Env::new();
        self.phase = Phase::Gone;
        if defeated {
            return;
        }
        self.params = EnemyParams {
            health: fight::HEALTH as i16,
            contact_damage: 0,
            evasion_ticks: INVULNERABLE_TICKS,
            invincible: false,
            damage_override: false,
        };
        self.health = ActorHealth::new(self.params);
        self.recoil_speed = fight::RECOIL_SPEED;
        self.boss.pd = pd;
        self.boss.init(seed);
        self.pd_seen = pd;
        self.phase = Phase::Asleep;
        // The first pass enters every active FSM's start state.
        self.boss.enter();
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// One 60 Hz tick.
    pub fn step(&mut self, input: &Input<'_>, count: usize, edge: &dyn Fn(usize) -> [i32; 4], sink: &mut impl FnMut(Effect)) {
        self.tick = self.tick.wrapping_add(1);
        self.reached = false;
        match self.phase {
            Phase::Gone => {}
            Phase::Dying => self.step_corpse(input, count, edge, sink),
            Phase::Asleep | Phase::Fighting => self.step_fight(input, count, edge, sink),
        }
    }

    // ---- the fight --------------------------------------------------------------------------------------------------

    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn step_fight(&mut self, input: &Input<'_>, count: usize, edge: &dyn Fn(usize) -> [i32; 4], sink: &mut impl FnMut(Effect)) {
        self.health.tick_flash();
        self.health.tick();
        let b = &mut self.boss;
        b.env.hero = [input.hero[0], input.hero[1], 0];
        b.env.camera = input.camera;
        b.env.dt_scaled = input.dt_scaled;
        b.env.dt_real = input.dt_real;
        // Unity's fixed step is 50 Hz: five steps in every six ticks.
        self.fixed += 50;
        let mut steps = 0;
        while self.fixed >= 60 {
            self.fixed -= 60;
            steps += 1;
        }
        let hero_body = input.hero_body;
        self.update_triggers(hero_body);
        self.count_animations();
        self.needle_contact(input.strike, sink);
        if let Some(s) = input.strike {
            self.strike(&s, sink);
        }
        if let Some(s) = input.thorns {
            self.receive(&s, AttackType::Generic, sink);
        }
        if let Some(s) = input.spell {
            self.spell(&s, sink);
        }
        if input.conversation_done {
            self.boss.tree().event(fight::FSM_ENCOUNTER, fight::EV_CONVO_FINISH);
        }
        // Physics (the body), then the contacts it reports, then the scripts.
        let contacts = self.move_body(steps != 0, count, edge);
        self.report_contacts(contacts);
        self.boss.step(steps);
        self.constrain();
        // A killing strike already replaced the tree. Blow's event and
        // string ids belong to the corpse even on this first tick.
        if self.phase == Phase::Dying {
            self.drain_corpse(sink);
        } else {
            self.drain(sink);
        }
        self.check_pd(sink);
        self.hurt_hero(hero_body, sink);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// The Knight against every trigger volume of the tree: entered, inside, left, as Unity's callbacks give them.
    fn update_triggers(&mut self, hero_body: [i32; 4]) {
        let polys = self.boss.data().polys;
        let w = &mut self.boss.world;
        for i in 0..w.n {
            let live = {
                let e = &w.ent[i as usize];
                e.on(flag::TRIGGER) && e.on(flag::COLLIDER) && w.active_in_hierarchy(i)
            };
            let now = live && touches(w, i, polys, hero_body);
            let was = self.inside & (1 << i) != 0;
            let mut t = 0;
            if now && !was {
                t |= 1;
            }
            if now {
                t |= 2;
            }
            if was && !now {
                t |= 4;
            }
            w.ent[i as usize].trig = t;
            if now {
                self.inside |= 1 << i;
            } else {
                self.inside &= !(1 << i);
            }
        }
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Sprite animators: `anim_left` runs down, and a clip's frame triggers raise `anim_event` as their frames show.
    fn count_animations(&mut self) {
        animate(&mut self.boss.world);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// The boss's Rigidbody2D against the terrain; returns the contact sides (bit 0 up, 1 right, 2 down, 3 left).
    fn move_body(&mut self, fixed_step: bool, count: usize, edge: &dyn Fn(usize) -> [i32; 4]) -> u8 {
        // Recoil.FixedUpdate translates the transform. The Rigidbody keeps
        // its own velocity, and a blocked sweep never resumes on later steps.
        if fixed_step && self.recoil_left != 0 {
            self.recoil_left -= 1;
            if self.recoil_step != 0 {
                let pos = &mut self.boss.world.ent[0].pos;
                let body = core::array::from_fn(|i| self.recoil_box[i] + pos[i & 1]);
                let direction = self.recoil_direction;
                let step = self.recoil_step;
                let d = crate::hero_attack::recoil_distance(body, direction, step, count, edge);
                pos[(direction & 1) as usize] += if direction < 2 { d } else { -d };
                if d < step {
                    self.recoil_step = 0;
                }
            }
        }
        body_step(&mut self.boss.world, self.contacts, count, edge)
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// `CheckCollisionSide(Enter)` is told about sides that just touched, `CheckCollisionSide` about all that touch.
    fn report_contacts(&mut self, now: u8) {
        let entered = now & !self.contacts;
        self.contacts = now;
        if entered != 0 {
            self.boss.env.contacts = entered;
            self.boss.tree().step(crate::fsm3::PH_COLLISION_ENTER);
        }
        if now != 0 {
            self.boss.env.contacts = now;
            self.boss.tree().step(crate::fsm3::PH_COLLISION_STAY);
        }
        self.boss.env.contacts = 0;
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// `ConstrainPosition`: the body stays between the arena's walls.
    fn constrain(&mut self) {
        let e = &mut self.boss.world.ent[0];
        let [lo, hi] = fight::ARENA_X;
        e.pos[0] = e.pos[0].clamp(lo, hi);
    }

    /// The box a hit must reach on her (her HealthManager's collider), while one can land: the box `receive` tests.
    pub fn hurt_box(&self) -> Option<[i32; 4]> {
        let e = self.boss.world.ent[0];
        (self.phase == Phase::Fighting && e.on(flag::COLLIDER) && self.boss.world.active_in_hierarchy(0))
            .then(|| world_box(&self.boss.world, 0))
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// level132:100264 TinkEffect is an enter callback with a quarter-second
    /// cooldown. NailSlash independently bounces on layer 17 even during stay.
    fn needle_contact(&mut self, nail: Option<Strike<'_>>, sink: &mut impl FnMut(Effect)) {
        self.needle_wait = self.needle_wait.saturating_sub(1);
        let was_inside = core::mem::take(&mut self.needle_overlap);
        let Some(s) = nail else { return };
        let w = &self.boss.world;
        let tink = &w.ent[NEEDLE_TINK as usize];
        if !tink.on(flag::COLLIDER) || !tink.on(flag::TRIGGER) || !w.active_in_hierarchy(NEEDLE_TINK) {
            return;
        }
        let bounds = world_box(w, NEEDLE_TINK);
        if crate::polygon_hits_box(s.polygon, bounds) {
            self.needle_overlap = true;
            self.reached = s.kind == 3;
            if !was_inside && self.needle_wait == 0 {
                self.needle_wait = 15;
                self.reached = true;
                sink(Effect::Shake { average: false });
                sink(Effect::Tink { bounds });
            }
        }
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// A nail strike against the boss's HealthManager.
    fn strike(&mut self, s: &Strike<'_>, sink: &mut impl FnMut(Effect)) {
        // level132's Encounter is on Hero Detector (13), which excludes Attack (17).
        // Its two Attack Detect children send ATTACKED only for the Hero Spell tag.
        let e = self.boss.world.ent[0];
        if self.phase == Phase::Dying || !e.on(flag::COLLIDER) || !self.boss.world.active_in_hierarchy(0) {
            return;
        }
        if !hit_reaches(&self.boss.world, s.polygon) {
            return;
        }
        self.reached = true;
        let direction = match s.kind {
            2 => 1, // up
            3 => 3, // down
            _ => if s.facing < 0 { 2 } else { 0 },
        };
        self.hit(s, direction, AttackType::Nail, sink);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Vengeful Spirit's ball. On the Encounter's `Attack Detect` box (a `Hero Spell` trigger) it sends `ATTACKED`, which in
    /// `Idle` starts the fight without the conversation; then it is a hit like any other (`receive`).
    fn spell(&mut self, s: &Strike<'_>, sink: &mut impl FnMut(Effect)) {
        if crate::polygon_hits_box(s.polygon, fight::ATTACK_DETECT) {
            self.boss.tree().event(fight::FSM_ENCOUNTER, fight::EV_ATTACKED);
        }
        self.receive(s, AttackType::Spell, sink);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// A hit that is not the nail's against the boss's collider: `HealthManager.Hit` takes it as it takes the nail's (the
    /// same `IsBlockingByDirection`, evasion and `TakeDamage`: `TOOK DAMAGE`, `RecoilByDirection` by the hit's cardinal and
    /// magnitude), without the nail's `SoulGain`. Neither Thorns' `Thorn Hit` (untagged) nor the ball (`Hero Spell`) is a
    /// `Nail Attack`, so the needle's TinkEffect ignores both. Only `spell` can alert the Encounter. The Knight takes no
    /// nail recoil from them (`reached` stays the nail's). Thorns' cardinal is the wedge's that reaches her (Hit R/U/L/D);
    /// the ball's is its `direction`, 0 or 180.
    fn receive(&mut self, s: &Strike<'_>, attack: AttackType, sink: &mut impl FnMut(Effect)) {
        let e = self.boss.world.ent[0];
        if self.phase == Phase::Dying || !e.on(flag::COLLIDER) || !self.boss.world.active_in_hierarchy(0) {
            return;
        }
        let b = world_box(&self.boss.world, 0);
        if !hit_reaches(&self.boss.world, s.polygon) {
            return;
        }
        let direction = if attack == AttackType::Spell {
            if s.facing < 0 { 2 } else { 0 }
        } else {
            let n = s.polygon.len() as i32;
            let at = s.polygon.iter().fold([0, 0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
            crate::thorns::cardinal(b[0] / 2 + b[2] / 2 - at[0], b[1] / 2 + b[3] / 2 - at[1])
        };
        self.hit(s, direction, attack, sink);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// RecoilByDirection rejects an active recoil and the prevented upward
    /// direction (1). A downward hit (3) still sweeps the captured collider.
    fn hit(&mut self, strike: &Strike<'_>, direction: u8, attack: AttackType, sink: &mut impl FnMut(Effect)) {
        let p = EnemyParams { invincible: self.invincible, ..self.params };
        match self.health.strike(p, strike.damage.clamp(0, 255) as u16) {
            Hit::Damaged | Hit::Killed => {
                self.phase = Phase::Fighting;
                if strike.magnitude != 0 && self.recoil_left == 0 && !(direction == 1 && fight::PREVENT_RECOIL_UP) {
                    // Time is subtracted after each 50 Hz translation.
                    self.recoil_left = ((fight::RECOIL_TIME * 50 + ONE - 1) / ONE) as u16;
                    self.recoil_direction = direction;
                    let speed = psx_math::int32::mul_shr_i32(strike.magnitude, self.recoil_speed, 16);
                    self.recoil_step = (speed.abs() + 25) / 50;
                    let b = world_box(&self.boss.world, 0);
                    let pos = self.boss.world.ent[0].pos;
                    self.recoil_box = core::array::from_fn(|i| b[i] - pos[i & 1]);
                }
                sink(Effect::Struck { hp: self.health.hp as i32, attack });
                // HealthManager.TakeDamage: `TOOK DAMAGE` to every FSM on the boss object, then, if she lives, `STUN DAMAGE`
                // to her `Stun Control` (the FSM HealthManager.Start found by that name), which counts toward her stagger.
                self.send_to_owner_fsms(0, fight::EV_TOOK_DAMAGE);
                if self.health.dead {
                    self.die(sink);
                } else {
                    self.boss.tree().event(fight::FSM_STUN_CONTROL, fight::EV_STUN_DAMAGE);
                }
            }
            Hit::Blocked | Hit::Ignored => {}
        }
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn send_to_owner_fsms(&mut self, object: u8, event: u8) {
        for (f, &o) in fight::OWNERS.iter().enumerate() {
            if o == object {
                self.boss.tree().event(f as u8, event);
            }
        }
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// `HealthManager.Die`: the boss object goes, and the corpse prefab is spawned where it stood. The corpse tree takes over
    /// the one tree's memory: nothing of the fight outlives her.
    fn die(&mut self, sink: &mut impl FnMut(Effect)) {
        let at = self.boss.world.world_of(0).0;
        let facing = self.boss.world.ent[0].scale[0];
        let mut pd = self.boss.pd;
        pd[field::DISABLE_PAUSE as usize] = 0;
        self.phase = Phase::Dying;
        self.boss.bind(&corpse::DATA);
        self.boss.pd = pd;
        self.boss.init(self.tick ^ 0x484f_524e);
        // Hornet faces the way she was facing; the corpse's own FSM flings her.
        self.boss.world.ent[0].pos = at;
        self.boss.world.ent[0].scale[0] = facing;
        self.pd_seen = pd;
        self.boss.enter();
        sink(Effect::Died);
    }

    /// The corpse tree's scene objects (drawn while she is dying).
    #[inline(always)]
    pub fn corpse_world(&self) -> &crate::fsm3_world::World {
        &self.boss.world
    }
    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// The corpse's Control state (for tests and the debug overlay).
    pub fn corpse_state(&mut self) -> u8 {
        self.boss.tree().state(0)
    }

    // ---- the corpse -------------------------------------------------------------------------------------------------

    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn step_corpse(&mut self, input: &Input<'_>, count: usize, edge: &dyn Fn(usize) -> [i32; 4], sink: &mut impl FnMut(Effect)) {
        let c = &mut self.boss;
        c.env.hero = [input.hero[0], input.hero[1], 0];
        c.env.camera = input.camera;
        c.env.dt_scaled = input.dt_scaled;
        c.env.dt_real = input.dt_real;
        self.fixed += 50;
        let mut steps = 0;
        while self.fixed >= 60 {
            self.fixed -= 60;
            steps += 1;
        }
        animate(&mut self.boss.world);
        let now = body_step(&mut self.boss.world, self.corpse_contacts, count, edge);
        let entered = now & !self.corpse_contacts;
        self.corpse_contacts = now;
        if entered != 0 {
            self.boss.env.contacts = entered;
            self.boss.tree().step(crate::fsm3::PH_COLLISION_ENTER);
        }
        if now != 0 {
            self.boss.env.contacts = now;
            self.boss.tree().step(crate::fsm3::PH_COLLISION_STAY);
        }
        self.boss.env.contacts = 0;
        self.boss.step(steps);
        self.drain_corpse(sink);
        self.check_pd(sink);
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn drain_corpse(&mut self, sink: &mut impl FnMut(Effect)) {
        // The corpse's own events and requests: it sends `HORNET LEAVE` to the Cloak Corpse, plays sounds, flings pieces.
        let n = self.boss.world.req_n as usize;
        for i in 0..n {
            let r = self.boss.world.req[i];
            let (kind, object) = (r[0] as u8, (r[0] >> 8) as u8);
            if kind == k::MESSAGE && r[1] == corpse::EV_HORNET_LEAVE as i32 {
                sink(Effect::CloakLeaves);
                // Keep the port's single release on departure. HORNET KILLED
                // is the needle's cleanup event, not a gate or pickup signal.
                sink(Effect::GatesOpen);
                self.phase = Phase::Gone;
            } else if kind == k::MESSAGE && (r[1] == corpse::EV_ENEMY_KILL_SHAKE as i32 || r[1] == corpse::EV_AVERAGE_SHAKE as i32) {
                sink(Effect::Shake { average: r[1] == corpse::EV_AVERAGE_SHAKE as i32 });
            } else if kind == k::SPAWN {
                // `Blow`'s `CreateObject White Wave`.
                sink(Effect::Spawn { pool: r[1], at: [r[2], r[3]], handle: NONE8 });
            } else if kind == k::SPAWN_RANDOM {
                fling(&self.boss.world, i, sink);
            } else {
                map_request(r, sink, object, corpse::S_FREEZE_MOMENT);
            }
        }
        self.boss.world.req_n = 0;
    }

    // ---- requests and PlayerData ------------------------------------------------------------------------------------

    #[cfg_attr(target_arch = "mips", optimize(size))]
    fn drain(&mut self, sink: &mut impl FnMut(Effect)) {
        let n = self.boss.world.req_n as usize;
        for i in 0..n {
            let r = self.boss.world.req[i];
            let (kind, object, flags) = (r[0] as u8, (r[0] >> 8) as u8, (r[0] >> 16) as u8);
            if kind == k::INVINCIBLE {
                // SetInvincible [on, from direction]: the HealthManager's flag (the direction filter is the strike's).
                self.invincible = flags & 1 != 0;
            } else if kind == k::MESSAGE && r[1] == fight::EV_BG_CLOSE as i32 {
                sink(Effect::GatesClose);
            } else if kind == k::MESSAGE && r[1] == fight::EV_ENEMY_KILL_SHAKE as i32 {
                sink(Effect::Shake { average: false });
            } else if kind == k::RECOIL {
                self.recoil_speed = r[1];
            } else if kind == k::SPAWN {
                let handle = self.spawn(r[1], [r[2], r[3]]);
                sink(Effect::Spawn { pool: r[1], at: [r[2], r[3]], handle });
            } else if kind == k::SPAWN_RANDOM {
                fling(&self.boss.world, i, sink);
            } else if kind == k::DESTROY {
                if let Some(e) = self.boss.world.get_mut(object) {
                    e.set(flag::ACTIVE, false);
                }
                let mut tree = self.boss.tree();
                crate::fsm3b::object::sync_tree(&mut tree);
                sink(Effect::Destroy { object });
            } else {
                map_request(r, sink, object, fight::S_FREEZE_MOMENT);
            }
        }
        self.boss.world.req_n = 0;
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Give a pooled object a free slot of the tree's table: the first inactive object the tree never uses by name.
    fn spawn(&mut self, _pool: i32, at: [i32; 2]) -> u8 {
        let w = &mut self.boss.world;
        w.spawned = NONE8;
        let _ = at;
        w.spawned
    }

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Fields of the PlayerData reserve the pass wrote.
    fn check_pd(&mut self, sink: &mut impl FnMut(Effect)) {
        let (now, seen) = (self.boss.pd, &mut self.pd_seen);
        for f in 0..PD_FIELDS {
            if now[f] != seen[f] {
                seen[f] = now[f];
                sink(Effect::Persist { field: f as u8, value: now[f] });
            }
        }
    }

    // ---- the Knight ---------------------------------------------------------------------------------------------------

    #[cfg_attr(target_arch = "mips", optimize(size))]
    /// Every active DamageHero object of the tree against the Knight.
    fn hurt_hero(&mut self, hero_body: [i32; 4], sink: &mut impl FnMut(Effect)) {
        let polys = self.boss.data().polys;
        let w = &self.boss.world;
        for i in 0..w.n {
            let e = &w.ent[i as usize];
            if e.damage == 0 || !e.on(flag::COLLIDER) || !w.active_in_hierarchy(i) {
                continue;
            }
            if touches(w, i, polys, hero_body) {
                sink(Effect::HeroHurt { damage: e.damage, from_x: w.world_of(i).0[0] });
                return;
            }
        }
    }
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// Object 0's Rigidbody2D against the terrain: its velocity (units a second, set by the FSMs) and gravity scale, the collider
/// it has now. Returns the contact sides (bit 0 up, 1 right, 2 down, 3 left). A kinematic body moves by its velocity alone.
///
/// A sweep of its own rather than `Player::step`: the Knight's solver is a four-kilobyte instantiation per terrain closure,
/// which the resident image has no room for, and a boss only needs the walls, the floor and the ceiling. The rules are
/// the Knight's: vertical edges are walls, any other edge holds from above and from below, with the same lip.
fn body_step(w: &mut crate::fsm3_world::World, was: u8, count: usize, edge: &dyn Fn(usize) -> [i32; 4]) -> u8 {
    let e: Ent = w.ent[0];
    if !e.on(flag::ACTIVE) {
        return 0;
    }
    if e.on(flag::KINEMATIC) || !e.on(flag::BODY) {
        let ent = &mut w.ent[0];
        if ent.on(flag::KINEMATIC) {
            ent.pos[0] += ent.vel[0] / 60;
            ent.pos[1] += ent.vel[1] / 60;
        }
        return 0;
    }
    let (bw, bh) = (e.box_size[0].max(ONE / 8), e.box_size[1].max(ONE / 8));
    let (cx, cy) = (e.box_offset[0], e.box_offset[1]);
    let (half, bottom, top) = (bw / 2, cy - bh / 2, cy + bh / 2);
    let (ox, oy) = (e.pos[0] + cx, e.pos[1]);
    // A trigger touches no terrain: her air dash ends where its state says (`Floor Y`, `Roof Y`, the two wall lines).
    let count = if e.on(flag::TRIGGER) { 0 } else { count };
    let vx = e.vel[0];
    let gravity = psx_math::int32::mul_shr_i32(e.gravity, 60 * ONE, 16);
    let vy = (e.vel[1] - gravity / 60).max(-100 * ONE);
    let mut nx = ox + vx / 60;
    const LIP: i32 = ONE / 20;
    let lip = if was & 4 != 0 { LIP } else { 32 };
    let mut contacts = 0u8;
    for i in 0..count {
        let [x0, y0, x1, y1] = edge(i);
        if y0 == y1 || x0 != x1 || oy + top <= y0.min(y1) + 32 || oy + bottom >= y0.max(y1) - lip {
            continue;
        }
        if nx > ox && ox + half <= x0 && nx + half > x0 {
            nx = x0 - half;
            contacts |= 2;
        }
        if nx < ox && ox - half >= x0 && nx - half < x0 {
            nx = x0 + half;
            contacts |= 8;
        }
    }
    let mut ny = oy + vy / 60;
    let mut vy = vy;
    for i in 0..count {
        let [x0, y0, x1, y1] = edge(i);
        if x0 == x1 || nx + half <= x0.min(x1) + 32 || nx - half >= x0.max(x1) - 32 {
            continue;
        }
        let height = |x: i32| {
            if y0 == y1 {
                y0
            } else {
                y0 + crate::fixed::mul_div_i32(x.clamp(x0.min(x1), x0.max(x1)) - x0, y1 - y0, x1 - x0)
            }
        };
        let (old_surface, surface) = (height(ox), height(nx));
        // Depenetration, as Box2D's position solver does in the original: a collider set while the body rests
        // (Hard Land's SetBoxCollider2DSizeVector to the Idle box, one tick after Land Y's SetPosition to Floor Y,
        // which is the A Dash box's resting height) leaves the box's bottom inside the floor. The sweep below only
        // holds a body that starts above the surface, so lift a body that straddles a floor edge by no more than
        // half its height (a deeper overlap is a ceiling, not a floor).
        if oy + bottom < old_surface - ONE / 20 && oy + bottom + bh / 2 >= old_surface && oy + top > old_surface {
            ny = ny.max(surface - bottom);
            vy = vy.max(0);
            contacts |= 4;
            continue;
        }
        if ny < oy && oy + bottom >= old_surface - ONE / 20 && ny + bottom <= surface {
            ny = surface - bottom;
            vy = 0;
            contacts |= 4;
        }
        if ny > oy && oy + top <= old_surface && ny + top >= surface {
            ny = surface - top;
            vy = 0;
            contacts |= 1;
        }
    }
    // Resting on the floor: gravity's small step keeps the body in contact.
    if was & 4 != 0 && !e.on(flag::TRIGGER) && contacts & 5 == 0 && e.vel[1] <= 0 && vy <= 0 && ny >= oy - 2 {
        contacts |= 4;
    }
    let ent = &mut w.ent[0];
    ent.pos[0] = nx - cx;
    ent.pos[1] = ny;
    ent.vel[1] = vy;
    if contacts & 10 != 0 {
        ent.vel[0] = 0;
    }
    contacts
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// One tick of every sprite animator of a tree: the clip's clock (`clip_from` counts the ticks since it started), the frame
/// triggers it passes and the end of a clip that ends.
fn animate(w: &mut crate::fsm3_world::World) {
    for i in 0..w.n {
        let info = {
            let e = &w.ent[i as usize];
            if e.clip == crate::fsm3_world::NO_CLIP || e.frame >= 0 {
                continue;
            }
            w.clip_info(i, e.clip)
        };
        let e = &mut w.ent[i as usize];
        if let Some(c) = info {
            if c.trig.contains(&e.clip_from) {
                e.anim_event = true;
            }
            e.clip_from = if !c.once && e.clip_from + 1 >= c.len { 0 } else { e.clip_from.saturating_add(1) };
        }
        if e.anim_left != 0 && e.anim_left != 0xffff {
            e.anim_left -= 1;
        }
    }
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// `SpawnRandomObjectsV2`'s three records from `i` on (fsm3_world `k::SPAWN_RANDOM`) as one fling: only the first record of the
/// three makes an effect, and a run cut short by a full queue makes none.
fn fling(w: &crate::fsm3_world::World, i: usize, sink: &mut impl FnMut(Effect)) {
    let n = w.req_n as usize;
    if (w.req[i][0] >> 16) as u8 != 0 || i + 2 >= n {
        return;
    }
    let (a, b, c) = (w.req[i], w.req[i + 1], w.req[i + 2]);
    sink(Effect::Fling { prefab: a[1], count: a[2], at: [a[3], b[3]], speed: [b[1], b[2]], angle: [c[1], c[2]] });
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// The requests with nothing of the fight's state in them become effects as they are. `freeze` is the tree's string id of
/// `FreezeMoment`.
fn map_request(r: [i32; 4], sink: &mut impl FnMut(Effect), object: u8, freeze: i32) {
    let (kind, flags) = (r[0] as u8, (r[0] >> 16) as u8);
    let (a, b, c) = (r[1], r[2], r[3]);
    if kind == k::AUDIO {
        sink(Effect::Audio { object, clip: a, volume: b, pitch: c, looped: flags & 2 != 0 });
    } else if kind == k::AUDIO_STOP {
        sink(Effect::AudioStop { object });
    } else if kind == k::MUSIC {
        sink(Effect::Music { cue: a, delay: b, transition: c });
    } else if kind == k::SNAPSHOT {
        sink(Effect::Snapshot { id: a });
    } else if kind == k::PARTICLES {
        sink(Effect::Particles { object, on: flags & 1 != 0, emit: a });
    } else if kind == k::MESSAGE {
        sink(Effect::Message { object, event: a, ticks: b, mode: flags as i32 });
    } else if kind == k::CONVERSATION {
        sink(Effect::Conversation { id: a });
    } else if kind == k::HERO {
        sink(Effect::HeroControl { regain: flags & 1 != 0 });
    } else if kind == k::CALL {
        sink(if b == freeze { Effect::FreezeMoment { kind: c } } else { classify_call(object, a, b, c) });
    }
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// A native component call by the names the cooker gave the behaviour and method: the fight's string ids (the corpse's table
/// has the same names under its own ids; of its calls only `FreezeMoment`, tested by `map_request`, is anything here).
fn classify_call(object: u8, behaviour: i32, method: i32, arg: i32) -> Effect {
    if behaviour == fight::S_HERO_CONTROLLER && method == fight::S_RELINQUISH_CONTROL {
        Effect::HeroControl { regain: false }
    } else if behaviour == fight::S_HERO_CONTROLLER && method == fight::S_REGAIN_CONTROL {
        Effect::HeroControl { regain: true }
    } else if behaviour == fight::S_DIALOGUE_BOX && method == fight::S_START_CONVERSATION {
        Effect::Conversation { id: arg }
    } else {
        Effect::Call { object, behaviour, method, arg }
    }
}

/// Where the point `p` of an object's collider stands: scaled, turned and placed as the object is.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
fn place((pos, scale, rot): ([i32; 3], [i32; 2], i32), p: [i32; 2]) -> [i32; 2] {
    let (x, y) = (mul(p[0], scale[0]), mul(p[1], scale[1]));
    if rot == 0 {
        return [pos[0] + x, pos[1] + y];
    }
    let (sin, cos) = crate::fsm3_world::sincos(rot);
    [pos[0] + mul(x, cos) - mul(y, sin), pos[1] + mul(x, sin) + mul(y, cos)]
}

/// The corners of a box collider whose object stands `at`, turned with it (the air dash turns her whole body along its flight).
#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
fn corners(e: &Ent, at: ([i32; 3], [i32; 2], i32)) -> [[i32; 2]; 4] {
    let (o, h) = (e.box_offset, [e.box_size[0] / 2, e.box_size[1] / 2]);
    [[-h[0], -h[1]], [h[0], -h[1]], [h[0], h[1]], [-h[0], h[1]]].map(|c| place(at, [o[0] + c[0], o[1] + c[1]]))
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// The world bounds of object `i`'s box collider.
fn world_box(w: &crate::fsm3_world::World, i: u8) -> [i32; 4] {
    bounds(&corners(&w.ent[i as usize], w.world_of(i)))
}

#[cfg_attr(target_arch = "mips", optimize(size))]
#[inline(never)]
fn bounds(corners: &[[i32; 2]; 4]) -> [i32; 4] {
    corners.iter().fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, p| {
        [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
    })
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// Whether a hit's polygon reaches her box: tested in the box's own frame, where it is upright.
#[inline(never)]
fn hit_reaches(w: &crate::fsm3_world::World, polygon: &[[i32; 2]]) -> bool {
    let e = &w.ent[0];
    let (at, rot) = (e.pos, e.rot);
    let upright = bounds(&corners(e, (at, e.scale, 0)));
    if rot == 0 {
        return crate::polygon_hits_box(polygon, upright);
    }
    let mut turned = [[0i32; 2]; 16];
    let n = polygon.len().min(16);
    for (q, p) in turned.iter_mut().zip(&polygon[..n]) {
        *q = place((at, [ONE; 2], -rot), [p[0] - at[0], p[1] - at[1]]);
    }
    crate::polygon_hits_box(&turned[..n], upright)
}

#[cfg_attr(target_arch = "mips", optimize(size))]
/// Object `i`'s collider against the world box `b` (the Knight's body): a polygon collider as its polygon, a circle as a
/// circle, any other as its box, each turned as the object is.
fn touches(w: &crate::fsm3_world::World, i: u8, polys: &[(u8, &[[i32; 2]])], b: [i32; 4]) -> bool {
    let e = &w.ent[i as usize];
    let at = w.world_of(i);
    if e.on(flag::ROUND) {
        // The nearest point of `b` to the centre within the radius. Unity scales a circle by its larger axis; the boss
        // trees' circles sit under uniform scales, so the box's width is the diameter.
        let c = place(at, e.box_offset);
        let r = mul(e.box_size[0], at.1[0].abs()) / 2;
        let (dx, dy) = (c[0].clamp(b[0], b[2]) - c[0], c[1].clamp(b[1], b[3]) - c[1]);
        if dx.abs() > r || dy.abs() > r {
            return false;
        }
        return psx_math::Wide::mul(dx, dx).mul_add(dy, dy).mul_sub(r, r).is_negative();
    }
    let Some(&(_, poly)) = polys.iter().find(|p| p.0 == i) else {
        let c = corners(e, at);
        return overlap(bounds(&c), b) && (at.2 == 0 || crate::combat::polygon_hits_box(&c, b));
    };
    // Mirroring is a negative world scale: the points flip with it, as the box's offset does.
    let mut pts = [[0i32; 2]; 16];
    let n = poly.len().min(16);
    for (q, p) in pts.iter_mut().zip(&poly[..n]) {
        *q = place(at, *p);
    }
    crate::combat::polygon_hits_box(&pts[..n], b)
}

#[cfg_attr(target_arch = "mips", optimize(size))]
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[cfg_attr(target_arch = "mips", optimize(size))]
fn mul(a: i32, b: i32) -> i32 {
    psx_math::int32::mul_shr_i32(a, b, 16)
}

#[cfg(test)]
mod collider_tests {
    //! Hornet's polygon and circle colliders against the Knight's body box, at places the original's shapes do and do not
    //! reach. Distances are hundredths of a unit from Hornet's origin (handle 0), which stands at (10, 10).
    use super::*;
    use crate::fsm3_world::World;

    const NEEDLE: u8 = 7;
    const SPHERE_RANGE: u8 = 4;
    const SPHERE_BALL: u8 = 9;
    const A_DASH_RANGE: u8 = 11;
    const HIT_GDASH: u8 = 17;
    const HIT_ADASH: u8 = 18;
    const AT: i32 = 10 * ONE;

    fn c(v: i32) -> i32 {
        v * ONE / 100
    }
    /// Hornet facing left (her sprite's own way, scale +1) or right (mirrored, scale -1).
    fn world(mirrored: bool) -> World {
        let mut w = World::new();
        w.load(&fight::ENTS);
        w.ent[0].pos = [AT, AT, 0];
        w.ent[0].scale[0] = if mirrored { -ONE } else { ONE };
        w
    }
    /// The Knight's body, half a unit wide and a unit and a half tall, its lower left corner at (x, y) from Hornet.
    fn knight(x: i32, y: i32) -> [i32; 4] {
        [AT + c(x), AT + c(y), AT + c(x + 50), AT + c(y + 150)]
    }
    fn hits(mirrored: bool, h: u8, body: [i32; 4]) -> bool {
        touches(&world(mirrored), h, fight::DATA.polys, body)
    }

    fn ready_hornet() -> Fight {
        let mut f = Fight::blank();
        f.begin(1, false, [0; 8]);
        let e = &mut f.boss.world.ent[0];
        e.flags = (e.flags | flag::ACTIVE | flag::BODY | flag::COLLIDER) & !flag::KINEMATIC;
        e.pos = [AT, AT, 0];
        e.gravity = 0;
        e.vel = [6 * ONE, 0];
        e.scale = [ONE, ONE];
        e.box_size = [ONE, 2 * ONE];
        e.box_offset = [0, 0];
        f
    }

    fn struck_hornet(kind: u8, facing: i32) -> Fight {
        let mut f = ready_hornet();
        let polygon = [[AT - ONE, AT - ONE], [AT + ONE, AT - ONE], [AT, AT + ONE]];
        let hit = Strike { polygon: &polygon, kind, damage: 5, facing, magnitude: ONE };
        f.strike(&hit, &mut |_| {});
        assert_eq!(f.health.hp, 220);
        f
    }

    #[test]
    fn a_horizontal_hit_keeps_the_boss_velocity_and_uses_each_fixed_step() {
        for facing in [-1, 1] {
            let mut f = struck_hornet(0, facing);
            assert_eq!(f.recoil_left, 8);
            let mut x = AT;
            for tick in 0..12 {
                let fixed = tick % 6 != 0;
                f.move_body(fixed, 0, &|_| unreachable!());
                x += 6 * ONE / 60;
                if fixed && tick < 10 {
                    x += facing * 19661;
                }
                assert_eq!(f.boss.world.ent[0].pos[0], x);
                assert_eq!(f.boss.world.ent[0].vel[0], 6 * ONE);
            }
            assert_eq!(f.recoil_left, 0);
        }
    }

    #[test]
    fn a_wall_stops_recoil_using_the_collider_captured_on_hit() {
        let mut f = struck_hornet(1, -1);
        let e = &mut f.boss.world.ent[0];
        e.vel[0] = 0;
        e.box_size[0] = ONE / 4;
        let wall = AT - ONE / 2 - ONE / 8;
        f.move_body(true, 1, &|_| [wall, AT - ONE, wall, AT + ONE]);
        assert_eq!(f.boss.world.ent[0].pos[0], AT - ONE / 8);
        f.move_body(true, 0, &|_| unreachable!());
        assert_eq!(f.boss.world.ent[0].pos[0], AT - ONE / 8);
        f.begin(2, false, [0; 8]);
        assert_eq!(f.recoil_left, 0);
        assert_eq!(f.health.hp, 225);
    }

    #[test]
    fn an_up_slash_does_not_arrest_horizontal_motion() {
        assert!(fight::PREVENT_RECOIL_UP);
        let mut f = struck_hornet(2, 1);
        f.move_body(true, 0, &|_| unreachable!());
        assert_eq!(f.boss.world.ent[0].pos[0], AT + 6 * ONE / 60);
        assert_eq!(f.recoil_left, 0);
    }

    #[test]
    fn alternate_nail_recoils_like_the_first_horizontal_slash() {
        for facing in [-1, 1] {
            let primary = struck_hornet(0, facing);
            let alternate = struck_hornet(1, facing);
            assert_ne!(primary.recoil_step, 0);
            assert_eq!(alternate.recoil_direction, primary.recoil_direction);
            assert_eq!(alternate.recoil_step, primary.recoil_step);
        }
    }

    #[test]
    fn thorns_above_the_boss_push_her_down() {
        let mut f = ready_hornet();
        let polygon = [[AT - ONE / 4, AT + ONE], [AT + ONE / 4, AT + ONE], [AT, AT + ONE / 2]];
        let hit = Strike { polygon: &polygon, kind: 0, damage: 5, facing: 0, magnitude: ONE };
        f.receive(&hit, AttackType::Generic, &mut |_| {});
        assert_eq!(f.recoil_direction, 3);
        f.move_body(true, 0, &|_| unreachable!());
        assert_eq!(f.boss.world.ent[0].pos[1], AT - 19661);
    }

    #[test]
    fn down_slash_translates_on_fixed_steps_without_changing_body_velocity() {
        for facing in [-1, 1] {
            let mut f = struck_hornet(3, facing);
            assert_eq!(f.recoil_direction, 3);
            assert_eq!(f.recoil_left, 8);
            let mut y = AT;
            for tick in 0..12 {
                let fixed = tick % 6 != 0;
                f.move_body(fixed, 0, &|_| unreachable!());
                if fixed && tick < 10 {
                    y -= 19661;
                }
                let e = &f.boss.world.ent[0];
                assert_eq!(e.pos[1], y);
                assert_eq!(&e.vel[..2], &[6 * ONE, 0]);
            }
            assert_eq!(f.recoil_left, 0);
        }
    }

    #[test]
    fn downward_sweep_hits_floor_with_original_bounds_and_never_resumes() {
        let mut f = struck_hornet(3, 1);
        f.boss.world.ent[0].box_size[1] = ONE / 2;
        let floor = AT - ONE - ONE / 8;
        f.move_body(true, 1, &|_| [AT - ONE, floor, AT + ONE, floor]);
        assert_eq!(f.boss.world.ent[0].pos[1], AT - ONE / 8);
        for _ in 0..7 {
            f.move_body(true, 0, &|_| unreachable!());
        }
        assert_eq!(f.boss.world.ent[0].pos[1], AT - ONE / 8);
        assert_eq!(f.recoil_left, 0);
    }

    /// Land Y puts her pivot at Floor Y (27.55), where the A Dash box rests; Hard Land then sets the Idle box, whose bottom
    /// is 0.98 inside Fungus1_04's floor (26.984: her standing pivot 28.531 less the Idle box's 1.547). The floor has to
    /// lift her to the Idle standing height, not let her fall to the floor collider's lower edge.
    #[test]
    fn a_box_swap_inside_the_floor_lifts_her_onto_it() {
        const FLOOR: i32 = 1768424; // 26.984
        let floor = |_: usize| [0, FLOOR, 100 * ONE, FLOOR];
        let mut w = world(false);
        let e = &mut w.ent[0];
        e.flags = (e.flags | flag::ACTIVE | flag::BODY) & !flag::KINEMATIC;
        e.pos[1] = 1805517; // Floor Y
        e.box_size = [58635, 168078]; // Box Size Idle
        e.box_offset = [7868, -17337]; // Box Off Idle
        e.vel = [0, 0];
        let c = body_step(&mut w, 4, 1, &floor);
        assert!(c & 4 != 0, "contacts {c}");
        let standing = FLOOR - (-17337 - 168078 / 2);
        assert!((w.ent[0].pos[1] - standing).abs() < ONE / 64, "y {} want {standing}", w.ent[0].pos[1]);
        assert!((w.ent[0].pos[1] - 1869803).abs() < ONE / 32);
        // And she stays there on the following ticks (Idle, at rest).
        for _ in 0..30 {
            body_step(&mut w, 4, 1, &floor);
        }
        assert!((w.ent[0].pos[1] - standing).abs() < ONE / 64, "y {} after 30 ticks", w.ent[0].pos[1]);
    }

    #[test]
    fn the_table_carries_the_shapes() {
        let handles = fight::POLYS.map(|p| p.0);
        assert_eq!(handles, [NEEDLE, A_DASH_RANGE, HIT_GDASH, HIT_ADASH]);
        assert_eq!(fight::POLYS[1].1.len(), 8);
        for h in [SPHERE_RANGE, SPHERE_BALL] {
            assert!(fight::ENTS[h as usize].flags & flag::ROUND != 0);
        }
        for h in [NEEDLE, SPHERE_BALL, HIT_GDASH, HIT_ADASH] {
            assert_eq!(fight::ENTS[h as usize].damage, 1);
            assert!(fight::ENTS[h as usize].box_size[0] > 0);
        }
    }

    #[test]
    fn the_needle_tink_is_the_needles_trigger_child() {
        // `Needle Tink`: a 3.2466 by 0.2511 trigger box under the Needle, its collider off until `Throw`.
        let e = &fight::ENTS[NEEDLE_TINK as usize];
        assert_eq!(e.parent, NEEDLE);
        assert!(e.flags & flag::TRIGGER != 0 && e.flags & flag::COLLIDER == 0);
        assert_eq!((e.box_size[0] / 64, e.box_size[1] / 64), (3324, 257));
    }

    #[test]
    fn needle_reaches_the_way_she_faces() {
        // The needle runs from her hand (x 0.94) to its point (x -1.54), at chest height.
        assert!(hits(false, NEEDLE, knight(-150, -75)));
        assert!(!hits(false, NEEDLE, knight(100, -75)));
        assert!(hits(true, NEEDLE, knight(100, -75)));
        assert!(!hits(true, NEEDLE, knight(-150, -75)));
        // Above the thin point: inside the needle's box, outside the needle.
        assert!(!hits(false, NEEDLE, knight(-150, 5)));
        assert!(hits(false, NEEDLE, knight(-150, -10)));
    }

    /// Thrown, the needle is no longer her child and flies point first: `FaceAngleV2` turns it by its heading plus 180, so a
    /// throw to the right is the same polygon half a turn round.
    #[test]
    fn a_needle_thrown_right_points_right() {
        let thrown = |rot: i32, body| {
            let mut w = world(true);
            let e = &mut w.ent[NEEDLE as usize];
            (e.parent, e.pos, e.scale, e.rot) = (NONE8, [AT, AT, 0], [ONE, ONE], rot * ONE);
            touches(&w, NEEDLE, fight::DATA.polys, body)
        };
        // The point reaches 1.82 ahead, the butt 0.66 behind.
        assert!(thrown(0, knight(-200, -75)) && !thrown(0, knight(100, -75)));
        assert!(thrown(180, knight(150, -75)) && !thrown(180, knight(-150, -75)));
    }

    /// The air dash turns her along its flight (`FaceAngle`, heading plus 180; to the right she is flipped on y as well), her
    /// own box and `Hit ADash` with her.
    #[test]
    fn the_air_dash_strikes_along_its_flight() {
        let dash = |heading: i32, flip: bool| {
            let mut w = world(false);
            (w.ent[0].rot, w.ent[0].scale[1]) = ((heading + 180) * ONE, if flip { -ONE } else { ONE });
            w.ent[0].box_size = [95683, 67174]; // Box Size ADash
            w.ent[0].box_offset = [6685, 0];
            w
        };
        let tip = |w: &World, x, y| touches(w, HIT_ADASH, fight::DATA.polys, [AT + c(x) - 512, AT + c(y) - 512, AT + c(x) + 512, AT + c(y) + 512]);
        // The sliver's point is (-2.15, -0.35) from her: straight down that is (0.35, -2.15) flying left, mirrored flying right.
        assert!(tip(&dash(270, false), 33, -200) && !tip(&dash(270, false), -200, -33));
        assert!(tip(&dash(270, true), -33, -200));
        // 45 degrees down to the left, and to the right.
        assert!(tip(&dash(225, false), -115, -163) && tip(&dash(315, true), 115, -163));
        assert!(!tip(&dash(225, false), -205, -34));
        // A nail reaches the end of her turned box where the upright one would leave a gap, and not the corner it left.
        let nail = |w: &World, x, y| hit_reaches(w, &[[AT + c(x - 4), AT + c(y - 4)], [AT + c(x + 4), AT + c(y - 4)], [AT + c(x), AT + c(y + 4)]]);
        let down = dash(270, false);
        assert!(nail(&down, 0, 60) || nail(&down, 0, -60));
        assert!(!nail(&down, 70, 0) && !nail(&down, -70, 0));
        let slant = dash(225, false);
        assert!(!nail(&slant, 75, -40), "the bounds hold this corner, the box does not");
    }

    /// `Fire` makes her collider a trigger: the dash passes terrain and stops at `Floor Y`.
    #[test]
    fn a_dashing_hornet_passes_terrain() {
        let mut f = ready_hornet();
        f.boss.world.ent[0].set(flag::TRIGGER, true);
        f.boss.world.ent[0].vel = [0, -30 * ONE];
        for _ in 0..60 {
            assert_eq!(body_step(&mut f.boss.world, 0, 1, &|_| [0, AT - 2 * ONE, 100 * ONE, AT - 2 * ONE]), 0);
        }
        assert!(f.boss.world.ent[0].pos[1] <= AT - 29 * ONE);
    }

    #[test]
    fn dash_hitboxes_reach_low_and_in_front() {
        // Ground dash: a sliver from x -0.33 to -2.15 at y -0.67 to -0.91.
        assert!(hits(false, HIT_GDASH, knight(-150, -120)));
        assert!(!hits(false, HIT_GDASH, knight(100, -120)));
        assert!(hits(true, HIT_GDASH, knight(100, -120)));
        assert!(!hits(false, HIT_GDASH, knight(-150, 0)));
        // Air dash: the same sliver half a unit higher.
        assert!(hits(false, HIT_ADASH, knight(-150, -70)));
        assert!(!hits(false, HIT_ADASH, knight(-150, -200)));
        assert!(hits(true, HIT_ADASH, knight(100, -70)));
        assert!(!hits(true, HIT_ADASH, knight(-150, -70)));
    }

    #[test]
    fn spheres_are_round() {
        // The ball: radius 2.53 about (-0.06, -0.28). Level with the centre it reaches 2.47 to the right and 2.59 to the
        // left; mirrored the other way round.
        assert!(hits(false, SPHERE_BALL, knight(245, -100)));
        assert!(!hits(false, SPHERE_BALL, knight(250, -100)));
        assert!(hits(true, SPHERE_BALL, knight(250, -100)));
        // A corner 2.12 away on the diagonal is inside; 2.83 away is not, though the circle's square still covers it.
        assert!(hits(false, SPHERE_BALL, knight(144, 122)));
        assert!(!hits(false, SPHERE_BALL, knight(194, 172)));
        // The range: radius 3.43 about the same centre.
        assert!(hits(false, SPHERE_RANGE, knight(224, 202)));
        assert!(!hits(false, SPHERE_RANGE, knight(244, 222)));
    }

    #[test]
    fn air_dash_range_leaves_out_above_and_below() {
        // Two wedges out to the sides; straight above and straight below are left out, though the box covers them.
        assert!(hits(false, A_DASH_RANGE, knight(1500, -1000)));
        assert!(hits(false, A_DASH_RANGE, knight(-1500, 500)));
        assert!(!hits(false, A_DASH_RANGE, knight(-25, 1000)));
        assert!(!hits(false, A_DASH_RANGE, knight(-25, -1500)));
        // Its right edge is 26.4 out at y -20, its left 25.2: mirrored, a Knight 25.6 to the right is outside.
        assert!(hits(false, A_DASH_RANGE, knight(2560, -2050)));
        assert!(!hits(true, A_DASH_RANGE, knight(2560, -2050)));
    }
}
