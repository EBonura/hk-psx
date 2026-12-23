//! Source WalkLeftRight / HealthManager subset. States survive cooked grid swaps.
//! Actors use their own resident collision view, independently of the camera.
//! Actors outside all loaded views are suspended. Full Unity activation, Box2D
//! solver parity and global FSM events remain outside this bounded runtime.
use psx_fx::NrLcg;
use crate::world::{terrain, Region, State};
use hk_format::{i32_at, u32_at, Room};
#[cfg(feature = "hornet")]
pub(crate) mod hornet;
#[path = "enemies/moss_knight.rs"] // the same file from the host tests, which include enemies.rs by path
mod moss_knight;
#[path = "enemies/shell.rs"]
mod shell;
pub(crate) use shell::Pusher;
#[path = "enemies/vengefly_king.rs"]
mod vengefly_king;
#[path = "enemies/impacts.rs"]
mod impacts;
#[path = "enemies/grains.rs"]
mod grains;
#[path = "enemies/mega_moss_charger.rs"]
mod mega_moss_charger;
#[path = "enemies/mega_moss_corpse.rs"]
mod mega_moss_corpse;
#[path = "enemies/hornet_encounter.rs"]
mod hornet_encounter;
/// `HERO CAST SPELL`, which the Knight's `Spell Control` broadcasts to every FSM: set by the frame where the
/// source sends it and taken by the next `EnemyWorld::tick` (`RunnerContext::spell_cast`). GP1 of Hornet's
/// sightings and perched Pigeons listen. Resident, so the frame's write needs no module.
pub static mut HERO_CAST_SPELL: bool = false;
/// Ticks until the Cloak Corpse's shiny wakes: `Cloak Corpse Control` waits for `HORNET LEAVE`, then `Fall Pause` (0.5 s) and
/// `Fall` (0.4 s) before `Activate Item`. u16::MAX while Hornet has not left yet; the fight sets both, a later visit finds
/// the shiny already active (`Check PD`).
#[no_mangle]
pub static mut HK_HORNET_CLOAK_WAIT: u16 = 0;
/// `HeroController.RelinquishControl`: a scripted scene owns the Knight until it hands him back (Hornet's encounter).
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HERO_LOCK: bool = false;
/// A bank clip an object played was missing (must stay 0). Resident: the drawing module's loop cannot hold the counter's
/// `lui` for the publisher to pair.
#[cfg(feature = "hornet")]
#[inline(never)]
pub fn note_clip_miss() {
    unsafe { crate::boss_bank::HK_BOSS_CLIP_MISSES += 1 };
}
#[cfg(feature = "hornet")]
pub fn hero_locked() -> bool {
    unsafe { HK_HERO_LOCK }
}
/// Hornet's fight, for the route logs: its phase (0 asleep, 1 fighting, 2 dying, 3 over), her points, the ticks the fight has run,
/// the times she hurt the Knight and the encounters begun.
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_PHASE: u32 = 0;
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_HP: u32 = 0;
/// Hits Vengeful Spirit's ball dealt Hornet (attack type Spell).
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_SPELL_HITS: u32 = 0;
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_TICKS: u32 = 0;
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_HURT: u32 = 0;
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_ENCOUNTERS: u32 = 0;
/// Her body's position (Q16.16 world units), for authoring a route against her.
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_X: i32 = 0;
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_Y: i32 = 0;
/// The state her `Control` FSM is in (host data/hornet3_names.txt numbers them), for a walk that reacts to what she is about to do.
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_STATE: u16 = 0;
/// Ticks her `Control` FSM has been in that state.
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_AGE: u16 = 0;
/// The Knight's invulnerability ticks left after a hit (a walk heals inside it), read in her tick so that the frame loop carries nothing of it.
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_INVULN: u16 = 0;
/// The thrown Needle's position (Q16.16 world units; x `i32::MAX` while it is not out).
#[cfg(feature = "hornet")]
#[no_mangle]
pub static mut HK_HORNET_NEEDLE: [i32; 2] = [i32::MAX, 0];
/// The Cloak Corpse is still waiting to show its shiny.
pub fn cloak_waiting() -> bool {
    unsafe { HK_HORNET_CLOAK_WAIT != 0 }
}
use psx_math::{Wide, WideU};
use hk_sim::{
    ActorController, ActorHealth, ActorSpec, HeroAttacks, Hit, Hurt, Params, Player, Vitals,
    WalkState, MAX_ACTORS, ONE,
};
use hk_sim::hero_attack::Class;

/// `Recoil.UpdatePhysics` for one tick: the actor's solver is stepped
/// once more at the recoil velocity. A macro rather than a function because `Player::step` is generic over the terrain
/// closure, and the solver call has to stay inline in each family's own `advance_*` so the registers the closure sits in are
/// the ones that call already uses (a function or a `&mut Params` helper cost 100 to 200 bytes in every family).
/// `vertical` also sets the body's vertical velocity, `no_gravity` zeroes gravity for the step, `scaled(true)` is the
/// Crawler's 6/5 for a 20 ms source step against the 60 Hz tick.
macro_rules! recoil_step {
    // A sideways sweep of the transform (Recoil.UpdatePhysics Translates): the body's fall is not stepped a second
    // time, so one struck in the air keeps the arc it had.
    ($actor:expr, $body:expr, $p:expr, $count:expr, $edge:expr, horizontal) => {
        if $actor.recoil_left != 0 {
            let vy = $body.vy;
            $body.vy = 0;
            recoil_step!(@go $actor, $body, $p, $count, $edge, false, true, false);
            $body.vy = vy;
        }
    };
    ($actor:expr, $body:expr, $p:expr, $count:expr, $edge:expr, vertical) => {
        recoil_step!(@go $actor, $body, $p, $count, $edge, true, false, false)
    };
    ($actor:expr, $body:expr, $p:expr, $count:expr, $edge:expr, vertical, no_gravity) => {
        recoil_step!(@go $actor, $body, $p, $count, $edge, true, true, false)
    };
    ($actor:expr, $body:expr, $p:expr, $count:expr, $edge:expr, vertical, no_gravity, scaled($fixed:expr)) => {
        recoil_step!(@go $actor, $body, $p, $count, $edge, true, true, $fixed)
    };
    (@go $actor:expr, $body:expr, $p:expr, $count:expr, $edge:expr, $vertical:expr, $no_gravity:expr, $scaled:expr) => {
        if $actor.recoil_left != 0 {
            $actor.recoil_left -= 1;
            let [vx, vy] = $actor.recoil;
            $p.speed = if $scaled { vx.abs() * 6 / 5 } else { vx.abs() };
            if $no_gravity {
                $p.gravity = 0;
            }
            if $vertical {
                $body.vy = if $scaled { vy * 6 / 5 } else { vy };
            }
            $body.step_near($p, vx.signum(), false, $count, $edge, edge_columns());
        }
    };
}
/// Source AudioSource/Charge Dust actions. The caller must own these events even
/// before a bank/effect is bound; never silently discard them for enabled actors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunnerEventKind {
    AudioStop,
    AudioPlay,
    MossmanAudioPlay,
    MossmanChaseSound {pitch_q16:i32,variant:u8},
    ChaseSound {
        pitch_q16: i32,
        variant: u8,
    },
    DustStart,
    DustStop,
    /// GameObject lifetime cleanup, not a fabricated Swipe FSM transition.
    Destroy,
    /// Aspid FireAtTarget, or the Blocker's `SpawnObjectFromGlobalPool`: one
    /// pooled projectile with this velocity, at the event position offset by
    /// `offset` (the Blocker's `Shot Origin`; zero for the Aspid, which spawns
    /// on its own transform). `goop` picks `Shot Mawlek`'s gravity over the
    /// Aspid bullet's.
    Fire {
        velocity: [i32; 2],
        offset: [i32; 2],
        goop: bool,
        shot_clip: u16,
        impact_clip: u16,
    },
    /// The Hatcher's `Fire`: wake one of the scene's parked cage members at the
    /// event position with this velocity. The event carries no identity for the
    /// baby because the source picks one at random from whatever is still in
    /// the cage; `EnemyWorld` owns the reservation and answers it.
    Release {
        velocity: [i32; 2],
    },
    /// The Blocker's `Fire` from its `Roller` branch: a `Spawn Roller v2` at
    /// the event position offset by `offset`, flung with `velocity`, rolling
    /// the way `facing` says once it lands (game/src/blocker_roller.rs).
    Roller {
        velocity: [i32; 2],
        offset: [i32; 2],
    },
    /// `SUMMON` to `FK Barrel Summon`, with `Spawns` already written. The
    /// summoner is a different source object from the boss and keeps its own
    /// clock, so this only hands over the count and where the barrels come
    /// from; `EnemyWorld` owns the loop that spaces them out.
    Summon {
        spawns: u8,
        spawn_y: i32,
        barrel_clip: u16,
    },
    /// `S Attack Recover`'s `Shockwave Wave`, spawned at the event position
    /// and travelling the way `facing` says (+1 right). `EnemyWorld` owns it,
    /// beside the barrels, because it outlives the state that made it.
    Shockwave,
    /// The Husk Guard's stomp: the same pooled wave at its own speed and
    /// scale (`hk_sim::husk_guard::WAVE`), drawing `spurt_clip` from its room.
    GuardWave {
        spurt_clip: u16,
    },
    /// A pooled one-shot sprite (the Husk Guard's `Slam Effect R`) played once
    /// where it lands, facing `facing`; it neither moves nor hurts.
    Effect {
        clip: u16,
    },
    /// Brooding Mawlek's FlingObjectsFromGlobalPool: `count` `Shot Mawlek
    /// NoDrip` from the event position, each drawn from `seed` with
    /// `hk_sim::mawlek::shot_velocity` inside these ranges.
    MawlekShots {
        count: u8,
        speed: [i32; 2],
        angles: [i32; 2],
        seed: u32,
    },
    /// Gruz Mother's burster `Spawn Flies 2`: `Fly Spawn` moves to the event
    /// position, which releases every parked reserve fly of the scene there.
    ReleaseReserve,
}
/// A resident sink for the events a strike cannot emit. Two code modules
/// passing their own empty closures got them folded into one body by the
/// linker's identical-code folding, and a module may not reach into another.
fn no_runner_event(_: RunnerEvent) {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunnerEvent {
    pub scene: usize,
    pub source_id: u32,
    pub position: [i32; 2],
    pub facing: i32,
    pub kind: RunnerEventKind,
}
#[derive(Clone, Copy)]
struct RunnerRuntime {
    controller: hk_sim::runner::Runner,
    rng: u32,
    vx: i32,
    animation_tick: u32,
    /// The placement's original Zombie Swipe tree with the shared Walker (hk_sim::walker_fsm), which drives the actor
    /// instead of `controller` when host/walker_families.json switches the family on (dev builds only), so a walk can
    /// compare the two: a handle on `walker_trees`, since the tree is wider than a runtime slot may be.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl RunnerRuntime {
    /// The facing the actor shows: the tree's when it drives, else the controller's.
    fn facing(&self) -> i32 {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get(h).map_or(-1, |t| t.facing());
        }
        self.controller.facing()
    }
    /// A gas attack winds up or is out: the tree's when it drives, else the controller's.
    fn gas_threat(&self) -> bool {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get(h).is_some_and(|t| t.gas_threat());
        }
        self.controller.gas_threat()
    }
    /// The clip last played, by the tree when it drives, else by the controller.
    fn animation(&self) -> Option<hk_sim::runner::Animation> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get(h).and_then(|t| t.animation());
        }
        self.controller.animation()
    }
    /// HealthManager's TOOK DAMAGE for an accepted hit that did not kill.
    // Out of line in every build: the guarded call into the module stays in this function, the caller
    // host/module_edges.json approves. Inlined into `frame::simulate` (as the 8 MiB dev link did), the
    // publisher sees an unapproved resident call into the module and refuses the image.
    #[inline(never)]
    fn took_damage(&mut self, hero_x: i32, actor_x: i32) -> hk_sim::runner::Actions {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            let senses = hk_sim::runner::Senses { hero_x, actor_x, ..hk_sim::runner::Senses::default() };
            return match walker_trees::get(h) {
                Some(t) if crate::modules::require_all(crate::modules::FSM3_WALKERS) => {
                    t.took_damage(senses, hk_sim::walker_fsm::Probes::default())
                }
                _ => hk_sim::runner::Actions::default(),
            };
        }
        self.controller.took_damage(hero_x, actor_x)
    }
    /// The object is destroyed.
    // Out of line in every build: the guarded call into the module stays in this function, the caller
    // host/module_edges.json approves. Inlined into `frame::simulate` (as the 8 MiB dev link did), the
    // publisher sees an unapproved resident call into the module and refuses the image.
    #[inline(never)]
    fn die(&mut self) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            if let Some(t) = walker_trees::get(h).filter(|_| crate::modules::require_all(crate::modules::FSM3_WALKERS)) {
                t.die();
            }
        }
        self.controller.die();
    }
    fn draw(rng: &mut u32) -> u32 {
        *rng = NrLcg::step(*rng);
        *rng
    }
    fn choose(rng: &mut u32, _wait: hk_sim::runner::Wait, [hi, lo]: [u16; 2]) -> u16 {
        lo + (Self::draw(rng) % (hi - lo + 1) as u32) as u16
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::Runner {
            idle_clip,
            anticipate_clip,
            lunge_clip,
            cooldown_clip,
            ..
        } = spec.controller
        else {
            panic!("Runner runtime with Crawler metadata")
        };
        use hk_sim::runner::Clip;
        match self
            .animation()
            .map(|a| a.clip)
            .unwrap_or(Clip::Idle)
        {
            Clip::Idle => idle_clip,
            Clip::Walk => spec.walk_clip,
            Clip::Turn => spec.turn_clip,
            Clip::Anticipate => anticipate_clip,
            Clip::Lunge => lunge_clip,
            Clip::Cooldown => cooldown_clip,
        }
    }
    fn completed(&self, spec: &ActorSpec, room: &Room) -> Option<hk_sim::runner::Animation> {
        let token = self.animation()?;
        let id = self.clip(spec) as usize;
        assert!(id < room.counts[4], "Runner clip not resident");
        let clip = room.clip(id);
        assert!(clip[1] != 0 && clip[2] != 0, "empty Runner clip");
        // Once clips complete at their actual cooked frames/fps boundary.
        // Loop/LoopSection clips never manufacture a completion callback.
        if clip[3] & 65535 == 2
            && psx_math::WideU::mul(self.animation_tick, clip[2]) >= psx_math::WideU::mul(clip[1], 60 * 65536)
        {
            Some(token)
        } else {
            None
        }
    }
}
#[derive(Clone, Copy)]
struct RunnerContext {
    camera: [i32; 3],
    hero: [i32; 2],
    hero_body: [i32; 4],
    /// `GetChildCount(Cage)` for the scene being ticked: how many Hatcher
    /// Babies are still parked. Every Hatcher in a scene reads the one cage, so
    /// this falls as the frame's releases are taken and a second Hatcher on the
    /// same frame sees what the first one left.
    cage_children: u16,
    /// `HERO CAST SPELL` arrived since the last tick (`HERO_CAST_SPELL`).
    spell_cast: bool,
}

/// The False Knight's streamed art is in the arena (disc.rs `tail_ready`); host tests have no disc.
#[inline]
fn fk_art_ready() -> bool {
    #[cfg(not(test))]
    {
        crate::disc::tail_ready()
    }
    #[cfg(test)]
    {
        true
    }
}
/// The False Knight fight: `hk_sim::false_knight::FalseKnight` is `FalseyControl`
/// and `hk_sim::boss::Arena` is the `Battle Scene`'s `Battle Control`. The arena
/// rides on the boss rather than on a world object because the boss is the only
/// thing in the room it drives, and because the source's own counter never moves
/// except from the boss's `Decrement Battle Enemies`.
///
/// The body hangs kinematic above the arena in `Dormant` until the hero crosses
/// the trigger box, so before the fight this costs one AABB a tick and no
/// solver, no terrain rays and no clip clock at all. That matters: Crossroads_10
/// carried no actors before the boss and the frame is stall-bound.
#[derive(Clone, Copy)]
struct FalseKnightRuntime {
    controller: hk_sim::false_knight::FalseKnight,
    arena: hk_sim::boss::Arena,
    /// The `Head`'s own HealthManager, which `Health Check` restores to 40 so
    /// that emptying it spends a phase instead of killing anything.
    head: ActorHealth,
    animation_tick: u32,
    clip: hk_sim::false_knight::Clip,
    vx: i32,
    /// SetGravity2dScale, Q16: the serialized Rigidbody2D scale is zero and the
    /// FSM writes one of `GRAVITY_*` every time the body leaves the ground.
    gravity: i32,
    kinematic: bool,
    /// The `Hitter` child's DamageHero trigger, switched by the attack states.
    hitter: bool,
    /// The body's own DamageHero, which the stagger switches off.
    contact_damage: u16,
    /// `Spawns`, written by the SUMMON the controller just sent and drained by
    /// the one exit that can reach `FK Barrel Summon`. Zero the rest of the time.
    summon: u8,
    /// `Start Fall` drops the body out of the ceiling slab it is authored in;
    /// the shared spawn resolution runs once, there, rather than on load.
    separated: bool,
    /// The `Head` child's clip and its clock. It is drawn only while the
    /// controller says it is visible; the source parks it at y 150 otherwise.
    head_clip: hk_sim::false_knight::HeadClip,
    head_tick: u16,
    /// `Blow` has run: the body shows the empty armour from here on.
    blown: bool,
    /// The `Death Head`: 0 not out, 1 sliding out of the armour at `Death Head
    /// Speed` while `Death Head 1` plays, 2 stopped against a wall with that
    /// clip still playing, 3 landed on `Death Head 2`. It leaves on the side
    /// the body faces from `FK_DEATH_HEAD_OFFSET`, so how far it has slid is
    /// all of its position that is not the body's own. Kept this narrow
    /// because the widest `Runtime` variant is paid thirty-two times.
    death_head: u8,
    death_head_tick: u16,
    death_head_travel: i32,
}
impl FalseKnightRuntime {
    /// The sprite the body shows now, in host/false_knight_art.py's bank:
    /// every clip `FalseyControl` plays is cooked, so a body clip is its own
    /// art, and after `Blow` the body is the empty armour.
    fn body_sprite(&self) -> usize {
        if self.blown {
            return crate::fk_art::last_sprite(crate::fk_art::BODY);
        }
        crate::fk_art::sprite(self.clip as usize, self.animation_tick)
    }
    fn head_sprite(&self) -> Option<usize> {
        use hk_sim::false_knight::HeadClip;
        if !self.controller.head_visible() {
            return None;
        }
        let clip = match self.head_clip {
            HeadClip::Idle => crate::fk_art::HEAD_IDLE,
            HeadClip::Hit => crate::fk_art::HEAD_HIT,
            HeadClip::Spaz => crate::fk_art::HEAD_SPAZ,
        };
        Some(crate::fk_art::sprite(clip, self.head_tick as u32))
    }
    fn death_head_sprite(&self) -> Option<usize> {
        match self.death_head {
            1 | 2 => Some(crate::fk_art::sprite(
                crate::fk_art::DEATH_HEAD_1,
                self.death_head_tick as u32,
            )),
            3 => Some(crate::fk_art::sprite(
                crate::fk_art::DEATH_HEAD_2,
                self.death_head_tick as u32,
            )),
            _ => None,
        }
    }
    /// The Death Head's transform, from the body's and how far it slid.
    fn death_head_at(&self, x: i32, y: i32) -> [i32; 2] {
        let sign = if self.controller.facing_right() {
            1
        } else {
            -1
        };
        let [dx, dy] = crate::fk_art::FK_DEATH_HEAD_OFFSET;
        [x + sign * dx + self.death_head_travel, y + dy]
    }
    /// `Turn R` writes the source scale x +1.3 and `Turn L` -1.3, and the cook
    /// takes the absolute scale, so a positive source scale is the art as
    /// authored, which this draw path expresses as -1.
    fn facing(&self) -> i32 {
        if self.controller.facing_right() {
            -1
        } else {
            1
        }
    }
    /// The `Hitter` trigger in world coordinates, mirrored onto the side the
    /// body faces the way its parent transform's scale sign mirrors the child.
    fn hitter_box(&self, x: i32, y: i32) -> [i32; 4] {
        let b = hk_sim::false_knight::HITTER_BOX;
        if self.controller.facing_right() {
            [x + b[0], y + b[1], x + b[2], y + b[3]]
        } else {
            [x - b[2], y + b[1], x - b[0], y + b[3]]
        }
    }
    /// The exposed `Head` in world coordinates. Symmetric in x, so it does not
    /// mirror; it sits above the body box rather than inside it.
    fn head_box(&self, x: i32, y: i32) -> [i32; 4] {
        let b = hk_sim::false_knight::HEAD_BOX;
        [x + b[0], y + b[1], x + b[2], y + b[3]]
    }
}
/// Brooding Mawlek: `hk_sim::mawlek::Mawlek` is `Mawlek Control`, its Walker,
/// both `Mawlek Arm Control`s, `Mawlek Head` and the corpse's `corpse`, and
/// `hk_sim::boss::Arena` is the `Battle Scene`'s `Battle Control`, carried on
/// the boss for the False Knight's reason: it is the one thing the arena
/// counts. Lurking costs one AABB a tick and the Dummy's clip clock, no solver.
#[derive(Clone, Copy)]
struct MawlekRuntime {
    controller: hk_sim::mawlek::Mawlek,
    arena: hk_sim::boss::Arena,
    /// Clip and clock per part, in `MawlekRuntime::slot` order: the body, the
    /// Dummy, `Mawlek Arm R`, `Mawlek Arm L`, the Head.
    clips: [u8; 5],
    ticks: [u16; 5],
    /// Ticks since `Spit Effect` was told to PLAY; 0 while its mesh is off.
    spit: u8,
    vx: i32,
    /// SetGravity2dScale, Q16: 0 from `Init` until `Wake In Air`.
    gravity: i32,
    mesh: bool,
    /// `Start`'s SetInvincible false.
    vulnerable: bool,
    /// Each arm's swipe PolygonCollider2D, and whether this swing already
    /// clashed with the nail (`nail_clash_tink` answers once per swing).
    arm_hitbox: [bool; 2],
    parried: [bool; 2],
    /// The body (and later the corpse) was resolved out of the floor once.
    separated: bool,
    blown: bool,
}
impl MawlekRuntime {
    fn slot(part: hk_sim::mawlek::Part) -> usize {
        use hk_sim::mawlek::Part;
        match part {
            Part::Body => 0,
            Part::Dummy => 1,
            Part::Arm(arm) => 2 + arm as usize,
            Part::Head => 4,
        }
    }
    fn play(&mut self, part: hk_sim::mawlek::Part, clip: hk_sim::mawlek::Clip) {
        let slot = Self::slot(part);
        self.clips[slot] = clip as u8;
        self.ticks[slot] = 0;
    }
    /// The sprite a part shows now, if its clip has any frames.
    fn sprite(&self, slot: usize) -> Option<usize> {
        crate::mawlek_art::BANK.frame(self.clips[slot] as usize, self.ticks[slot] as u32)
    }
    /// level45:166/165 PolygonCollider2D, in the body's Q16 frame.
    /// The left arm has a distinct offset. The cooked MW_ARM_HITBOX
    /// extents include empty corners and serve only to reject misses.
    fn swipe(arm: usize, x: i32, y: i32) -> [[i32; 2]; 7] {
        const ARMS: [[[i32; 2]; 7]; 2] = [
            [[184123, 143593], [87663, 135709], [87663, -156029], [224674, -144765],
             [314376, -55779], [334037, 25321], [283656, 109801]],
            [[-192774, 143593], [-96313, 135709], [-96313, -156029], [-233325, -144765],
             [-323027, -55779], [-342688, 25321], [-292307, 109801]],
        ];
        let mut blade = ARMS[arm];
        for point in &mut blade {
            point[0] += x;
            point[1] += y;
        }
        blade
    }
    fn relative(b: [i32; 4], x: i32, y: i32) -> [i32; 4] {
        [x + b[0], y + b[1], x + b[2], y + b[3]]
    }
}
/// Gruz Mother: `hk_sim::gruz_mother::GruzMother` is `Big Fly Control`, its
/// `bouncer_control`, the corpse's `corpse` and the burster's `burster`, and
/// `hk_sim::boss::Arena` is Crossroads_04's `Battle Control`, carried on the
/// boss for the False Knight's reason. Its seven `Battle Enemies` are the
/// reserve flies the burster releases, not the boss. Asleep it costs one
/// polygon test a tick and the clip clock, no solver.
#[derive(Clone, Copy)]
struct GruzRuntime {
    controller: hk_sim::gruz_mother::GruzMother,
    arena: hk_sim::boss::Arena,
    /// The clip clock, reset by every Play.
    tick: u16,
    /// The body (and later the burster) was resolved out of terrain once.
    separated: bool,
    /// CameraShake `RumblingMed`/`RumblingSmall` while on.
    rumble: bool,
    /// The burster's floor contact last step, for ObjectBounce's enter.
    grounded: bool,
    /// The last sprite whose tk2d definition wrote a box into the body's
    /// BoxCollider2D (an Unset sprite leaves it); NO_BOX until one has, which
    /// is the serialized collider (the body's, or the burster's once flung).
    box_sprite: u8,
    /// What the body's own AudioSource plays (`hk_sim::gruz_mother::Loop`): `GZ_LOOP_OFF`, `GZ_LOOP_FLYING` or
    /// `GZ_LOOP_CHARGE`.
    body_loop: u8,
}
const NO_BOX: u8 = u8::MAX;
const GZ_LOOP_OFF: u8 = 0;
const GZ_LOOP_FLYING: u8 = 1;
const GZ_LOOP_CHARGE: u8 = 2;
impl GruzRuntime {
    /// The body box in the facing it has: the art and the cooked box are
    /// authored facing left, and SetScale -1.25 mirrors both.
    fn body(&self, b: [i32; 4]) -> [i32; 4] {
        if self.controller.facing_right() {
            [-b[2], b[1], -b[0], b[3]]
        } else {
            b
        }
    }
    /// The collider the current frame leaves on the object (tk2d writes a Box
    /// sprite's own box at every frame change), authored facing left.
    /// `serialized` is the prefab's box for before any sprite wrote one.
    /// Returns the box and whether it changed this tick.
    fn frame_box(&mut self, serialized: [i32; 4]) -> ([i32; 4], bool) {
        let table = &crate::gruz_art::GZ_SPRITE_BOX;
        let before = self.box_sprite;
        if let Some(sprite) =
            crate::gruz_art::BANK.frame(self.controller.clip() as usize, self.tick as u32)
        {
            if sprite < table.len() && !hk_sim::empty_edge(&table[sprite]) {
                self.box_sprite = sprite as u8;
            }
        }
        let b = if self.box_sprite == NO_BOX {
            serialized
        } else {
            table[self.box_sprite as usize]
        };
        (b, before != self.box_sprite)
    }
    fn facing(&self) -> i32 {
        if self.controller.facing_right() {
            1
        } else {
            -1
        }
    }
}
/// The first hit woke it, BATTLE START sealed the arena.
#[no_mangle]
pub static mut HK_GZ_WOKEN: u32 = 0;
/// Super attacks chosen, by kind, and wall or floor impacts.
#[no_mangle]
pub static mut HK_GZ_CHARGES: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_SLAMS: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_IMPACTS: u32 = 0;
/// Nail or spell hits the body took, the HealthManager death and the cheat
/// bits live then, `Blow`, the burster's release and reserve flies killed.
#[no_mangle]
pub static mut HK_GZ_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_DEATHS: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_KILL_CHEATS: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_BLOWN: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_RELEASED: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_FLY_DEATHS: u32 = 0;
/// 90 hp, the controller's phase (`hk_sim::gruz_mother::Phase` order), the
/// body's (or burster's) transform, and the arena's phase and `Activated`.
#[no_mangle]
pub static mut HK_GZ_HP: i32 = 0;
#[no_mangle]
pub static mut HK_GZ_PHASE: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_X: i32 = 0;
#[no_mangle]
pub static mut HK_GZ_Y: i32 = 0;
#[no_mangle]
pub static mut HK_GZ_ARENA: u32 = 0;
#[no_mangle]
pub static mut HK_GZ_ACTIVATED: u32 = 0;
/// The body's AudioSource loop as the controller last set it (`GruzRuntime::body_loop`: 0 off, 1 big_fly_flying,
/// 2 big_fly_charge_loop).
#[no_mangle]
pub static mut HK_GZ_LOOP: u32 = 0;
/// The burster's `Geo` state: 50 Geo Small to fling from here, which the
/// frame hands to the coin pool after the enemy pass (it owns `geo::World`).
static mut GZ_GEO: Option<(usize, [i32; 2])> = None;
pub fn take_burster_geo() -> Option<(usize, [i32; 2])> {
    unsafe { core::ptr::replace(core::ptr::addr_of_mut!(GZ_GEO), None) }
}
/// The body turned the corner out of `Dormant`: the hero crossed `Alert Range New`.
#[no_mangle]
pub static mut HK_MW_WOKEN: u32 = 0;
/// The corpse's BATTLE END, the HealthManager death, and the cheats live then.
#[no_mangle]
pub static mut HK_MW_DEATHS: u32 = 0;
#[no_mangle]
pub static mut HK_MW_KILL_CHEATS: u32 = 0;
/// `Blow`: the corpse exploded, the end of everything the Mawlek draws.
#[no_mangle]
pub static mut HK_MW_BLOWN: u32 = 0;
/// 300 hp, the controller's phase (`hk_sim::mawlek::Phase` order), out of
/// `Dormant` and alive, and the arena's phase and `Activated`.
#[no_mangle]
pub static mut HK_MW_HP: i32 = 0;
/// The body's transform, and the corpse's once the body is gone.
#[no_mangle]
pub static mut HK_MW_X: i32 = 0;
#[no_mangle]
pub static mut HK_MW_Y: i32 = 0;
#[no_mangle]
pub static mut HK_MW_PHASE: u32 = 0;
#[no_mangle]
pub static mut HK_MW_ACTIVE: u32 = 0;
#[no_mangle]
pub static mut HK_MW_ARENA: u32 = 0;
#[no_mangle]
pub static mut HK_MW_ACTIVATED: u32 = 0;
/// Super attacks by kind, arm swipes, the nail clashing with a swipe, the
/// Head's single shots, and nail hits the body or the Head took.
#[no_mangle]
pub static mut HK_MW_SPRAYS: u32 = 0;
#[no_mangle]
pub static mut HK_MW_LEAPS: u32 = 0;
#[no_mangle]
pub static mut HK_MW_SWIPES: u32 = 0;
#[no_mangle]
pub static mut HK_MW_PARRIES: u32 = 0;
#[no_mangle]
pub static mut HK_MW_HEAD_SHOTS: u32 = 0;
#[no_mangle]
pub static mut HK_MW_HITS: u32 = 0;
/// Spit globs that reached the hero.
#[no_mangle]
pub static mut HK_MW_SHOT_HITS: u32 = 0;
/// Wall and roof Moss Walkers that have shaken out of their tuft (walk telemetry).
#[no_mangle]
pub static mut HK_MW_SURFACE_WAKES: u32 = 0;
/// `Roar Lock`: the Knight takes no input while a boss roars at it.
static mut ROAR_LOCK: bool = false;
/// `Battle Control`'s `Kill Zombies` (the arena's `KillMinions`) was sent for scene `n - 1`: the next tick removes the
/// scene's Zombies that are still standing. The arena belongs to a boss and the Zombies to the actor pool, so the boss
/// leaves the order here and `EnemyWorld::tick` carries it out. 0 for none.
static mut MINIONS_KILLED: u8 = 0;
/// Zombies the boss's `Kill Zombies` removed (the original burst them in orange; none leaves a corpse).
#[no_mangle]
pub static mut HK_MINIONS_KILLED: u32 = 0;
/// Between BATTLE END and `End Wait` the arena is won but its Heart Piece is
/// not out yet.
static mut MW_PIECE_WAIT: bool = false;
/// The pad a roar leaves the Knight: only Start (bit 3, `menu_state::START`),
/// so the game can still pause.
pub fn roar_lock(bits: u16) -> u16 {
    if unsafe { ROAR_LOCK } {
        bits & (1 << 3)
    } else {
        bits
    }
}
/// Whether `Battle Control` has activated Crossroads_09's Heart Piece: the
/// arena is won (its `Activated` is in the world store) and, in the visit that
/// won it, `End Wait` has run. A later visit's `Activate` shows it at once.
pub fn arena_piece_ready() -> bool {
    !unsafe { MW_PIECE_WAIT }
        && crate::persist::get(
            crate::persist::Kind::BattleScene,
            crate::mawlek_art::MW_SCENE,
            0,
        )
        .is_some()
}
/// `host/cook.py` CAM_Z: the camera sits 38.1 units in front of the play plane,
/// which is what a lurking body 3.16 units behind it shrinks against.
const CAMERA_DISTANCE: i32 = 2496922;

// What a route can see of the fight. Without these the boss is the one feature
// in this port a replay cannot say anything about: it draws in a room the
// Knight can stand in without fighting, it never drops Geo, and its two health
// managers both restore instead of dying, so neither the wallet nor the kill
// counter moves until the whole thing is over.
//
// The counters are edges, incremented where the event happens. The live values
// below them are mirrored in exactly one place, `Actor::publish_false_knight`,
// because the boss is written back from three different exits and publishing at
// each of them is how one of them ends up stale.
/// The hero crossed `Battle Scene`'s trigger and the arena armed.
#[no_mangle]
static mut BLOCKERS_GONE_TICKS: u32 = u32::MAX;
static mut BLOCKERS_SCENE: usize = usize::MAX;
/// Ticks since the current scene last had a live Elder Baldur (`u32::MAX` when it had none since it loaded).
pub fn blockers_gone_ticks() -> u32 {
    // SAFETY: single-threaded guest; written only by `EnemyWorld::tick`.
    unsafe { BLOCKERS_GONE_TICKS }
}
pub static mut HK_FK_TRIGGERED: u32 = 0;
/// `Start Fall` separated the body from the ceiling slab it hangs in.
#[no_mangle]
pub static mut HK_FK_DROPPED: u32 = 0;
/// `Check Health` took the body to zero, so the armour rolled and opened.
#[no_mangle]
pub static mut HK_FK_STAGGERS: u32 = 0;
/// `Health Check` took the exposed Head to zero during a stagger, which is the
/// only thing that advances a phase. Three of these reach the death sequence.
#[no_mangle]
pub static mut HK_FK_CONVERSIONS: u32 = 0;
/// The HealthManager death event at the end of the 450-tick tail, which is a
/// different thing from the Head merely emptying: the last exposure empties it
/// too and only the tail that follows counts here.
#[no_mangle]
pub static mut HK_FK_DEATHS: u32 = 0;
/// The cheat bits live on the tick the boss died, so a route that uses a cheat
/// to travel can still prove the kill itself was fair.
#[no_mangle]
pub static mut HK_FK_KILL_CHEATS: u32 = 0;
/// The body's own 65 hp and the exposed Head's 40, both of which restore.
#[no_mangle]
pub static mut HK_FK_HP: i32 = 0;
#[no_mangle]
pub static mut HK_FK_HEAD_HP: i32 = 0;
/// Out of `Dormant`, which is the whole difference between a fight that is
/// running and a boss hanging in the ceiling costing one AABB a tick.
#[no_mangle]
pub static mut HK_FK_ACTIVE: u32 = 0;
/// The armour is open, so the nail reaches the Head rather than the body.
#[no_mangle]
pub static mut HK_FK_EXPOSED: u32 = 0;
/// `Stunned Amount`, which selects the phase table.
#[no_mangle]
pub static mut HK_FK_STUNNED: u32 = 0;
/// `Battle Control`'s own phase, as `hk_sim::boss::Phase` orders it, and its
/// `Activated` PersistentBoolItem.
#[no_mangle]
pub static mut HK_FK_ARENA: u32 = 0;
#[no_mangle]
pub static mut HK_FK_ACTIVATED: u32 = 0;
/// `summon`'s `Spawn`, once per `Falling Barrel` that left the pool, and once
/// per barrel that reached terrain or the hero. The two are separate because a
/// barrel the pool recycled under pressure never breaks, so a route that only
/// watched the spawns could not tell a fight the player dodged from one where
/// the eight of the rage evicted each other.
#[no_mangle]
pub static mut HK_FK_BARRELS: u32 = 0;
#[no_mangle]
pub static mut HK_FK_BARRELS_BROKEN: u32 = 0;
/// Nail hits the exposed Head took, the death exposure's included: the
/// maggot answering each one with `Head Hit` is what this counts.
#[no_mangle]
pub static mut HK_FK_HEAD_HITS: u32 = 0;
/// `Shockwave Wave`s the slams spawned, and spurts that reached the hero.
#[no_mangle]
pub static mut HK_FK_WAVES: u32 = 0;
#[no_mangle]
pub static mut HK_FK_WAVE_HITS: u32 = 0;

/// The Head's HealthManager: 40 hp with 0.15 s of invulnerability, no contact
/// damage of its own and no Geo, exactly as `host/false_knight.py` reads it.
const FALSE_KNIGHT_HEAD: hk_sim::EnemyParams = hk_sim::EnemyParams {
    health: hk_sim::false_knight::HEAD_HEALTH,
    contact_damage: 0,
    evasion_ticks: hk_sim::false_knight::HEAD_INVULNERABLE_TICKS,
    invincible: false,
    damage_override: false,
};
/// Visible enemy draws, which are tiles rather than actors: a frame past one
/// 64x64 animation slot contributes one draw and one animation key per tile.
/// The ceiling is `hk_cache::MAX_FRAME_TILES`, the slots the cache holds beyond
/// the four `main.rs` always reserves, because a draw the cache cannot key is
/// a draw that cannot reach VRAM. `main.rs` sizes its working set from
/// `hk_cache::MAX_REQUESTS` and holds the two constants to that relation.
pub const MAX_VISIBLE: usize = 20;
/// `InfectedEnemyEffects.RecieveHitEffect` calls `SpriteFlash.flashInfected`:
/// colour (1, 0.31, 0) at amount 0.9, 0.01 s up, 0.01 s held, 0.25 s down.
/// At 60 Hz that is one tick at full strength and a 15-tick linear fade.
const FLASH_TICKS: u8 = hk_sim::components::FLASH_TICKS;
/// The flash colour times its amount, as a GPU modulation of a white texel
/// (128 is 1.0): 0.9 * (1, 0.31, 0).
const FLASH_TINT: (u32, u32, u32) = (115, 36, 0);
/// The flash `left` ticks from its end, marked white (`FLASH_WHITE`) for the False Knight's draws.
const fn white(left: u8) -> u8 {
    if left == 0 {
        0
    } else {
        left | FLASH_WHITE
    }
}
/// Set on a flash that is white, not the infected orange: hkref's False Knight whites out when the nail lands.
const FLASH_WHITE: u8 = 0x80;
pub(crate) fn flash_tint(left: u8) -> (u8, u8, u8) {
    let k = ((left & !FLASH_WHITE) as u32).min(FLASH_TICKS as u32);
    let s = |c: u32| (c * k / FLASH_TICKS as u32) as u8;
    if left & FLASH_WHITE != 0 {
        return (s(255), s(255), s(255));
    }
    (s(FLASH_TINT.0), s(FLASH_TINT.1), s(FLASH_TINT.2))
}
/// Quads the enemy pass may submit. Larger than `MAX_VISIBLE` because a part
/// of the False Knight that lives in its scene's texture pages is a quad with
/// no animation key: only streamed draws count against the cache.
// All thirty-two actor slots and thirty-two damaging projectile slots can
// remain visible together. Texture residency is deduplicated separately.
pub const MAX_DRAWS: usize = 64;
#[derive(Clone, Copy, PartialEq, Eq)]
enum SpawnState {
    Pending,
    Ready,
    Blocked,
}
/// Surface-following Tiktik: the kinematic controller owns position, velocity
/// and rotation; this runtime casts its point rays against the resident terrain.
#[derive(Clone, Copy)]
struct ClimberRuntime {
    controller: hk_sim::climber::Climber,
    velocity: [i32; 2],
    animation_tick: u32,
    clip: hk_sim::climber::Clip,
    end_token: Option<u32>,
}
impl ClimberRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::Climber { stun_clip, .. } = spec.controller else {
            panic!("Climber runtime with other metadata")
        };
        match self.clip {
            hk_sim::climber::Clip::Walk => spec.walk_clip,
            hk_sim::climber::Clip::Stun => stun_clip,
        }
    }
    /// Quarter turns of the controller rotation (cardinal at rest, nearest during turns).
    fn quarter(&self) -> i32 {
        ((self.controller.rotation() + 45 * ONE).div_euclid(90 * ONE)).rem_euclid(4)
    }
}
/// Gravity-free Buzzer: the controller owns velocity and facing; this runtime
/// integrates the body against terrain with the bounded solver.
#[derive(Clone, Copy)]
struct VengeflyRuntime {
    controller: hk_sim::vengefly::Vengefly,
    animation_tick: u32,
    clip: hk_sim::vengefly::Clip,
    /// One of the Vengefly King's summons still waiting below the room (no tick, draw or hit).
    parked: bool,
    /// Released by a `Buzzer Summon` (`chaser`'s `Start Alert`): its next tick startles it.
    alert: bool,
    /// Ticks left of the `Buzzer Summon` that carries it in: iTween MoveBy 8 down over 1 s (easeOutSine)
    /// while its colour lerps from black. It has no FSM, collider or DamageHero until then.
    descend: u8,
}
impl VengeflyRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        use hk_sim::vengefly::Clip;
        let ActorController::Vengefly {
            startle_clip,
            chase_clip,
            turn_fly_clip,
            ..
        } = spec.controller
        else {
            panic!("Vengefly runtime with other metadata")
        };
        match self.clip {
            Clip::Idle => spec.walk_clip,
            Clip::TurnToIdle => spec.turn_clip,
            Clip::Startle => startle_clip,
            Clip::Chase => chase_clip,
            Clip::TurnToFly => turn_fly_clip,
        }
    }
    fn apply(&mut self, actions: hk_sim::vengefly::Actions) {
        use hk_sim::vengefly::Action;
        for action in actions.iter() {
            match action {
                Action::Play(clip, tick) => {
                    self.clip = clip;
                    self.animation_tick = tick;
                }
                // Velocity and facing are read from the controller; the
                // Startle one-shot is not presented.
                Action::Velocity(_) | Action::Facing(_) | Action::StartleSound => {}
            }
        }
    }
}
/// A family on the compact actor tier (`hk_sim::fsm_actor`): no body, so what is live is the tree's clip and the
/// box the playing frame puts on the object. The placement's quarter turn is `Actor::spawn_quarter`.
#[derive(Clone, Copy)]
struct FsmRuntime {
    fsm: hk_sim::fsm_actor::FsmActor,
    animation_tick: u32,
    /// The clip (a slot of the family's bound clips) and the tick it has been playing.
    clip: u8,
    family: u8,
    /// Killed: the death clip plays out, then nothing draws.
    dying: bool,
    /// The trees have started. A family whose tree turns its object reads the hero on entry, so its trees start on the
    /// first step, where the hero is known; the others start when the actor is made.
    started: bool,
    /// The seed the trees start with.
    seed: u32,
    /// What the trees' SetInvincible last wrote: 0 nothing yet (the HealthManager's authored flag holds), 1 off, 2 on.
    invincible: u8,
    /// A moving family's body (`fsm_actor::moves`): its velocity and transform x scale (Q16), and the 50 Hz fixed-step
    /// accumulator (sixtieths). Static Plant Turrets never use velocity.
    /// Once dead they store their own two-word spurt voice token here.
    vel: [i32; 2],
    scale_x: i32,
    // Stationary Gulka trees never run the movement accumulator. After
    // contact with an acid box they use it for the 90-tick dissolve instead.
    fixed_acc: u8,
    /// The sides (CheckCollisionSide bits: up 1, right 2, down 4, left 8) the last move of a body under gravity touched, and of
    /// those the ones the move before did not (OnCollisionEnter2D's).
    contacts: u8,
    contacts_enter: u8,
    /// The z rotation of the child that carries the sprite (`fsm_actor::turns_art`), Q16.16 degrees: the draw turns by it.
    art_rotation: i32,
    /// What the trees switched on the object (`FSM_HIDDEN`, `FSM_NO_COLLIDER`, `FSM_KINEMATIC`): a MeshRenderer that is off
    /// draws nothing, a Collider2D that is off is neither hit nor hits, a kinematic body moves by its velocity alone.
    switched: u8,
    /// The Rigidbody2D's gravity scale (Q16; SetGravity2dScale), for a family under gravity.
    gravity_scale: i32,
    /// The Recoil speed SetRecoilSpeed set (Q16), -1 while it is the spec's.
    recoil_speed: i32,
    /// HealthManager.directionOfLastAttack: the last nail hit's cardinal (0 right, 1 up, 2 left, 3 down).
    attack_direction: u8,
    /// The object's own looping AudioSource is playing (`fsm_actor::voice_loop`): from the start when it plays on awake,
    /// then as the trees' AudioPlay and AudioStop leave it.
    looping: bool,
}
const FSM_HIDDEN: u8 = 1;
const FSM_NO_COLLIDER: u8 = 2;
const FSM_KINEMATIC: u8 = 4;
/// The compact-tier families with particles and the clip slots that raise them (host/enemy_families.json).
const FAMILY_PLANT_TRAP: u8 = 0;
const CLIP_SNAP_READY: u8 = 1;
const FAMILY_PLANT_TURRET: u8 = 1;
const FAMILY_PLANT_TURRET_RIGHT: u8 = 5;
/// Corpse physics and drawing are resident. They must not call into the
/// room's actor module to identify a turret after that module unloads.
const fn is_gulka(family: u8) -> bool {
    matches!(family, FAMILY_PLANT_TURRET | FAMILY_PLANT_TURRET_RIGHT)
}
const CLIP_TURRET_WAKE: u8 = 1;
const FAMILY_GRASS_HOPPER: u8 = 4;
const CLIP_HOPPER_JUMP: u8 = 2;
impl FsmRuntime {
    /// Apply what the trees asked of the object's components this step (`fsm_actor::Out`); the sounds are `sound`'s. A
    /// SendMessage reaches no modelled script.
    fn apply(&mut self, out: &hk_sim::fsm_actor::Out) {
        use hk_sim::fsm3 as k;
        for (sw, bit, on_means_set) in [(k::SW_MESH, FSM_HIDDEN, false), (k::SW_COLLIDER, FSM_NO_COLLIDER, false), (k::SW_KINEMATIC, FSM_KINEMATIC, true)] {
            if out.switches & sw != 0 {
                let on = out.switches & (sw << 1) != 0;
                self.switched = if on == on_means_set { self.switched | bit } else { self.switched & !bit };
            }
        }
        if out.gravity != k::UNWRITTEN {
            self.gravity_scale = out.gravity;
        }
        if let Some(r) = out.recoil_speed {
            self.recoil_speed = r;
        }
        self.art_rotation = out.art_rotation;
    }
    /// The trees' sounds this step from the object at `at`. A clip AudioPlaySimple, AudioPlay or AudioPlayerOneShotSingle
    /// names plays once (`fsm_actor::sound_clip`); AudioPlay with no clip starts the object's own looping AudioSource and
    /// AudioStop stops it, and while it plays the object offers its loop to the scene's loop voice (volume 1 and the actor
    /// rolloff, as every compact-tier AudioSource of the first part has).
    #[inline(never)]
    fn sound(&mut self, out: &hk_sim::fsm_actor::Out, at: [i32; 2]) {
        use crate::scene_sfx as sfx;
        use hk_sim::fsm3 as k;
        if out.sound & (k::SOUND_SIMPLE | k::SOUND_ONE_SHOT) != 0 {
            if let Some(event) = hk_sim::fsm_actor::sound_clip(self.family, out.one_shot).and_then(fsm_clip_event) {
                if sfx::resident(event) {
                    // SAFETY: single-threaded; a probe the walks read.
                    unsafe { HK_FSM_SOUNDS = HK_FSM_SOUNDS.saturating_add(1) }
                }
                sfx::play_at(event, at);
            }
        }
        if out.sound & k::SOUND_PLAY != 0 {
            self.looping = true;
        }
        if out.switches & k::SW_AUDIO_STOP != 0 {
            self.looping = false;
        }
        if self.looping {
            if let Some(event) = hk_sim::fsm_actor::voice_loop(self.family).and_then(|(clip, _)| fsm_clip_event(clip)) {
                sfx::loop_near(event, at, 4096, 4096);
            }
        }
    }
    fn clip_id(&self, spec: &ActorSpec) -> u16 {
        let ActorController::FsmActor { clips, .. } = spec.controller else {
            panic!("FsmActor runtime with other metadata")
        };
        clips[self.clip as usize]
    }
}
/// The last clip a compact-tier family's tree started, as `family << 8 | clip slot` (tools/walks/walk-plant-turret-kill.walk
/// waits on the Plant Turret's Idle and Shoot), and the objects those trees made (CreateObject).
#[no_mangle]
pub static mut HK_FSM_ACTOR_PLAY: u32 = 0;
#[no_mangle]
pub static mut HK_FSM_ACTOR_SHOTS: u32 = 0;
/// Moves after which a compact-tier body under gravity touched a side it was not touching (walk-grass-hopper-tree).
#[no_mangle]
pub static mut HK_FSM_ACTOR_CONTACTS: u32 = 0;
/// One-shot sounds the compact-tier trees started that the scene's bank holds (`FsmRuntime::sound`).
#[no_mangle]
pub static mut HK_FSM_SOUNDS: u32 = 0;
/// The scene sound of an AudioClip a compact-tier family names (`fsm_actor::Family::sounds` and `voice_loop`), by the
/// clip's name: the catalogue rows of those clips (host/hk-cook/src/scene_sfx.rs). A clip with no row is silent.
#[inline(never)]
fn fsm_clip_event(clip: &str) -> Option<crate::scene_sfx::Sfx> {
    use crate::scene_sfx as sfx;
    Some(match clip {
        "plant_trap_bite_new" => sfx::PLANT_TRAP_BITE_NEW,
        "plant_turret_emerge" => sfx::PLANT_TURRET_EMERGE,
        "plant_turret_spit" => sfx::PLANT_TURRET_SPIT,
        "acid_walker_walk_loop" => sfx::ACID_WALKER_WALK_LOOP,
        "hatcher_give_birth" => sfx::HATCHER_GIVE_BIRTH,
        "spitter_spit" => sfx::ASPID_SPIT,
        "grass_hopper_jump" => sfx::GRASS_HOPPER_JUMP,
        _ => return None,
    })
}
/// A one-shot a critter family's tree played (`hatcher::Action::Sound`, `aspid::Action::Sound`): the scene sound of the
/// AudioClip it names, from `at`, at a pitch drawn in the range (Q12). A clip with no row is silent.
#[inline(never)]
fn critter_sound(clip: &str, pitch: [u16; 2], at: [i32; 2]) {
    if let Some(event) = fsm_clip_event(clip) {
        crate::scene_sfx::play_at_pitch(event, at, u32::from(pitch[0]), u32::from(pitch[1]));
    }
}
/// The last actor whose contact took masks: its source id, and 1 when it is a Moss Walker (walk-moss-walker-tree).
#[no_mangle]
pub static mut HK_HURT_BY: u32 = 0;
#[no_mangle]
pub static mut HK_HURT_BY_WALKER: u32 = 0;
/// The room edges of the actor being stepped (`advance_in_view`), which the compact tier's RayCast2d casts against.
static mut FSM_TERRAIN: (*const [i32; 4], usize) = (core::ptr::null(), 0);
fn fsm_terrain() -> &'static [[i32; 4]] {
    // SAFETY: set from a 'static edge cache slice before the actor's step; null before the first.
    unsafe {
        if FSM_TERRAIN.0.is_null() {
            &[]
        } else {
            core::slice::from_raw_parts(FSM_TERRAIN.0, FSM_TERRAIN.1)
        }
    }
}
/// A box nothing can overlap: an `FsmActor` whose frame carries no collider.
const NO_FRAME_BOX: [i32; 4] = [1 << 30; 4];

/// A moving actor can carry a placement box when its tree and clips are shared.
/// A frame collider takes precedence. A resting trap has neither kind of box.
#[inline(always)]
fn fsm_body_bounds(frame: Option<[i32; 4]>, placement: [i32; 4], scale_x: i32, quarter: i32) -> [i32; 4] {
    let b = match frame {
        Some(b) => b,
        None if placement[0] < placement[2] => placement,
        None => return NO_FRAME_BOX,
    };
    if scale_x < 0 {
        // Only upright actors can have a mirrored placement.
        [-b[2], b[1], -b[0], b[3]]
    } else {
        hk_sim::fsm_actor::turned(b, quarter)
    }
}

/// `SpinSelfSimple` on `Corpse Fly` and `Corpse Fat Fly`: a hundredth of a second after the throw, one torque of
/// `-velocity.x * 15` for a physics step (0.02 s), so 0.3 of the speed over the body's inertia: 0.130 for the fly's
/// 0.76 by 0.99 box, 0.18 for the fat fly's 0.6 circle (mass 1). A blow straight down gives no spin.
struct CorpseTurn<'a> {
    /// The angle below, the spin above, both 65536 a revolution, the spin a tick.
    state: &'a mut u32,
    /// That spin for a unit a second.
    kick: i32,
    /// The circle's angular damping is 1 a second, and on the ground it rolls. The box keeps its spin until it bursts:
    /// what a bounce off a corner does to it is the contact solver's and is not modelled.
    rolls: bool,
}
impl CorpseTurn<'_> {
    fn spin(&self, vx: i32) -> i32 {
        -((vx >> 8) * self.kick >> 8)
    }
    fn throw(self, vx: i32) {
        *self.state = (self.spin(vx) as u32) << 16;
    }
    fn step(self, phase: hk_sim::CorpsePhase, vx: i32) {
        let mut spin = *self.state as i32 >> 16;
        if self.rolls {
            spin = if phase == hk_sim::CorpsePhase::Air { spin - spin / 60 } else { self.spin(vx) };
        }
        *self.state = (spin as u32) << 16 | (*self.state).wrapping_add(spin as u32) & 0xFFFF;
    }
}
/// Bouncing Fly: the controller owns the flight angle and facing; this runtime
/// turns it into a 5.2 unit/s velocity and reports the blocked side.
#[derive(Clone, Copy)]
struct GruzzerRuntime {
    controller: hk_sim::gruzzer::Gruzzer,
    activation: u8,
    animation_tick: u32,
    /// One of Gruz Mother's reserve flies (`ActorController::GruzzerReserve`):
    /// parked below the room, no tick, draw or hit, until the burster's
    /// release; its death is reported to the arena once.
    reserve: bool,
    parked: bool,
    reported: bool,
}
/// Acid Flyer (Duranda): the controller owns the tween offset and the turn;
/// the body sits at the authored x and `origin_y` plus that offset, facing
/// through `walk.direction` so the shared box mirror applies.
#[derive(Clone, Copy)]
struct AcidFlyerRuntime {
    controller: hk_sim::acid_flyer::AcidFlyer,
    origin_y: i32,
    animation_tick: u32,
    /// The placement's original trees (hk_sim::acid_flyer_fsm), which drive it instead of `controller` when
    /// host/critter_families.json switches the `acid_flyer` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl AcidFlyerRuntime {
    /// Its trees when they drive it (dev builds), else None.
    // One copy for its many callers: the resident image is short.
    #[inline(never)]
    fn tree(&self) -> Option<&'static mut hk_sim::acid_flyer_fsm::AcidFlyerFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree.filter(|_| hk_sim::acid_flyer_fsm::switched_on()) {
            return walker_trees::get_acid_flyer(h);
        }
        None
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        match self.tree().map_or_else(|| self.controller.clip(), |t| t.clip()) {
            hk_sim::acid_flyer::Clip::Fly => spec.walk_clip,
            hk_sim::acid_flyer::Clip::TurnToFly => spec.turn_clip,
        }
    }
    #[inline(never)] // keeps the approved guarded module call in this caller (host/module_edges.json)
    fn die(&mut self) {
        // The tree's code is the `mosquito` module's: guarded like fsm_blocked_down, or a death in a room that
        // lost the module would jump into the pool.
        if let Some(t) = self.tree().filter(|_| crate::modules::require(crate::modules::MOSQUITO)) {
            t.die();
        }
        self.controller.die();
    }
}
/// Mosquito: the controller owns velocity, facing, the lunge and its clips;
/// this runtime moves the body against terrain and reports the first contact
/// of a lunge one tick later, as OnCollisionEnter2D reaches the next Update.
#[derive(Clone, Copy)]
struct MosquitoRuntime {
    controller: hk_sim::mosquito::Mosquito,
    animation_tick: u32,
    hit_terrain: bool,
    /// The placement's original tree (hk_sim::mosquito_fsm), which drives it instead of `controller` when
    /// host/critter_families.json switches the `mosquito` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl MosquitoRuntime {
    /// Its tree when it drives it (dev builds), else None.
    // One copy for its many callers: the resident image is short.
    #[inline(never)]
    fn tree(&self) -> Option<&'static mut hk_sim::mosquito_fsm::MosquitoFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree.filter(|_| hk_sim::mosquito_fsm::switched_on()) {
            return walker_trees::get_mosquito(h);
        }
        None
    }
    fn velocity(&self) -> [i32; 2] {
        self.tree().map_or_else(|| self.controller.velocity(), |t| t.velocity())
    }
    fn facing(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.facing(), |t| t.facing())
    }
    fn rotation(&self) -> [i32; 2] {
        self.tree().map_or_else(|| self.controller.rotation(), |t| t.rotation())
    }
    fn tile_detector(&self) -> bool {
        self.tree().map_or_else(|| self.controller.tile_detector(), |t| t.tile_detector())
    }
    fn recoil_speed(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.recoil_speed(), |t| t.recoil_speed())
    }
    /// Its AudioSource's `mosquito_fly_loop` plays: stopped from `Attack Antic` until `Recover` plays it again.
    fn fly_loop(&self) -> bool {
        use hk_sim::mosquito::Phase;
        self.tree().map_or_else(
            || !matches!(self.controller.phase(), Phase::Antic | Phase::Lunge | Phase::PullOut | Phase::Dead),
            |t| t.fly_loop(),
        )
    }
    #[inline(never)] // keeps the approved guarded module call in this caller (host/module_edges.json)
    fn die(&mut self) {
        // The tree's code is the `mosquito` module's: guarded like fsm_blocked_down, or a death in a room that
        // lost the module would jump into the pool.
        if let Some(t) = self.tree().filter(|_| crate::modules::require(crate::modules::MOSQUITO)) {
            t.die();
        }
        self.controller.die();
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        use hk_sim::mosquito::Clip;
        let ActorController::Mosquito { clips, .. } = spec.controller else {
            panic!("Mosquito runtime with other metadata")
        };
        match self.tree().map_or_else(|| self.controller.clip(), |t| t.clip()) {
            Clip::Idle => spec.walk_clip,
            Clip::TurnToIdle => spec.turn_clip,
            Clip::Startle => clips[0],
            Clip::AttackAntic => clips[1],
            Clip::Attack => clips[2],
            Clip::DeathAir => clips[3],
        }
    }
}
/// Moss Walker: the controller owns the burial, the walk velocity, the turns
/// and the clips; this runtime casts the rays it asks for and runs the
/// gravity body.
#[derive(Clone, Copy)]
struct MossWalkerRuntime {
    controller: hk_sim::moss_walker::MossWalker,
    animation_tick: u32,
    /// The placement's original trees (hk_sim::moss_walker_fsm), which drive it instead of `controller` when
    /// host/critter_families.json switches the `moss_walker` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl MossWalkerRuntime {
    /// Its trees when they drive it (dev builds), else None.
    // One copy for its many callers: the resident image is short.
    #[inline(never)]
    fn tree(&self) -> Option<&'static mut hk_sim::moss_walker_fsm::MossWalkerFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree.filter(|_| hk_sim::moss_walker_fsm::switched_on()) {
            return walker_trees::get_moss_walker(h);
        }
        None
    }
    fn facing(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.facing(), |t| t.facing())
    }
    /// Buried (`SetInvincible`), as `MossWalker::hidden`.
    fn hidden(&self) -> bool {
        self.tree().map_or_else(|| self.controller.hidden(), |t| t.hidden())
    }
    fn recoils(&self) -> bool {
        self.tree().map_or_else(|| self.controller.recoils(), |t| t.recoils())
    }
    /// `Recoil::Freeze` zeroed the velocity along the walk.
    fn stopped(&mut self) {
        if let Some(t) = self.tree() {
            t.blocked(true, true);
        }
        self.controller.stopped();
    }
    fn die(&mut self) {
        if let Some(t) = self.tree() {
            t.die();
        }
        self.controller.die();
    }
    /// Whether the placement's y scale is -1 (`ActorController::MossWalker::flip_y`).
    fn flip_y(spec: &ActorSpec) -> bool {
        matches!(spec.controller, ActorController::MossWalker { flip_y: true, .. })
    }
    /// The draw's facing and rotation (Q16 degrees, the draw's convention: the
    /// sprite lands as R(-rotation) * mirror(-facing)). The source transform is
    /// R(quarter) * diag(sx, sy) with the facing -sx; a y scale of -1 is the
    /// same matrix as R(quarter + 180) * diag(-sx, 1).
    fn draw_pose(&self, spec: &ActorSpec, quarter: i8) -> (i32, i32) {
        let facing = self.facing();
        if Self::flip_y(spec) {
            (-facing, -(quarter as i32 * 90 + 180) * ONE)
        } else {
            (facing, -(quarter as i32) * 90 * ONE)
        }
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        use hk_sim::moss_walker::Clip;
        let ActorController::MossWalker { clips, .. } = spec.controller else {
            panic!("Moss Walker runtime with other metadata")
        };
        match self.tree().map_or_else(|| self.controller.clip(), |t| t.clip()) {
            Clip::Walk => spec.walk_clip,
            Clip::Turn => spec.turn_clip,
            Clip::Rest => clips[0],
            Clip::Shake => clips[1],
            Clip::Appear => clips[2],
            Clip::Bury => clips[3],
        }
    }
}
/// Fat Fly (Obble): the controller owns the flight angle, the attack cycle and the
/// facing; this runtime moves the gravity-free body and reports the side it was stopped on.
#[derive(Clone, Copy)]
struct FatFlyRuntime {
    controller: hk_sim::fat_fly::FatFly,
    animation_tick: u32,
    /// The placement's original trees (hk_sim::fat_fly_fsm), which drive it instead of `controller` when
    /// host/critter_families.json switches the `fat_fly` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl FatFlyRuntime {
    /// Its trees when they drive it (dev builds), else None.
    fn tree(&self) -> Option<&'static mut hk_sim::fat_fly_fsm::FatFlyFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_fat_fly(h);
        }
        None
    }
    fn facing(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.facing(), |t| t.facing())
    }
    fn clip(&self) -> hk_sim::fat_fly::Clip {
        self.tree().map_or_else(|| self.controller.clip(), |t| t.clip())
    }
    fn die(&mut self) {
        if let Some(t) = self.tree() {
            t.die();
        }
        self.controller.die();
    }
}
/// Moss Charger: the controller owns the tuft, the charge, the burst and the run, the
/// clips and the frame's box; this runtime casts the rays it asks for and moves the body.
#[derive(Clone, Copy)]
struct MossChargerRuntime {
    controller: hk_sim::moss_charger::MossCharger,
    animation_tick: u32,
    /// The placement's original `Mossy Control` tree (hk_sim::moss_charger_fsm), which drives it instead of `controller`
    /// when host/critter_families.json switches the `moss_charger` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl MossChargerRuntime {
    /// Its tree when it drives it (dev builds), else None.
    #[inline(never)]
    fn tree(&self) -> Option<&'static mut hk_sim::moss_charger_fsm::MossChargerFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree.filter(|_| hk_sim::moss_charger_fsm::switched_on()) {
            return walker_trees::get_moss_charger(h);
        }
        None
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::MossCharger { clips, .. } = spec.controller else {
            panic!("Moss Charger runtime with other metadata")
        };
        clips[self.tree().map_or_else(|| self.controller.clip(), |t| t.clip()) as usize]
    }
    fn dir(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.dir(), |t| t.dir())
    }
    fn visible(&self) -> bool {
        self.tree().map_or_else(|| self.controller.visible(), |t| t.visible())
    }
    fn invincible(&self) -> bool {
        self.tree().map_or_else(|| self.controller.invincible(), |t| t.invincible())
    }
    fn collider(&self) -> Option<[i32; 4]> {
        match self.tree() {
            Some(t) => t.collider(),
            None => self.controller.collider(),
        }
    }
    fn die(&mut self) {
        if let Some(t) = self.tree() {
            t.die();
        }
        self.controller.die();
    }
}
/// Rolling Baldur: the controller owns the roll speed, launches and clips;
/// this runtime runs the gravity body and reports wall/ground contacts.
#[derive(Clone, Copy)]
struct BaldurRuntime {
    controller: hk_sim::baldur::Baldur,
    animation_tick: u32,
    clip: hk_sim::baldur::Clip,
    vx: i32,
    wall: bool,
    /// The placement's original `Roller` tree (hk_sim::baldur_fsm), which drives it instead of `controller` when
    /// host/critter_families.json switches the `baldur` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl BaldurRuntime {
    /// Its tree when it drives it (dev builds), else None.
    #[inline(never)]
    fn tree(&self) -> Option<&'static mut hk_sim::baldur_fsm::BaldurFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree.filter(|_| hk_sim::baldur_fsm::switched_on()) {
            return walker_trees::get_baldur(h);
        }
        None
    }
    fn facing(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.facing(), |t| t.facing())
    }
    fn rolling(&self) -> bool {
        self.tree().map_or_else(|| self.controller.phase() == hk_sim::baldur::Phase::Roll, |t| t.rolling())
    }
    fn die(&mut self) {
        if let Some(t) = self.tree() {
            t.die();
        }
        self.controller.die();
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        use hk_sim::baldur::Clip;
        let ActorController::Baldur {
            start_clip,
            roll_clip,
            stop_clip,
        } = spec.controller
        else {
            panic!("Baldur runtime with other metadata")
        };
        match self.clip {
            Clip::Idle => spec.walk_clip,
            Clip::Start => start_clip,
            Clip::Roll => roll_clip,
            Clip::Stop => stop_clip,
        }
    }
}
/// Aspid Hunter: the controller owns velocity, facing, clips and the shot cue.
#[derive(Clone, Copy)]
struct AspidRuntime {
    controller: hk_sim::aspid::Aspid,
    activation: u8,
    animation_tick: u32,
    clip: hk_sim::aspid::Clip,
    /// The placement's original trees (hk_sim::aspid_fsm), which drive it instead of `controller` when
    /// host/critter_families.json switches the `aspid` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl AspidRuntime {
    /// Its trees when they drive it (dev builds), else None.
    fn tree(&self) -> Option<&'static mut hk_sim::aspid_fsm::AspidFsm> {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_aspid(h);
        }
        None
    }
    fn facing(&self) -> i32 {
        self.tree().map_or_else(|| self.controller.facing(), |t| t.facing())
    }
    fn velocity(&self) -> [i32; 2] {
        self.tree().map_or_else(|| self.controller.velocity(), |t| t.velocity())
    }
    fn die(&mut self) {
        if let Some(t) = self.tree() {
            t.die();
        }
        self.controller.die();
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        use hk_sim::aspid::Clip;
        let ActorController::Aspid { fire_clip, .. } = spec.controller else {
            panic!("Aspid runtime with other metadata")
        };
        match self.clip {
            Clip::Fly => spec.walk_clip,
            Clip::TurnToFly => spec.turn_clip,
            Clip::FireLong => fire_clip,
        }
    }
}
/// Hatcher: the controller owns velocity, facing, clips and the release cue.
#[derive(Clone, Copy)]
struct HatcherRuntime {
    controller: hk_sim::hatcher::Hatcher,
    activation: u8,
    animation_tick: u32,
    clip: hk_sim::hatcher::Clip,
    /// The placement's original trees (hk_sim::hatcher_fsm), which drive the Hatcher instead of `controller` when
    /// host/critter_families.json switches the `hatcher` row on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl HatcherRuntime {
    /// The facing and velocity of its trees when they drive it, else the controller's.
    fn facing(&self) -> i32 {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_hatcher(h).map_or(-1, |t| t.facing());
        }
        self.controller.facing()
    }
    fn velocity(&self) -> [i32; 2] {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_hatcher(h).map_or([0; 2], |t| t.velocity());
        }
        self.controller.velocity()
    }
    fn die(&mut self) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(t) = self.tree.and_then(walker_trees::get_hatcher) {
            t.die();
        }
        self.controller.die();
    }
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::Hatcher { fire_clip, .. } = spec.controller else {
            panic!("Hatcher runtime with other metadata")
        };
        match self.clip {
            hk_sim::hatcher::Clip::Fly => spec.walk_clip,
            hk_sim::hatcher::Clip::Fire => fire_clip,
        }
    }
}
/// Zombie Shield: the controller owns the Walker underneath it, the shield,
/// the two attack chains and every clip; this runtime runs the gravity body
/// and answers the nail through the controller's own direction guard.
#[derive(Clone, Copy)]
struct ZombieShieldRuntime {
    controller: hk_sim::zombie_shield::ZombieShield,
    rng: u32,
    animation_tick: u32,
    /// `nail_clash_tink` answered the sword that is out already.
    parried: bool,
}
impl ZombieShieldRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::ZombieShield { clips, .. } = spec.controller else {
            panic!("Zombie Shield runtime with other metadata")
        };
        match self.controller.clip().slot() {
            Some(slot) => clips[slot],
            None if self.controller.clip() == hk_sim::zombie_shield::Clip::Turn => spec.turn_clip,
            None => spec.walk_clip,
        }
    }
    fn completed(&self, spec: &ActorSpec, room: &Room) -> Option<hk_sim::zombie_shield::Animation> {
        let token = self.controller.animation()?;
        let id = self.clip(spec) as usize;
        assert!(id < room.counts[4], "Zombie Shield clip not resident");
        let clip = room.clip(id);
        assert!(clip[1] != 0 && clip[2] != 0, "empty Zombie Shield clip");
        // Only Once clips complete; the walk and idle loops never do, which is
        // what keeps the two attack chains on their own cooked frame counts.
        if clip[3] & 65535 == 2
            && psx_math::WideU::mul(self.animation_tick, clip[2]) >= psx_math::WideU::mul(clip[1], 60 * 65536)
        {
            Some(token)
        } else {
            None
        }
    }
    /// `Shield Start`'s `RandomInt(60, 100)`, inclusive at both ends, from the
    /// per-actor generator rather than a claim on Unity's global sequence.
    fn counter(rng: &mut u32, [hi, lo]: [u16; 2]) -> u16 {
        *rng = NrLcg::step(*rng);
        lo + (*rng % (hi - lo + 1) as u32) as u16
    }
}
/// Husk Guard: the controller owns every velocity and clip; this runtime runs
/// the gravity body, the clip clock and the `Swipe` hitbox's life.
#[derive(Clone, Copy)]
struct HuskGuardRuntime {
    controller: hk_sim::husk_guard::HuskGuard,
    animation_tick: u32,
    /// Ticks the armed `Swipe` has left (`DeactivateAfter2dtkAnimation`).
    swipe_left: u16,
    /// Its `Run` footstep loop holds the scene voice.
    run_loop: bool,
}
/// Husk Guard journey telemetry: swipes that took masks, the first one's tick in the Swipe clip
/// (1 based), and a bit per sound the guard has made (`husk_guard_sound`).
#[no_mangle]
pub static mut HK_HG_SWIPE_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_HG_SWIPE_TICK: u32 = 0;
#[no_mangle]
pub static mut HK_HG_SOUNDS: u32 = 0;
/// Sound bits of `HK_HG_SOUNDS`.
const HG_AWAKE: u32 = 1;
const HG_PREPARE: u32 = 2;
const HG_CLUB: u32 = 4;
const HG_JUMP: u32 = 8;
const HG_LAND: u32 = 16;
const HG_RUN: u32 = 32;
const HG_DEATH: u32 = 64;
fn husk_guard_heard(bit: u32) {
    unsafe { HK_HG_SOUNDS |= bit }
}
/// `AudioPlayerOneShot`s of the guard's clips. `Anticipate` and `Stomp Antic` pick one of three
/// club-prepare clips with equal weights at pitch 0.9 to 1.0; `Stomp Jump` and `Land` play the
/// False Knight's clips at pitch 1.2. The other states play nothing (`Run`'s loop is
/// `HuskGuardRuntime::run_loop`).
fn husk_guard_sound(clip: hk_sim::husk_guard::Clip) {
    use crate::scene_sfx as bank;
    use hk_sim::husk_guard::Clip;
    static mut RANDOM: u32 = 0x7a67_6431;
    match clip {
        Clip::Wake | Clip::Startle => {
            husk_guard_heard(HG_AWAKE);
            bank::play(bank::ZOMBIE_GUARD_AWAKE)
        }
        Clip::Anticipate | Clip::StompAntic => {
            let r = unsafe {
                RANDOM = NrLcg::step(RANDOM);
                RANDOM >> 8
            };
            husk_guard_heard(HG_PREPARE);
            let event = match r % 3 {
                0 => bank::ZOMBIE_GUARD_CLUB_PREPARE,
                1 => bank::ZOMBIE_GUARD_CLUB_PREPARE_2,
                _ => bank::ZOMBIE_GUARD_CLUB_PREPARE_3,
            };
            bank::play_pitched(event, 3686 + (r >> 2) % 410);
        }
        Clip::StompJump => {
            husk_guard_heard(HG_JUMP);
            bank::play_pitched(bank::FALSE_KNIGHT_JUMP, 4915)
        }
        Clip::StompLand => {
            husk_guard_heard(HG_LAND);
            bank::play_pitched(bank::FALSE_KNIGHT_LAND_1ST_TIME, 4915)
        }
        _ => {}
    }
}
impl HuskGuardRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::HuskGuard { clips, .. } = spec.controller else {
            panic!("Husk Guard runtime with other metadata")
        };
        match self.controller.clip().slot() {
            Some(slot) => clips[slot],
            None if self.controller.clip() == hk_sim::husk_guard::Clip::Turn => spec.turn_clip,
            None => spec.walk_clip,
        }
    }
    fn completed(&self, spec: &ActorSpec, room: &Room) -> Option<hk_sim::husk_guard::Animation> {
        let token = self.controller.animation()?;
        let clip = room.clip(self.clip(spec) as usize);
        if clip[3] & 65535 == 2
            && psx_math::WideU::mul(self.animation_tick, clip[2]) >= psx_math::WideU::mul(clip[1], 60 * 65536)
        {
            Some(token)
        } else {
            None
        }
    }
}
/// Blocker: a turret with no body of its own. It never moves, never falls and
/// never recoils, so this runtime is the controller, its clip clock and the
/// generator the two `Random` draws come out of, and nothing else.
#[derive(Clone, Copy)]
struct BlockerRuntime {
    controller: hk_sim::blocker::Blocker,
    rng: u32,
    animation_tick: u32,
}
impl BlockerRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::Blocker { clips, .. } = spec.controller else {
            panic!("Blocker runtime with other metadata")
        };
        match self.controller.clip().slot() {
            Some(slot) => clips[slot],
            None if self.controller.clip() == hk_sim::blocker::Clip::Closed => spec.turn_clip,
            None => spec.walk_clip,
        }
    }
    fn completed(&self, spec: &ActorSpec, room: &Room) -> Option<hk_sim::blocker::Animation> {
        let token = self.controller.animation()?;
        let id = self.clip(spec) as usize;
        assert!(id < room.counts[4], "Blocker clip not resident");
        let clip = room.clip(id);
        assert!(clip[1] != 0 && clip[2] != 0, "empty Blocker clip");
        // Only Once clips complete. Idle and Closed are the two loops, and both
        // are left on a sense rather than on a `Tk2dWatchAnimationEvents`.
        if clip[3] & 65535 == 2
            && psx_math::WideU::mul(self.animation_tick, clip[2]) >= psx_math::WideU::mul(clip[1], 60 * 65536)
        {
            Some(token)
        } else {
            None
        }
    }
    /// `WaitRandom(0.8, 1.2)` and `RandomFloat(X Speed Min, X Speed Max)`, both
    /// inclusive, from the per-actor generator rather than Unity's own.
    fn sample(rng: &mut u32, [lo, hi]: [i32; 2]) -> i32 {
        *rng = NrLcg::step(*rng);
        lo + (*rng % (hi - lo + 1) as u32) as i32
    }
}
/// Greenpath Pigeon: a critter with one hit point, a trigger-only collider and
/// nothing to solve against. Perched it costs one circle test a tick and a
/// raycast only on the frames the hero is already inside the circle, which is
/// what the source's own trigger gates its raycast on.
#[derive(Clone, Copy)]
struct PigeonRuntime {
    controller: hk_sim::pigeon::Pigeon,
    animation_tick: u32,
    /// Ticks until the generic range `FSM`'s one `Check` (`Pause` waits a frame), 0 for a bird without one
    /// (the controller carries the authored range from the scene).
    near_gone: u8,
    spawn_range: u8,
    /// The placement's original trees (hk_sim::pigeon_fsm), which drive the bird instead of `controller` when
    /// host/critter_families.json switches the family on (dev builds only): a handle on `walker_trees`.
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl PigeonRuntime {
    fn clip(&self, spec: &ActorSpec) -> u16 {
        let ActorController::Pigeon { clips, .. } = spec.controller else {
            panic!("Pigeon runtime with other metadata")
        };
        let clip = self.bird_clip();
        match clip.slot() {
            Some(slot) => clips[slot],
            None if clip == hk_sim::pigeon::Clip::Fly => spec.turn_clip,
            None => spec.walk_clip,
        }
    }
    /// The clip, phase and mirror the bird shows: its trees' when they drive it, else the controller's.
    fn bird_clip(&self) -> hk_sim::pigeon::Clip {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_pigeon(h).map_or(hk_sim::pigeon::Clip::Idle1, |t| t.clip());
        }
        self.controller.clip()
    }
    fn phase(&self) -> hk_sim::pigeon::Phase {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_pigeon(h).map_or(hk_sim::pigeon::Phase::Gone, |t| t.phase());
        }
        self.controller.phase()
    }
    fn facing(&self) -> i32 {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_pigeon(h).map_or(-1, |t| t.facing());
        }
        self.controller.facing()
    }
    fn velocity(&self) -> [i32; 2] {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_pigeon(h).map_or([0; 2], |t| t.velocity());
        }
        self.controller.velocity()
    }
    fn leave(&mut self) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(t) = self.tree.and_then(walker_trees::get_pigeon) {
            // hk_sim::pigeon_fsm rides the `pigeon` module.
            if crate::modules::require(crate::modules::PIGEON) {
                t.leave();
            }
        }
        self.controller.leave();
    }
    fn die(&mut self) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(t) = self.tree.and_then(walker_trees::get_pigeon) {
            if crate::modules::require(crate::modules::PIGEON) {
                t.die();
            }
        }
        self.controller.die();
    }
}
/// One member of a Hatcher's cage. `Inert` is the parked state and costs one
/// test a tick: no senses, no body, no clip clock and no draw.
#[derive(Clone, Copy)]
struct BabyRuntime {
    controller: hk_sim::hatcher::Baby,
    animation_tick: u32,
    /// The placement's original tree (hk_sim::hatcher_fsm), when host/critter_families.json switches the `hatcher_baby` row on
    /// (dev builds only).
    #[cfg(feature = "dev-ram-8m")]
    tree: Option<walker_trees::Handle>,
}
impl BabyRuntime {
    fn phase(&self) -> hk_sim::hatcher::BabyPhase {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_baby(h).map_or(hk_sim::hatcher::BabyPhase::Inert, |t| t.phase());
        }
        self.controller.phase()
    }
    fn facing(&self) -> i32 {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_baby(h).map_or(-1, |t| t.facing());
        }
        self.controller.facing()
    }
    fn velocity(&self) -> [i32; 2] {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(h) = self.tree {
            return walker_trees::get_baby(h).map_or([0; 2], |t| t.velocity());
        }
        self.controller.velocity()
    }
    fn release(&mut self, velocity: [i32; 2]) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(t) = self.tree.and_then(walker_trees::get_baby) {
            t.release(velocity);
        }
        self.controller.release(velocity);
    }
    fn park(&mut self) {
        #[cfg(feature = "dev-ram-8m")]
        if let Some(t) = self.tree.and_then(walker_trees::get_baby) {
            t.park();
        }
        self.controller.park();
    }
}
/// Releases a scene may make on one frame. A Hatcher's own cycle is at least
/// 140 ticks, so this is only reachable with five Hatchers in one scene, and
/// the most any admitted scene has is the three in Crossroads_27. A Hatcher
/// that finds the buffer full is told the cage is empty, so it takes the
/// source's own `CANCEL` path back to Distance Fly instead of losing a spawn.
const RELEASES: usize = 4;
/// Source `Spitter Shot R`: a gravity 0.05 dynamic body that damages the hero
/// on contact and plays Impact where it hits terrain or the hero.
///
/// The False Knight's `Falling Barrel` rides the same pool. It is the same
/// shape of object: a trigger box on a dynamic body that damages the hero and
/// ends on terrain, and its own `PersonalObjectPool` reserve is also eight, so
/// sharing costs neither a second array nor a second integrate-and-collide
/// loop. Only one of the two can ever be live, because Crossroads_10 is the
/// only room with a boss and it carries no Aspid.
///
/// Brooding Mawlek's `Shot Mawlek NoDrip` rides it too: the Blocker's goop
/// again, 25 at once from the super spit plus the Head's one at a time. The
/// pool is 32 so a whole spray is on screen at once, as the source's global
/// pool has it, rather than the oldest eight; Crossroads_09 has no other
/// shooter.
pub const SHOTS: usize = 32;
const _: () = assert!(
    SHOTS >= hk_sim::false_knight::BARREL_POOL,
    "the shared projectile pool must hold FK Barrel Summon's whole reserve"
);
const SHOT_GRAVITY: i32 = 3 * ONE; // .05 * 60
/// The Blocker's `Shot Mawlek`: the same box and the same damage as the Aspid's
/// bullet, on twelve times the gravity, which is the whole of the difference
/// between a spit that flies flat and a goop that is lobbed over a gap.
const GOOP_GRAVITY: i32 = 36 * ONE; // .6 * 60
const SHOT_HALF: [i32; 2] = [20992, 18432]; // .640625 x .5625 before EnemyBullet.Update
const IMPACT_TICKS: u32 = 18; // six frames at 20 fps
/// The Grass Ball's CircleCollider2D radius 0.4, as the pool's box.
const GRASS_BALL_HALF: [i32; 2] = [26214, 26214];
/// Which source prefab a pooled projectile is. All three are a box on a
/// dynamic body that damages the hero and ends on terrain; they differ in
/// gravity, and the barrel also in size, damage and having no Impact clip.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ShotKind {
    /// `Spitter Shot R`, the Aspid's.
    Spit,
    /// `Shot Mawlek`, the Blocker's.
    Goop,
    /// `Falling Barrel`, `FK Barrel Summon`'s.
    Barrel,
    Batted,
    BattedContact,
    /// `Shot Mawlek NoDrip`, the Blocker's goop under another prefab, drawn
    /// from the Mawlek's own bank rather than the scene's clip table.
    Mawlek,
    /// The Moss Knight's `Grass Ball`: gravity 1, a 0.4 radius, it hurts the
    /// Knight without ending and breaks on terrain; drawn from the knight's
    /// bank (`shot_clip` is the bank's anchor clip).
    GrassBall,
    /// The Plant Turret's `Spike Ball` (host/plant_turret.py): gravity 0.05, a 0.4 radius, DamageHero 1; it breaks on
    /// terrain and on the hero, with no impact clip.
    SpikeBall,
}
/// `RunnerEventKind::Fire`'s `impact_clip` for a `Spike Ball` (it has no impact clip).
const SPIKE_BALL: u16 = 0xfffd;
#[derive(Clone, Copy)]
struct Shot {
    scene: u8,
    // The last byte of padding holds the EnemyBullet.OnEnable scale roll.
    scale_roll: u8,
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
    animation_tick: u32,
    impact: bool,
    kind: ShotKind,
    shot_clip: u16,
    impact_clip: u16,
}
const _: () = assert!(core::mem::size_of::<Option<Shot>>() == 28);

/// Shared by the drawn sprite and physics. Rotation is in Q16 degrees.
#[derive(Clone, Copy)]
struct BulletPose {
    scale: [i32; 2],
    angle: i32,
}

impl BulletPose {
    fn scaled(self, axis: usize, d: i32) -> i32 {
        psx_math::int32::mul_shr_i32(d, self.scale[axis], 16)
    }
}

impl Shot {
    // EnemyBullet.Update rewrites localScale, replacing the .7 transform
    // on Spitter Shot R. The renderer undoes the cook's baked scale below.
    // Sharedassets32:198 and :223, sharedassets34:197 (Shot Mawlek NoDrip).
    #[inline(never)]
    fn bullet_pose(&self) -> BulletPose {
        let spit = self.kind == ShotKind::Spit;
        let base = if spit { 52429 } else { 75366 + (self.scale_roll as i32 * 19661 + 127) / 255 };
        if self.impact {
            return BulletPose { scale: [base; 2], angle: self.vx };
        }
        let angle = psx_math::sincos::atan2_q12(self.vy, self.vx) as i32 * 5760;
        let speed = hk_sim::fixed::hypot(self.vx, self.vy) as i32;
        let stretch = hk_sim::fixed::mul_div_i32(speed, if spit { 14 } else { 12 }, 1000);
        // The original compares 1+stretch with a lower bound <= 1 and
        // 1-stretch with an upper bound >= 1. Neither clamp can change it.
        let delta = psx_math::int32::mul_shr_i32(base, stretch, 16);
        BulletPose { scale: [base + delta, base - delta], angle }
    }

    #[inline(never)]
    fn bullet_verts(&self, b: [i32; 4], camera: (i32, i32)) -> [(i16, i16); 4] {
        let mut pose = self.bullet_pose();
        let baked = if self.kind == ShotKind::Spit { 36700 } else { 75366 };
        pose.scale = pose.scale.map(|s| hk_sim::fixed::mul_div_i32(s, ONE, baked));
        project_box_turned(
            core::array::from_fn(|i| pose.scaled(i & 1, b[i])), (self.x, self.y), -1, camera, 0,
            Some(crate::world::debris::Rotation::new(-pose.angle)),
        )
    }
    // The barrel has no impact clip. Its word holds the per-pool-object
    // Q14 RandomScale and a fresh spin sign from the spawn's random x.
    #[inline(never)]
    fn barrel_angle(&self) -> i32 {
        let angle = (self.animation_tick % 30) as i32 * (12 * ONE);
        if self.impact_clip & 0x8000 == 0 { angle } else { -angle }
    }
    fn barrel_scale(&self, d: i32) -> i32 {
        psx_math::int32::mul_shr_i32(d, i32::from(self.impact_clip & 0x7fff), 14)
    }
    // Falling Barrel Control / Break, AudioPlayerOneShotSingle.
    #[inline(never)]
    fn break_barrel(&self) {
        unsafe { HK_FK_BARRELS_BROKEN = HK_FK_BARRELS_BROKEN.saturating_add(1) }
        // SpawnBlood has exactly Corpse.Smash's range, velocity and angle.
        crate::hit_fx::smash([self.x, self.y], false);
        crate::fx::raise(self.scene as usize, crate::fx::FK_BARREL, [self.x, self.y]);
        crate::scene_sfx::play_at_pitch(crate::scene_sfx::WAGON_DEATH, [self.x, self.y], 3482, 4710);
    }
    fn is_barrel(&self) -> bool {
        matches!(self.kind, ShotKind::Barrel | ShotKind::Batted | ShotKind::BattedContact)
    }
    // sharedassets140:137 Init. iTweenScaleTo ease 21 is linear.
    // Apply it to the trigger as well as the SpriteRenderer.
    fn spike_scale(&self, d: i32) -> i32 {
        (d * (6 + self.animation_tick.min(6) as i32)) / 12
    }
    fn spike_angle(&self) -> i32 {
        // ±400 on a mass 1, radius .4 disc for 20 ms reaches the
        // source Physics2DSettings rotation limit of 360 degrees/s.
        let angle = (self.animation_tick.saturating_sub(6) % 60) as i32 * (6 * ONE);
        if self.impact_clip & 0x8000 == 0 { angle } else { -angle }
    }

    #[inline(never)]
    fn spike_hit(&self, breaking: bool) {
        let at = [self.x, self.y];
        crate::fx::raise(self.scene as usize, crate::fx::SPIKE_STRIKE, at);
        let sound = if breaking {
            crate::fx::raise(self.scene as usize, crate::fx::SPIKE_BALL, at);
            crate::fx::spike_bits(self.scene as usize, at, self.vx, self.vy);
            crate::scene_sfx::PLANT_TURRET_PROJECTILE_BREAK
        } else {
            crate::camera::request(crate::camera::Shake::Kill);
            crate::scene_sfx::MOSS_KNIGHT_PROJECTILE_BREAK
        };
        crate::scene_sfx::play_at(sound, at);
    }

    // sharedassets140:137 waits 0.1 s before arming the projectile.
    // Nail Hit sets velocity immediately and re-enters Idle after 0.15 s.
    // The spare impact clip field counts the ticks to the next trigger.
    #[inline(never)]
    fn spike_triggers(shots: &mut [Option<Shot>; SHOTS], live: &mut u32, scene: usize, attacks: &HeroAttacks) -> u32 {
        use hk_sim::hero_attack::Source;
        let mut mask = 0;
        let mut slots = *live;
        *live = 0;
        while slots != 0 {
            let idx = slots.trailing_zeros();
            slots &= slots - 1;
            let slot = &mut shots[idx as usize];
            let Some(s) = slot else { continue };
            if s.kind != ShotKind::SpikeBall || s.scene as usize != scene {
                continue;
            }
            // On a TERRAIN trigger, Pause leaves the projectile in place for
            // one physics step before playing Break. Bit 15 is the spin.
            if s.impact_clip & 0x4000 != 0 {
                s.spike_hit(true);
                *slot = None;
                continue;
            }
            *live |= 1 << idx;
            // Burst Grass loops at 50 particles/s until Break. Preserve
            // the trajectory by emitting at the actual position each tick.
            if s.animation_tick % 6 != 0 {
                crate::fx::raise(scene, crate::fx::SPIKE_TRAIL, [s.x, s.y]);
            }
            if s.animation_tick < 6 { continue; }
            if s.impact_clip & 0x7fff != 0 {
                s.impact_clip -= 1;
            }
            if s.impact_clip & 0x7fff == 0 {
                let [x, y] = s.half();
                let body = [s.x - x, s.y - y, s.x + x, s.y + y];
                if attacks.iter().any(|h| matches!(h.source, Source::Fireball | Source::Quake | Source::Scream) && h.hits(body)) {
                    s.impact_clip |= 0x4000;
                    continue;
                }
                if let Some(nail) = attacks.slash().filter(|h| h.hits(body)) {
                    const SPEED: i32 = 22 * ONE;
                    (s.vx, s.vy) = match nail.cardinal() {
                        0 => (SPEED, 0),
                        1 => (0, SPEED),
                        2 => (-SPEED, 0),
                        _ => (0, -SPEED),
                    };
                    s.impact_clip |= 9;
                    s.spike_hit(false);
                }
            }
            // damages_enemy is independent of the controller's trigger wait.
            mask |= 1 << idx;
        }
        mask
    }

    #[inline(never)]
    fn spike_contact(shots: &mut [Option<Shot>; SHOTS], mut mask: u32, target: [i32; 4]) -> Option<u8> {
        if target[0] >= target[2] || target[1] >= target[3] { return None; }
        while mask != 0 {
            let slot = &mut shots[mask.trailing_zeros() as usize];
            mask &= mask - 1;
            let Some(s) = slot else { continue };
            if s.impact_clip & 0x4000 != 0 { continue; }
            let r = s.half()[0];
            let dx = s.x - s.x.clamp(target[0], target[2]);
            let dy = s.y - s.y.clamp(target[1], target[3]);
            if dx.abs() <= r && dy.abs() <= r && dx*dx + dy*dy <= r*r {
                let direction = hk_sim::thorns::cardinal(s.vx, s.vy);
                s.impact_clip |= 0x4000;
                return Some(direction);
            }
        }
        None
    }

    fn box_shape(&self) -> ([i32; 2], i32, i32) {
        if self.is_barrel() {
            (hk_sim::false_knight::BARREL_HALF.map(|d| self.barrel_scale(d)), 0, self.barrel_angle())
        } else {
            let pose = self.bullet_pose();
            let extents = core::array::from_fn(|i| pose.scaled(i, SHOT_HALF[i]).abs());
            (extents, pose.scaled(0, 512), pose.angle)
        }
    }

    fn has_box(&self) -> bool {
        !matches!(self.kind, ShotKind::SpikeBall | ShotKind::GrassBall)
    }

    // After broad phase, move the other collider into projectile-local space.
    // The existing polygon test handles concave nail outlines as well as boxes.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn box_contact(&self, b: [i32; 4], points: &[[i32; 2]]) -> bool {
        let [l, bottom, r, top] = b;
        let corners = [[l, bottom], [r, bottom], [r, top], [l, top]];
        let shape = if points.is_empty() { &corners[..] } else { points };
        let mut local = [[0; 2]; hk_sim::hero_attack::MAX_POINTS];
        let ([x, y], offset, angle) = self.box_shape();
        let turn = crate::world::debris::Rotation::new(-angle);
        for (dst, p) in local.iter_mut().zip(shape) {
            *dst = turn.apply([p[0] - self.x, p[1] - self.y]);
        }
        let bounds = [offset - x, -y, offset + x, y];
        if shape.len() == 2 {
            hk_sim::terrain_thunk::edge_in_box(
                [local[0][0], local[0][1], local[1][0], local[1][1]], bounds,
            )
        } else {
            hk_sim::polygon_hits_box(&local[..shape.len()], bounds)
        }
    }

    // sharedassets48:147, Idle -> Check Direct. The trigger is an entry,
    // so staying in the same nail polygon must not reset the arc each tick.
    fn bat_barrel(&mut self, slash: Option<&hk_sim::hero_attack::HeroHit>) -> Option<[i32; 4]> {
        if !self.is_barrel() {
            return None;
        }
        let [x, y] = self.half();
        let bounds = [self.x - x, self.y - y, self.x + x, self.y + y];
        if let Some(hit) = slash.filter(|h| overlap(h.bounds, bounds) && self.box_contact(h.bounds, h.points())) {
            if self.kind != ShotKind::BattedContact {
                const SPEED: i32 = 45 * ONE;
                (self.vx, self.vy) = match hit.cardinal() {
                    0 => (SPEED, 0),
                    1 => (0, SPEED),
                    2 => (-SPEED, 0),
                    _ => (0, -SPEED),
                };
                self.kind = ShotKind::BattedContact;
            }
        } else if self.kind == ShotKind::BattedContact {
            self.kind = ShotKind::Batted;
        }
        (self.kind != ShotKind::Barrel).then_some(bounds)
    }

    fn gravity(&self) -> i32 {
        match self.kind {
            ShotKind::Spit | ShotKind::SpikeBall => SHOT_GRAVITY,
            ShotKind::Goop | ShotKind::Mawlek => GOOP_GRAVITY,
            ShotKind::Barrel => hk_sim::false_knight::BARREL_GRAVITY,
            ShotKind::Batted | ShotKind::BattedContact => 18 * ONE, // 0.30 gravity scale
            ShotKind::GrassBall => hk_sim::moss_knight::GRAVITY,
        }
    }
    #[inline(never)]
    fn half(&self) -> [i32; 2] {
        if self.has_box() {
            // Conservative world box of the spinning source collider.
            let ([x, y], offset, angle) = self.box_shape();
            let turn = crate::world::debris::Rotation::new(angle);
            let a = turn.apply([x + offset.abs(), 0]);
            let b = turn.apply([0, y]);
            [a[0].abs() + b[0].abs(), a[1].abs() + b[1].abs()]
        } else if self.kind == ShotKind::SpikeBall {
            [self.spike_scale(GRASS_BALL_HALF[0]); 2]
        } else {
            GRASS_BALL_HALF
        }
    }
    fn damage(&self) -> u16 {
        if self.is_barrel() {
            hk_sim::false_knight::BARREL_DAMAGE
        } else {
            1
        }
    }
}
const WAVES: usize = 2;
/// Does the movement segment cross any terrain edge (closed endpoints)?
fn segment_hits_terrain(
    a: [i32; 2],
    b: [i32; 2],
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> bool {
    (0..count).any(|i| segment_crosses(a, b, edge(i)))
}
/// `segment_hits_terrain` over a copied edge list and the edges `mask` selects:
/// a crossing point is on the segment, so an edge whose x range misses the
/// segment's cannot cross it.
#[inline(never)]
fn segment_hits_edges(
    a: [i32; 2],
    b: [i32; 2],
    edges: &[[i32; 4]],
    mask: hk_sim::runner_senses::EdgeMask,
) -> bool {
    let mut hit = false;
    let _ = hk_sim::runner_senses::each_edge(edges.len(), mask, |i| {
        hit = hit || segment_crosses(a, b, edges[i]);
        Ok(())
    });
    hit
}
#[inline(never)]
pub(crate) fn segment_crosses(a: [i32; 2], b: [i32; 2], e: [i32; 4]) -> bool {
    // `e == [0; 4]` (removed terrain) as one compare instead of a memcmp call.
    if e[0] | e[1] | e[2] | e[3] == 0 {
        return false;
    }
    // Coordinates are inside +/-512 units, so every difference fits a word.
    let (rx, ry) = (b[0] - a[0], b[1] - a[1]);
    let (sx, sy) = (e[2] - e[0], e[3] - e[1]);
    let den = Wide::mul(rx, sy).mul_sub(ry, sx);
    if den.is_zero() {
        return false;
    }
    let (qx, qy) = (e[0] - a[0], e[1] - a[1]);
    let (mut t, mut u, mut d) = (
        Wide::mul(qx, sy).mul_sub(qy, sx),
        Wide::mul(qx, ry).mul_sub(qy, rx),
        den,
    );
    if d.is_negative() {
        t = -t;
        u = -u;
        d = -d;
    }
    !t.is_negative() && t <= d && !u.is_negative() && u <= d
}
/// `GetDistance` between two transforms, Q16: the exact floor root. World
/// coordinates stay inside +/-512 units, so the squares stay well below the
/// i64 range.
fn distance_q16(dx: i32, dy: i32) -> i32 {
    hk_sim::fixed::hypot(dx, dy) as i32
}
/// Rotate a local offset by quarter turns counter-clockwise.
fn rotate_quarter(v: [i32; 2], quarter: i32) -> [i32; 2] {
    match quarter.rem_euclid(4) {
        0 => v,
        1 => [-v[1], v[0]],
        2 => [-v[0], -v[1]],
        _ => [v[1], -v[0]],
    }
}
/// Whether the nonnegative fraction `a / b` is below `c / d`: the two cross-products
/// `a * d` and `c * b` compared as exact 128-bit values, built from 32-bit products.
#[inline(never)]
fn ray_fraction_less(a: WideU, b: WideU, c: WideU, d: WideU) -> bool {
    debug_assert!(!b.is_zero() && !d.is_zero());
    WideU::cmp_ratio(a, b, c, d).is_lt()
}
/// `trunc(r * t_num / den)` for `0 <= t_num <= den`: the distance `r` along the ray
/// to the hit.
fn along_ray(r: Wide, t_num: Wide, den: Wide) -> Wide {
    let along = Wide::of_u(t_num.cast_unsigned().scale_by_ratio(r.unsigned_abs().saturate_u32(), den.cast_unsigned()));
    if r.is_negative() {
        -along
    } else {
        along
    }
}
/// Nearest terrain hit of a Climber point ray, as the source raycast on layer
/// 256: origin = position + R(rotation) * (scale * local_origin), direction
/// rotated without scale, bounded by the ray length.
fn climber_ray_hit(
    ray: hk_sim::climber::Ray,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> Option<[i32; 2]> {
    let quarter = ((ray.rotation_degrees_q16 + 45 * ONE).div_euclid(90 * ONE)).rem_euclid(4);
    let local = [
        ray.local_origin[0] * ray.scale_x_sign as i32,
        ray.local_origin[1],
    ];
    let o = rotate_quarter(local, quarter);
    let origin = [ray.position[0] + o[0], ray.position[1] + o[1]];
    let d = rotate_quarter(ray.local_direction, quarter);
    let end = [
        Wide::of(origin[0]).add_w(Wide::mul(d[0], ray.length).sar(16)),
        Wide::of(origin[1]).add_w(Wide::mul(d[1], ray.length).sar(16)),
    ];
    let (ox, oy) = (Wide::of(origin[0]), Wide::of(origin[1]));
    let (rx, ry) = (end[0].sub_w(ox), end[1].sub_w(oy));
    let mut best: Option<(Wide, Wide, [i32; 2])> = None;
    // A hit point is on the ray, so only edges whose x range meets the ray's
    // can hit; the column index skips the rest, in the same index order.
    let bounds = [
        ox.min(end[0]).saturate_i32(),
        oy.min(end[1]).saturate_i32(),
        ox.max(end[0]).saturate_i32(),
        oy.max(end[1]).saturate_i32(),
    ];
    let _ = hk_sim::runner_senses::each_edge(count, edges_near(bounds), |i| {
        let e = edge(i);
        if hk_sim::empty_edge(&e) || !hk_sim::runner_senses::meets(&e, &bounds) {
            return Ok(());
        }
        let (ax, ay) = (Wide::of(e[0]), Wide::of(e[1]));
        let (sx, sy) = (e[2] - e[0], e[3] - e[1]);
        let denominator = rx.times(sy).sub_w(ry.times(sx));
        if denominator.is_zero() {
            return Ok(());
        }
        // origin + t*r = a + u*s, both parameters in [0, 1], scaled by the denominator.
        let (qx, qy) = (ax.sub_w(ox), ay.sub_w(oy));
        let t_num = qx.times(sy).sub_w(qy.times(sx));
        let u_num = qx.mul_w(ry).sub_w(qy.mul_w(rx));
        let (t_num, u_num, den) = if denominator.is_negative() {
            (-t_num, -u_num, -denominator)
        } else {
            (t_num, u_num, denominator)
        };
        if t_num.is_negative() || t_num > den || u_num.is_negative() || u_num > den {
            return Ok(());
        }
        // Cross-products overflow on thin Crossroads_07 blocks. Compare exact
        // fractions by Euclidean division, preserving the first edge on ties.
        if best.is_none_or(|(t, d, _)| {
            ray_fraction_less(t_num.cast_unsigned(), den.cast_unsigned(), t.cast_unsigned(), d.cast_unsigned())
        }) {
            let point = [
                ox.add_w(along_ray(rx, t_num, den)).low(),
                oy.add_w(along_ray(ry, t_num, den)).low(),
            ];
            best = Some((t_num, den, point));
        }
        Ok(())
    });
    best.map(|(_, _, p)| p)
}
const EDGES: usize = crate::world::EDGE_CACHE;
/// Simulation neighbourhood around the active view, in Q16 units (one view).
const NEAR: [i32; 2] = [24 * ONE, 16 * ONE];
/// Unity simulates every actor of the scene; here an actor past `NEAR` holds its state, except a patroller on a fixed path
/// (`Actor::far_patroller`: a compact-tier family that moves without gravity, the Aluba), which keeps advancing with no
/// terrain in bursts: every `FAR_RATE` ticks, staggered by slot, `FAR_RATE` steps at once, so it keeps the source's time. It is
/// not drawn. Every family against its own view's terrain was measured first (12-05) and cost Fungus1_31 its frame rate
/// (3.0 to 14.7 vblanks a frame), so the rest stay held.
const FAR_RATE: u32 = 4;
static mut FAR_TICK: u32 = 0;
/// Off-view advancing (`FAR_RATE`): actor steps taken, ticks that took any, the scanlines (Timer 1) those ticks spent on
/// them in all and at most. Dev builds hold it off while Triangle is held (the first part has no Dream Nail), for an A/B.
#[no_mangle]
pub static mut HK_FAR_STEPS: u32 = 0;
#[no_mangle]
pub static mut HK_FAR_TICKS: u32 = 0;
#[no_mangle]
pub static mut HK_FAR_LINES: u32 = 0;
#[no_mangle]
pub static mut HK_FAR_LINES_MAX: u32 = 0;
/// The scanline counter (Timer 1) the far pass is timed by; the host tests have none.
#[inline(always)]
fn far_line() -> u16 {
    #[cfg(not(test))]
    return psx_io::timers::counter(psx_io::timers::Timer::Timer1);
    #[cfg(test)]
    0
}
#[inline(always)]
fn far_held_off() -> bool {
    #[cfg(feature = "dev-ram-8m")]
    if crate::input::held_buttons() & psx_pad::button::TRIANGLE != 0 {
        return true;
    }
    false
}
// The neighbourhood gate keeps the advancing actors' views few; when they still
// cycle through more views than slots (Crossroads_07: five a tick),
// `runner_senses::edge_block` keeps all but one slot's view to the next tick.
// The active view uses the Knight's validated edge table. Only the
// other views need materialized copies. A stale active table takes the
// ordinary fill path until the Knight refreshes it. Nine views in ten have
// no more than half the largest view's edges, so the room of two full copies
// holds four of those; a larger view takes two slots.
const EDGE_SLOTS: usize = 4;
const SLOT_EDGES: usize = EDGES / 2;
const ACTIVE_SLOT: usize = EDGE_SLOTS;
const NO_SLOT: usize = EDGE_SLOTS + 1;
/// Per-view terrain copies for actor physics. Decoding 128 edges of a
/// non-active view per actor per tick was the largest enemy cost.
#[cfg(not(test))]
struct ActorEdges {
    active_key: (usize, usize, u32),
    active_columns: hk_sim::runner_senses::EdgeColumns,
    edges: [[[i32; 4]; SLOT_EDGES]; EDGE_SLOTS],
    /// Each copy's column index (`EdgeColumns`), built on its first query
    /// after a fill, so copies no walker or Climber scans never pay for one.
    columns: [hk_sim::runner_senses::EdgeColumns; EDGE_SLOTS],
    indexed: [bool; EDGE_SLOTS],
    counts: [usize; EDGE_SLOTS],
    keys: [(usize, usize, u32); EDGE_SLOTS],
    /// The pass (`FAR_TICK`, low byte) each slot was last asked for in, and the slot asked for last.
    used: [u8; EDGE_SLOTS],
    last: u8,
}
#[cfg(not(test))]
#[cfg(target_arch = "mips")]
const _: () = assert!(core::mem::size_of::<ActorEdges>() == 6016);
#[cfg(not(test))]
const NO_VIEW: (usize, usize, u32) = (usize::MAX, 0, 0);
#[cfg(not(test))]
static mut ACTOR_EDGES: ActorEdges = ActorEdges {
    active_key: (usize::MAX, 0, 0),
    active_columns: hk_sim::runner_senses::EdgeColumns::ALL,
    edges: [[[0; 4]; SLOT_EDGES]; EDGE_SLOTS],
    columns: [hk_sim::runner_senses::EdgeColumns::ALL; EDGE_SLOTS],
    indexed: [false; EDGE_SLOTS],
    counts: [0; EDGE_SLOTS],
    keys: [NO_VIEW; EDGE_SLOTS],
    used: [0; EDGE_SLOTS],
    last: 0,
};
/// The copy the actor being advanced reads its edges from, for the walker,
/// sight and Climber ray scans (`edges_near`). advance_in_view sets it for one
/// advance_body and resets it to `NO_SLOT`, which selects every edge, so
/// any other edge source scans as before.
static mut ACTOR_SLOT: usize = NO_SLOT;
#[inline(never)]
fn edges_near(bounds: [i32; 4]) -> hk_sim::runner_senses::EdgeMask {
    edge_columns().map_or(hk_sim::runner_senses::ALL_EDGES, |columns| columns.near(bounds))
}
/// The column index of the edges the actor being advanced reads, or None when it reads others. It holds until the
/// next `actor_edges`, so it is taken for one query.
#[inline(never)]
fn edge_columns<'a>() -> Option<&'a hk_sim::runner_senses::EdgeColumns> {
    #[cfg(not(test))]
    unsafe {
        let slot = ACTOR_SLOT;
        if slot == ACTIVE_SLOT {
            return Some(&*core::ptr::addr_of!(ACTOR_EDGES.active_columns));
        }
        if slot < EDGE_SLOTS {
            // Field places only: advance_body holds a shared borrow of this
            // slot's edges, so no reference to the whole cache is made here.
            let cache = core::ptr::addr_of_mut!(ACTOR_EDGES);
            if !(*cache).indexed[slot] {
                let count = (*cache).counts[slot];
                let row = &(&*(&raw const (*cache).edges)).as_flattened()[slot * SLOT_EDGES..][..count];
                (*cache).columns[slot] = hk_sim::runner_senses::EdgeColumns::build(row);
                (*cache).indexed[slot] = true;
            }
            return Some(&*(&raw const (*cache).columns[slot]));
        }
    }
    None
}
/// The unit tests have no resident cache to share (they run in parallel and
/// swap rooms behind one region): each lookup fills a copy that lives for the
/// test.
#[cfg(test)]
fn actor_edges<'a>(
    state: &State,
    active: &Region,
    active_room: &Room,
    target: &Region,
    target_room: &Room,
) -> (&'a [[i32; 4]], usize) {
    let mut edges = std::vec![[0; 4]; target_room.counts[5]];
    state.fill_edges_in_view(active, active_room, target, target_room, &mut edges);
    (std::boxed::Box::leak(edges.into_boxed_slice()), NO_SLOT)
}
#[cfg(not(test))]
#[cfg_attr(target_arch = "mips", optimize(size))]
fn actor_edges<'a>(
    state: &'a State,
    active: &Region,
    active_room: &Room,
    target: &Region,
    target_room: &Room,
) -> (&'a [[i32; 4]], usize) {
    let count = target_room.counts[5];
    assert!(count <= EDGES, "room terrain past the edge table");
    // The scene payload behind a global id is immutable within an edge epoch
    // (world re-admission bumps it), so the copy is keyed by ids, not by the
    // transient Room view address. Geo/Lifeblood exclusions are indices into
    // the active room, so the active view is part of the key.
    let key = (target.global_id, active.global_id, state.edge_epoch);
    // Single-threaded main loop; the returned slice is read before the next fill.
    let cache = unsafe { &mut *core::ptr::addr_of_mut!(ACTOR_EDGES) };
    if target.global_id == active.global_id {
        if let Some(edges) = state.cached_actor_edges(active, active_room).filter(|e| e.len() == count) {
            let identity = (active.global_id, active_room as *const Room as usize, state.edge_epoch);
            if cache.active_key != identity {
                cache.active_columns = hk_sim::runner_senses::EdgeColumns::build(edges);
                cache.active_key = identity;
            }
            return (edges, ACTIVE_SLOT);
        }
    }
    // SAFETY: single-threaded; EnemyWorld::tick bumps it once a pass.
    let now = unsafe { FAR_TICK } as u8;
    let wide = count > SLOT_EDGES;
    let (slot, hit) =
        hk_sim::runner_senses::edge_block(&mut cache.keys, &mut cache.used, &mut cache.last, key, NO_VIEW, now, wide);
    let edges = &mut cache.edges.as_flattened_mut()[slot * SLOT_EDGES..][..count];
    if !hit {
        state.fill_edges_in_view(active, active_room, target, target_room, edges);
        cache.indexed[slot] = false;
        cache.counts[slot] = count;
    }
    (edges, slot)
}
/// The materialized terrain of `target` as an actor in it collides with it (`actor_edges`), for a body that
/// is not in the actor table: the Elder Baldur's spat Roller.
pub fn view_edges<'a>(
    state: &'a State,
    active: &Region,
    active_room: &Room,
    target: &Region,
    target_room: &Room,
) -> &'a [[i32; 4]] {
    actor_edges(state, active, active_room, target, target_room).0
}
#[derive(Clone, Copy)]
struct Actor {
    scene: usize,
    source_id: u32,
    x: i32,
    y: i32,
    vy: i32,
    grounded: bool,
    /// The placement's authored facing, which never changes: `local_bounds`
    /// mirrors the cooked box against it and the Blocker's sprite reads it.
    /// It is held here rather than looked up again because the placement lives
    /// in the scene bank while `ActorSpec` is the shared type.
    initial_direction: i8,
    /// A Climber placement's authored rotation in quarter turns, which the
    /// same box rotation is measured from.
    spawn_quarter: i8,
    spawn_state: SpawnState,
    health: ActorHealth,
    walk: WalkState,
    /// `Recoil`'s displacement after a nail hit (swept by `recoil_step!`). The hit flash
    /// (`SpriteFlash.flashInfected`, see `FLASH_TICKS`) rides in `health`.
    recoil_left: u16,
    /// The Crawler's 50 Hz fixed step, accumulated against the 60 Hz tick.
    recoil_fixed_accumulator: u8,
    recoil: [i32; 2],
    corpse: Option<hk_sim::Corpse>,
    geo_paid: bool,
    /// The Hunter's Journal name its death records (`ActorPlacement::journal`), `NO_JOURNAL` once recorded:
    /// `EnemyDeathEffects.RecieveDeathEvent` records once per object (`didFire`; no first-part enemy's corpse is
    /// recyclable), so a recycled Hatcher baby stays recorded, as it stays `geo_paid`. One byte: a second one costs
    /// every slot four (tests/enemy_runtime.rs holds EnemyWorld's size).
    journal: u8,
    /// A Dream Nail slash pays SOUL once per actor, as the source's
    /// `EnemyDreamnailReaction` clears its state after the first impact.
    dream_taken: bool,
    /// Where the off-view resolver last found this actor's view, and the box
    /// it holds for, so a lookup scans the bank only on leaving that box.
    located: crate::disc::Located,
    runtime: Runtime,
}
/// The module of an FSM-driven family is resident together with the shared action code its graph runs
/// (`tree`: the family modules of that bank, data/modules.rs).
fn fsm3_ready(family: usize, tree: psx_math::Mask64) -> bool {
    crate::modules::require(family) && crate::modules::require_all(tree)
}
/// Ticks a Walker family's tree has driven an actor (dev builds): the walks that prove a family on the interpreter
/// (tools/walks/walk-zombie-swipe-tree.walk) read it to know the tree, not the controller, was in charge.
#[cfg(feature = "dev-ram-8m")]
#[no_mangle]
pub static mut HK_WALKER_TREE_TICKS: u32 = 0;
/// Rolls a Baldur's tree started (dev builds; tools/walks/walk-roller-tree.walk).
#[cfg(feature = "dev-ram-8m")]
#[no_mangle]
pub static mut HK_ROLLER_TREE_ROLLS: u32 = 0;
/// Times a Moss Charger's tree came up out of its tuft (dev builds; tools/walks/walk-moss-charger-tree.walk).
#[cfg(feature = "dev-ram-8m")]
#[no_mangle]
pub static mut HK_MC_TREE_EMERGES: u32 = 0;
/// Birds a critter family's tree sent flying (dev builds; tools/walks/walk-pigeon-tree.walk).
#[cfg(feature = "dev-ram-8m")]
#[no_mangle]
pub static mut HK_CRITTER_TREE_FLIGHTS: u32 = 0;
/// A Walker family placement's original tree with the shared Walker, when host/walker_families.json switches its family on
/// (dev builds); None leaves the controller in charge. The room carries the tree's action modules whenever the switch is on
/// (host/code_modules.py WALKER_TREE), so a missing one is counted (HK_MODULE_MISSING) and the controller is left in charge.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)] // keeps the approved guarded module call in this caller (host/module_edges.json)
fn walker_tree(
    scene: usize,
    source: u32,
    params: hk_sim::runner::Params,
    facing: i8,
    start_inactive: bool,
    seed: u32,
) -> Option<walker_trees::Handle> {
    if !matches!(hk_sim::walker_fsm::family_of(scene, source), Some((_, true)))
        || !crate::modules::require_all(crate::modules::FSM3_WALKERS)
    {
        return None;
    }
    let walker = hk_sim::walker_fsm::runner_walker(&params, start_inactive);
    let trigger = hk_sim::walker_fsm::trigger_ticks(&params);
    hk_sim::walker_fsm::WalkerFsm::new(scene, source, walker, facing, trigger, seed).map(walker_trees::put)
}
/// A Pigeon placement's original trees, when host/critter_families.json switches its family on (dev builds); None leaves the
/// controller in charge. The room carries the trees' action modules whenever the switch is on (host/code_modules.py
/// CRITTER_TREE), so a missing one is counted (HK_MODULE_MISSING) and the controller is left in charge.
#[cfg(feature = "dev-ram-8m")]
fn pigeon_tree(scene: usize, source: u32, facing: i8, seed: u32) -> Option<walker_trees::Handle> {
    if !crate::modules::require(crate::modules::PIGEON)
        || !matches!(hk_sim::pigeon_fsm::family_of(scene, source), Some((_, true)))
        || !crate::modules::require_all(crate::modules::FSM3_CRITTERS)
    {
        return None;
    }
    hk_sim::pigeon_fsm::PigeonFsm::new(scene, source, facing, seed).map(walker_trees::put_pigeon)
}
/// A Hatcher's or a Hatcher Baby's original trees, when host/critter_families.json switches its row on (dev builds); None
/// leaves the controller in charge. The room carries the trees' action modules whenever the switch is on (host/code_modules.py
/// CRITTER_TREE), so a missing one leaves the controller in charge.
#[cfg(feature = "dev-ram-8m")]
fn hatcher_tree(scene: usize, source: u32, seed: u32, baby: bool) -> Option<walker_trees::Handle> {
    let family = u8::from(baby);
    if !crate::modules::require(crate::modules::HATCHER)
        || hk_sim::hatcher_fsm::family_of(scene, source) != Some((family, true))
        || !crate::modules::require_all(crate::modules::FSM3_HATCHERS)
    {
        return None;
    }
    if baby {
        hk_sim::hatcher_fsm::BabyFsm::new(scene, source, seed).map(walker_trees::put_baby)
    } else {
        hk_sim::hatcher_fsm::HatcherFsm::new(scene, source, seed).map(walker_trees::put_hatcher)
    }
}
/// One tick of a Hatcher's original trees in place of its controller (dev builds, host/critter_families.json), or None when the
/// controller drives it: the hero's body in the `Alert Range New` circle (the child's raycast is the tree's own, against the
/// room's edges), the cage's count as the controller reads it. Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn hatcher_tree_tick(
    hatcher: &mut HatcherRuntime,
    pos: [i32; 2],
    context: RunnerContext,
    in_circle: bool,
) -> Option<hk_sim::hatcher::Actions> {
    let t = hatcher.tree.and_then(walker_trees::get_hatcher)?;
    if !crate::modules::require_all(crate::modules::FSM3_HATCHERS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(hk_sim::hatcher_fsm::Senses {
        position: pos,
        hero: context.hero,
        hero_in_range: in_circle,
        cage_children: context.cage_children,
        terrain: walker_trees::terrain(),
    }))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn hatcher_tree_tick(_: &mut HatcherRuntime, _: [i32; 2], _: RunnerContext, _: bool) -> Option<hk_sim::hatcher::Actions> {
    None
}
/// The same for a released Hatcher Baby's tree.
#[cfg(feature = "dev-ram-8m")]
fn baby_tree_tick(baby: &mut BabyRuntime, pos: [i32; 2], context: RunnerContext) -> Option<hk_sim::hatcher::BabyActions> {
    let t = baby.tree.and_then(walker_trees::get_baby)?;
    if !crate::modules::require_all(crate::modules::FSM3_HATCHERS) {
        return None;
    }
    // SAFETY: as above.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(pos, context.hero))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn baby_tree_tick(_: &mut BabyRuntime, _: [i32; 2], _: RunnerContext) -> Option<hk_sim::hatcher::BabyActions> {
    None
}
/// A Spitter's original trees, when host/critter_families.json switches the `aspid` row on (dev builds); None leaves the
/// controller in charge, as does a room without the trees' action modules.
#[cfg(feature = "dev-ram-8m")]
fn aspid_tree(scene: usize, source: u32, seed: u32) -> Option<walker_trees::Handle> {
    if !crate::modules::require(crate::modules::ASPID)
        || hk_sim::aspid_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_ASPIDS)
    {
        return None;
    }
    hk_sim::aspid_fsm::AspidFsm::new(scene, source, seed).map(walker_trees::put_aspid)
}
/// One tick of a Spitter's original trees in place of its controller (dev builds), or None when the controller drives it: its
/// LineOfSightDetector, the hero's body in the `Alert Range New` and `Unalert Range` circles (the child's raycast is the tree's
/// own, against the room's edges). Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn aspid_tree_tick(
    aspid: &mut AspidRuntime,
    pos: [i32; 2],
    context: RunnerContext,
    can_see_hero: bool,
    in_alert_range: bool,
    in_unalert_range: bool,
) -> Option<hk_sim::aspid::Actions> {
    let t = aspid.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_ASPIDS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(hk_sim::aspid_fsm::Senses {
        position: pos,
        hero: context.hero,
        can_see_hero,
        in_alert_range,
        in_unalert_range,
        terrain: walker_trees::terrain(),
    }))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn aspid_tree_tick(_: &mut AspidRuntime, _: [i32; 2], _: RunnerContext, _: bool, _: bool, _: bool) -> Option<hk_sim::aspid::Actions> {
    None
}
/// A Fat Fly's original trees, when host/critter_families.json switches the `fat_fly` row on (dev builds); None leaves the
/// controller in charge, as does a room without the trees' action modules.
#[cfg(feature = "dev-ram-8m")]
fn fat_fly_tree(scene: usize, source: u32, facing_right: bool, seed: u32) -> Option<walker_trees::Handle> {
    if !crate::modules::require(crate::modules::FAT_FLY)
        || hk_sim::fat_fly_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_FAT_FLYS)
    {
        return None;
    }
    hk_sim::fat_fly_fsm::FatFlyFsm::new(scene, source, facing_right, seed).map(walker_trees::put_fat_fly)
}
/// One tick of a Fat Fly's original trees in place of its controller (dev builds), or None when the controller drives it.
/// Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn fat_fly_tree_tick(f: &FatFlyRuntime, pos: [i32; 2], context: RunnerContext) -> Option<hk_sim::fat_fly::Step> {
    let t = f.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_FAT_FLYS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(pos, context.hero))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn fat_fly_tree_tick(_: &FatFlyRuntime, _: [i32; 2], _: RunnerContext) -> Option<hk_sim::fat_fly::Step> {
    None
}
/// An Acid Flyer's original trees, when host/critter_families.json switches the `acid_flyer` row on (dev builds); None
/// leaves the controller in charge, as does a room without the trees' action modules.
#[cfg(feature = "dev-ram-8m")]
fn acid_flyer_tree(scene: usize, source: u32, seed: u32) -> Option<walker_trees::Handle> {
    if !hk_sim::acid_flyer_fsm::switched_on() || !crate::modules::require(crate::modules::MOSQUITO) {
        return None;
    }
    acid_flyer_tree_new(scene, source, seed)
}
/// The rest of `acid_flyer_tree`, in the `mosquito` module (host/code_modules.py) so the tree's copy stays out of the
/// resident image: its caller has checked that the module is in.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn acid_flyer_tree_new(scene: usize, source: u32, seed: u32) -> Option<walker_trees::Handle> {
    if hk_sim::acid_flyer_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_ACID_FLYERS)
    {
        return None;
    }
    hk_sim::acid_flyer_fsm::AcidFlyerFsm::new(scene, source, seed).map(walker_trees::put_acid_flyer)
}
/// A Mosquito's original tree, when host/critter_families.json switches the `mosquito` row on (dev builds); None leaves the
/// controller in charge, as does a room without the tree's action modules.
#[cfg(feature = "dev-ram-8m")]
fn mosquito_tree(scene: usize, source: u32, seed: u32) -> Option<walker_trees::Handle> {
    if !hk_sim::mosquito_fsm::switched_on() || !crate::modules::require(crate::modules::MOSQUITO) {
        return None;
    }
    mosquito_tree_new(scene, source, seed)
}
/// The rest of `mosquito_tree`, in the `mosquito` module as `acid_flyer_tree_new` is.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn mosquito_tree_new(scene: usize, source: u32, seed: u32) -> Option<walker_trees::Handle> {
    if hk_sim::mosquito_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_MOSQUITOS)
    {
        return None;
    }
    hk_sim::mosquito_fsm::MosquitoFsm::new(scene, source, seed).map(walker_trees::put_mosquito)
}
/// One tick of an Acid Flyer's original trees in place of its controller (dev builds): where they leave the body and the
/// clip that starts, or None when the controller drives it. Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn acid_flyer_tree_tick(
    f: &AcidFlyerRuntime,
    pos: [i32; 2],
    context: RunnerContext,
) -> Option<([i32; 2], Option<hk_sim::acid_flyer::Clip>)> {
    let t = f.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_ACID_FLYERS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(pos, context.hero))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn acid_flyer_tree_tick(
    _: &AcidFlyerRuntime,
    _: [i32; 2],
    _: RunnerContext,
) -> Option<([i32; 2], Option<hk_sim::acid_flyer::Clip>)> {
    None
}
/// One tick of a Mosquito's original tree in place of its controller (dev builds), or None when the controller drives it.
/// Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn mosquito_tree_tick(m: &MosquitoRuntime, senses: hk_sim::mosquito::Senses, in_range: bool) -> Option<hk_sim::mosquito::Step> {
    let t = m.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_MOSQUITOS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(senses, in_range))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn mosquito_tree_tick(_: &MosquitoRuntime, _: hk_sim::mosquito::Senses, _: bool) -> Option<hk_sim::mosquito::Step> {
    None
}
/// A Moss Walker's original trees, when host/critter_families.json switches the `moss_walker` row on (dev builds); None
/// leaves the controller in charge, as does a room without the trees' action modules.
#[cfg(feature = "dev-ram-8m")]
fn moss_walker_tree(scene: usize, source: u32, facing: i8, rotation: i32, flip_y: bool, seed: u32) -> Option<walker_trees::Handle> {
    if !hk_sim::moss_walker_fsm::switched_on() || !crate::modules::require(crate::modules::MOSS_WALKER) {
        return None;
    }
    moss_walker_tree_new(scene, source, facing, rotation, flip_y, seed)
}
/// The rest of `moss_walker_tree`, in the `moss_walker` module as `mosquito_tree_new` is in its own.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn moss_walker_tree_new(scene: usize, source: u32, facing: i8, rotation: i32, flip_y: bool, seed: u32) -> Option<walker_trees::Handle> {
    if hk_sim::moss_walker_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_MOSS_WALKERS)
    {
        return None;
    }
    hk_sim::moss_walker_fsm::MossWalkerFsm::new(scene, source, facing, rotation, flip_y, seed).map(walker_trees::put_moss_walker)
}
/// One tick of a Moss Walker's original trees in place of its controller (dev builds): the step and where ConstrainMovement
/// left it, or None when the controller drives it. Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
fn moss_walker_tree_tick(
    m: &MossWalkerRuntime,
    pos: [i32; 2],
    hero: [i32; 2],
    hero_in_range: bool,
) -> Option<(hk_sim::moss_walker::Step, Option<[i32; 2]>)> {
    let t = m.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_MOSS_WALKERS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    Some(t.tick(hk_sim::moss_walker_fsm::Senses { position: pos, hero, hero_in_range, terrain: walker_trees::terrain() }))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn moss_walker_tree_tick(
    _: &MossWalkerRuntime,
    _: [i32; 2],
    _: [i32; 2],
    _: bool,
) -> Option<(hk_sim::moss_walker::Step, Option<[i32; 2]>)> {
    None
}
/// A Moss Charger's original `Mossy Control` tree, when host/critter_families.json switches the `moss_charger` row on (dev
/// builds); None leaves the controller in charge, as does a room without the tree's action modules.
#[cfg(feature = "dev-ram-8m")]
fn moss_charger_tree(scene: usize, source: u32, range: [i32; 2], scale_y: i32, seed: u32) -> Option<walker_trees::Handle> {
    if !hk_sim::moss_charger_fsm::switched_on() || !crate::modules::require(crate::modules::MOSS_CHARGER) {
        return None;
    }
    moss_charger_tree_new(scene, source, range, scale_y, seed)
}
/// The rest of `moss_charger_tree`, in the `moss_charger` module.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn moss_charger_tree_new(scene: usize, source: u32, range: [i32; 2], scale_y: i32, seed: u32) -> Option<walker_trees::Handle> {
    if hk_sim::moss_charger_fsm::family_of(scene, source) != Some(true)
        || !crate::modules::require_all(crate::modules::FSM3_MOSS_CHARGERS)
    {
        return None;
    }
    hk_sim::moss_charger_fsm::MossChargerFsm::new(scene, source, range, scale_y, seed).map(walker_trees::put_moss_charger)
}
/// One tick of a Moss Charger's tree in place of its controller (dev builds), or None when the controller drives it. The
/// hero against `Attack Range`, which stays at the tuft (`Init` unparents it). Counted in HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn moss_charger_tree_tick(
    m: &MossChargerRuntime,
    pos: [i32; 2],
    range: [i32; 4],
    hero: [i32; 2],
    hero_body: [i32; 4],
    floor: bool,
) -> Option<hk_sim::moss_charger::Step> {
    let t = m.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_MOSS_CHARGERS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    let s = m.controller.start();
    let in_range = overlap(hero_body, [s[0] + range[0], s[1] + range[1], s[0] + range[2], s[1] + range[3]]);
    let step = t.tick(hk_sim::moss_charger_fsm::Senses { position: pos, hero, in_range, floor, terrain: walker_trees::terrain() });
    if step.play == Some(hk_sim::moss_charger::Clip::Appear) {
        // SAFETY: as above.
        unsafe {
            HK_MC_TREE_EMERGES = HK_MC_TREE_EMERGES.wrapping_add(1);
        }
    }
    Some(step)
}
/// `BLOCKED HIT` into a Moss Charger's tree (dev builds), or None when the controller drives it.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn moss_charger_tree_blocked(m: &MossChargerRuntime, cardinal: u8, pos: [i32; 2]) -> Option<hk_sim::moss_charger::Step> {
    let t = m.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_MOSS_CHARGERS) {
        return None;
    }
    // `Line Loop` and `Burst` read nothing of the hero, the range or the terrain.
    Some(t.blocked_hit(
        cardinal,
        hk_sim::moss_charger_fsm::Senses { position: pos, hero: pos, in_range: false, floor: false, terrain: &[] },
    ))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn moss_charger_tree_tick(_: &MossChargerRuntime, _: [i32; 2], _: [i32; 4], _: [i32; 2], _: [i32; 4], _: bool) -> Option<hk_sim::moss_charger::Step> {
    None
}
#[cfg(not(feature = "dev-ram-8m"))]
fn moss_charger_tree_blocked(_: &MossChargerRuntime, _: u8, _: [i32; 2]) -> Option<hk_sim::moss_charger::Step> {
    None
}
/// A Baldur's original `Roller` tree, when host/critter_families.json switches the `baldur` row on (dev builds); None leaves
/// the controller in charge, as does a room without the tree's action modules.
#[cfg(feature = "dev-ram-8m")]
fn baldur_tree(scene: usize, source: u32, facing: i8, seed: u32) -> Option<walker_trees::Handle> {
    if !hk_sim::baldur_fsm::switched_on() || !crate::modules::require(crate::modules::BALDUR) {
        return None;
    }
    baldur_tree_new(scene, source, facing, seed)
}
/// The rest of `baldur_tree`, in the `baldur` module.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn baldur_tree_new(scene: usize, source: u32, facing: i8, seed: u32) -> Option<walker_trees::Handle> {
    if hk_sim::baldur_fsm::family_of(scene, source) != Some(true) || !crate::modules::require_all(crate::modules::FSM3_BALDURS) {
        return None;
    }
    hk_sim::baldur_fsm::BaldurFsm::new(scene, source, facing, seed).map(walker_trees::put_baldur)
}
/// The senses of a Baldur's tree: the body's velocity (zero along a blocked axis) and last move's contacts.
#[cfg(feature = "dev-ram-8m")]
fn baldur_tree_senses(roller: &BaldurRuntime, pos: [i32; 2], hero: [i32; 2], vy: i32, grounded: bool) -> hk_sim::baldur_fsm::Senses {
    use hk_sim::baldur_fsm::{CONTACT_DOWN, CONTACT_LEFT, CONTACT_RIGHT};
    let side = if roller.vx > 0 { CONTACT_RIGHT } else { CONTACT_LEFT };
    hk_sim::baldur_fsm::Senses {
        position: pos,
        hero,
        in_alert_range: false,
        can_see_hero: false,
        velocity: [if roller.wall { 0 } else { roller.vx }, vy],
        contacts: if roller.wall { side } else { 0 } | if grounded { CONTACT_DOWN } else { 0 },
    }
}
/// One tick of a Baldur's tree in place of its controller (dev builds), or None when the controller drives it. Counted in
/// HK_WALKER_TREE_TICKS.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn baldur_tree_tick(
    roller: &BaldurRuntime,
    pos: [i32; 2],
    hero: [i32; 2],
    in_alert_range: bool,
    can_see_hero: bool,
    vy: i32,
    grounded: bool,
) -> Option<hk_sim::baldur::Actions> {
    let t = roller.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_BALDURS) {
        return None;
    }
    // SAFETY: the simulation is single-threaded; nothing else writes the counter.
    unsafe {
        HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
    }
    let mut senses = baldur_tree_senses(roller, pos, hero, vy, grounded);
    senses.in_alert_range = in_alert_range;
    senses.can_see_hero = can_see_hero;
    let was = t.rolling();
    let actions = t.tick(senses);
    if t.rolling() && !was {
        // SAFETY: as above.
        unsafe {
            HK_ROLLER_TREE_ROLLS = HK_ROLLER_TREE_ROLLS.wrapping_add(1);
        }
    }
    Some(actions)
}
/// The Recoil component's RECOIL HORIZONTAL into a Baldur's tree (dev builds), or None when the controller drives it.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
fn baldur_tree_recoil(roller: &BaldurRuntime, pos: [i32; 2], vy: i32) -> Option<hk_sim::baldur::Actions> {
    let t = roller.tree()?;
    if !crate::modules::require_all(crate::modules::FSM3_BALDURS) {
        return None;
    }
    // `Recoil Decel R`/`L` read nothing of the hero.
    Some(t.horizontal_recoil(baldur_tree_senses(roller, pos, pos, vy, false)))
}
#[cfg(not(feature = "dev-ram-8m"))]
fn baldur_tree_tick(_: &BaldurRuntime, _: [i32; 2], _: [i32; 2], _: bool, _: bool, _: i32, _: bool) -> Option<hk_sim::baldur::Actions> {
    None
}
#[cfg(not(feature = "dev-ram-8m"))]
fn baldur_tree_recoil(_: &BaldurRuntime, _: [i32; 2], _: i32) -> Option<hk_sim::baldur::Actions> {
    None
}
/// The dev build's Walker and critter family trees (hk_sim::walker_fsm::WalkerFsm, about 150 bytes each; hk_sim::pigeon_fsm::
/// PigeonFsm, about 280), outside the actors: a runtime slot is held to the widest controller's size (the assertion on
/// `Runtime`), so a Runner or a Pigeon keeps a handle. One entry per live tree;
/// a new tree takes a free entry or the one stepped longest ago, and bumps its generation, so an actor whose entry was taken
/// finds nothing (and its Runner stands still) rather than another actor's tree. The table has room for every actor slot
/// and half as many again, so a scene's Runners never compete with each other. Dev builds only: retail Runners run their
/// controller, and a family switched over for good moves its trees to the room's state block like the compact families'.
/// Every dev tree table free (main, once at boot, dev builds): see `walker_trees::clear`.
#[cfg(feature = "dev-ram-8m")]
#[inline(never)]
pub fn clear_dev_trees() {
    walker_trees::clear();
}
#[cfg(feature = "dev-ram-8m")]
mod walker_trees {
    use hk_sim::acid_flyer_fsm::AcidFlyerFsm;
    use hk_sim::aspid_fsm::AspidFsm;
    use hk_sim::fat_fly_fsm::FatFlyFsm;
    use hk_sim::hatcher_fsm::{BabyFsm, HatcherFsm};
    use hk_sim::mosquito_fsm::MosquitoFsm;
    use hk_sim::moss_walker_fsm::MossWalkerFsm;
    use hk_sim::baldur_fsm::BaldurFsm;
    use hk_sim::moss_charger_fsm::MossChargerFsm;
    use hk_sim::pigeon_fsm::PigeonFsm;
    use hk_sim::walker_fsm::WalkerFsm;
    /// An entry and the generation it had when the tree was put there.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Handle {
        entry: u8,
        generation: u16,
    }
    /// An entry of a table. Every field is valid as zeros (a free entry), so the tables may sit in RAM nothing clears:
    /// `stamp` 0 marks the entry free and `tree` is written before an entry is first handed out.
    struct Entry<T> {
        generation: u16,
        /// The step clock when the tree was last reached (0: free; `tick` never returns 0).
        stamp: u32,
        tree: core::mem::MaybeUninit<T>,
    }
    /// One table of trees of one kind.
    struct Table<T, const N: usize>([Entry<T>; N]);
    impl<T, const N: usize> Table<T, N> {
        fn put(&mut self, tree: T) -> Handle {
            let now = tick();
            let entry = (0..N).min_by_key(|&i| self.0[i].stamp).unwrap_or(0);
            let e = &mut self.0[entry];
            e.generation = e.generation.wrapping_add(1);
            e.stamp = now;
            e.tree = core::mem::MaybeUninit::new(tree);
            Handle { entry: entry as u8, generation: e.generation }
        }
        fn get(&mut self, h: Handle) -> Option<&mut T> {
            let now = tick();
            let e = &mut self.0[h.entry as usize];
            if e.generation != h.generation || e.stamp == 0 {
                return None;
            }
            e.stamp = now;
            // SAFETY: a stamped entry had its tree written by `put`; the trees are plain data (no drop).
            Some(unsafe { e.tree.assume_init_mut() })
        }
    }
    /// The light critter families' trees share one table: a scene holds at most five Spitters, four Fat Flies, five
    /// Mosquitoes, four Moss Walkers, and eighteen Acid Flyers (Fungus1_09, data/acid_flyer_fsm3.rs, with no other of
    /// these). An actor whose entry is taken goes back to its controller.
    enum Critter {
        Aspid(AspidFsm),
        FatFly(FatFlyFsm),
        AcidFlyer(AcidFlyerFsm),
        Mosquito(MosquitoFsm),
        MossWalker(MossWalkerFsm),
        Baldur(BaldurFsm),
        MossCharger(MossChargerFsm),
    }
    /// Every tree table. It is linked above the retail 2 MiB (host/dev_ram.py `HK_DEV_TREES`, at most `TREES_BYTES`), out
    /// of the resident image, and cleared once at boot (`clear`), since nothing else clears that RAM.
    struct Tables {
        walkers: Table<WalkerFsm, { hk_sim::MAX_ACTORS + hk_sim::MAX_ACTORS / 2 }>,
        pigeons: Table<PigeonFsm, { hk_sim::MAX_ACTORS }>,
        // A scene holds at most four Hatchers (host/hatcher.py MAX_HATCHERS_PER_SCENE) and its cage fits the actor pool.
        hatchers: Table<HatcherFsm, 8>,
        babies: Table<BabyFsm, { hk_sim::MAX_ACTORS }>,
        critters: Table<Critter, 20>,
    }
    /// The bytes host/dev_ram.py reserves for `HK_DEV_TREES`.
    const TREES_BYTES: usize = 32_768;
    const _: () = assert!(core::mem::size_of::<Tables>() <= TREES_BYTES, "host/dev_ram.py reserves TREES_BYTES for the tree tables");
    unsafe extern "C" {
        #[link_name = "HK_DEV_TREES"]
        static mut TREES: Tables;
    }
    /// Where `TREES` is, kept in a resident static: module code may not name an address above 2 MiB (the shared publisher
    /// bounds every module relocation by a section), and the tree calls are inlined into the family modules, so they read
    /// the pointer instead of the symbol. `clear` sets it at boot.
    static mut TREES_AT: *mut Tables = core::ptr::null_mut();
    fn tables() -> &'static mut Tables {
        // SAFETY: single-threaded guest; `clear` pointed TREES_AT at HK_DEV_TREES (host/dev_ram.py) before any actor was
        // placed, and no reference into it outlives the call that took it.
        unsafe { &mut *TREES_AT }
    }
    /// Every entry free, and `TREES_AT` set: once at boot (main), before any actor is placed. The RAM above 2 MiB is not
    /// cleared by `_start`, and a reset keeps what was there. Resident (main's own code), the one place that names
    /// HK_DEV_TREES.
    #[inline(never)]
    pub fn clear() {
        // SAFETY: single-threaded; `Tables` is valid as zeros (`Entry`).
        unsafe {
            TREES_AT = &raw mut TREES;
            core::ptr::write_bytes(TREES_AT, 0, 1);
        }
    }
    #[cfg_attr(not(test), optimize(size))]
    fn put_critter(tree: Critter) -> Handle {
        tables().critters.put(tree)
    }
    fn get_critter(h: Handle) -> Option<&'static mut Critter> {
        tables().critters.get(h)
    }
    static mut CLOCK: u32 = 0;
    /// The edges of the room the actor being advanced is in (`advance_in_view` sets them before each actor).
    static mut TERRAIN: (*const [i32; 4], usize) = (core::ptr::null(), 0);
    pub fn set_terrain(edges: &'static [[i32; 4]]) {
        // SAFETY: single-threaded.
        unsafe { TERRAIN = (edges.as_ptr(), edges.len()) }
    }
    pub fn terrain() -> &'static [[i32; 4]] {
        // SAFETY: the pointer came from a 'static slice in `set_terrain` (the actor edge cache, read before its next fill).
        unsafe {
            if TERRAIN.0.is_null() {
                &[]
            } else {
                core::slice::from_raw_parts(TERRAIN.0, TERRAIN.1)
            }
        }
    }
    fn tick() -> u32 {
        // SAFETY: the simulation is single-threaded.
        unsafe {
            CLOCK = CLOCK.wrapping_add(1).max(1);
            CLOCK
        }
    }
    /// Keep a Walker family tree and hand back its handle.
    pub fn put(tree: WalkerFsm) -> Handle {
        // SAFETY: single-threaded, and no reference into the table outlives the call that took it.
        tables().walkers.put(tree)
    }
    /// The Walker family tree behind `h`, if no newer tree has taken its entry.
    pub fn get(h: Handle) -> Option<&'static mut WalkerFsm> {
        // SAFETY: as above.
        tables().walkers.get(h)
    }
    /// The same for the critter families' trees (hk_sim::pigeon_fsm).
    pub fn put_pigeon(tree: PigeonFsm) -> Handle {
        // SAFETY: as above.
        tables().pigeons.put(tree)
    }
    pub fn get_pigeon(h: Handle) -> Option<&'static mut PigeonFsm> {
        // SAFETY: as above.
        tables().pigeons.get(h)
    }
    /// The same for the Hatchers' and their babies' trees (hk_sim::hatcher_fsm).
    pub fn put_hatcher(tree: HatcherFsm) -> Handle {
        // SAFETY: as above.
        tables().hatchers.put(tree)
    }
    pub fn get_hatcher(h: Handle) -> Option<&'static mut HatcherFsm> {
        // SAFETY: as above.
        tables().hatchers.get(h)
    }
    #[cfg_attr(not(test), optimize(size))]
    pub fn put_baby(tree: BabyFsm) -> Handle {
        // SAFETY: as above.
        tables().babies.put(tree)
    }
    pub fn get_baby(h: Handle) -> Option<&'static mut BabyFsm> {
        // SAFETY: as above.
        tables().babies.get(h)
    }
    /// The same for the Spitters' trees (hk_sim::aspid_fsm), the Fat Flies' (hk_sim::fat_fly_fsm), the Acid Flyers'
    /// (hk_sim::acid_flyer_fsm) and the Mosquitoes' (hk_sim::mosquito_fsm), in `CRITTERS`.
    pub fn put_aspid(tree: AspidFsm) -> Handle {
        put_critter(Critter::Aspid(tree))
    }
    pub fn get_aspid(h: Handle) -> Option<&'static mut AspidFsm> {
        match get_critter(h) {
            Some(Critter::Aspid(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_fat_fly(tree: FatFlyFsm) -> Handle {
        put_critter(Critter::FatFly(tree))
    }
    pub fn get_fat_fly(h: Handle) -> Option<&'static mut FatFlyFsm> {
        match get_critter(h) {
            Some(Critter::FatFly(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_acid_flyer(tree: AcidFlyerFsm) -> Handle {
        put_critter(Critter::AcidFlyer(tree))
    }
    pub fn get_acid_flyer(h: Handle) -> Option<&'static mut AcidFlyerFsm> {
        match get_critter(h) {
            Some(Critter::AcidFlyer(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_mosquito(tree: MosquitoFsm) -> Handle {
        put_critter(Critter::Mosquito(tree))
    }
    pub fn get_mosquito(h: Handle) -> Option<&'static mut MosquitoFsm> {
        match get_critter(h) {
            Some(Critter::Mosquito(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_moss_walker(tree: MossWalkerFsm) -> Handle {
        put_critter(Critter::MossWalker(tree))
    }
    pub fn get_moss_walker(h: Handle) -> Option<&'static mut MossWalkerFsm> {
        match get_critter(h) {
            Some(Critter::MossWalker(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_moss_charger(tree: MossChargerFsm) -> Handle {
        put_critter(Critter::MossCharger(tree))
    }
    pub fn get_moss_charger(h: Handle) -> Option<&'static mut MossChargerFsm> {
        match get_critter(h) {
            Some(Critter::MossCharger(t)) => Some(t),
            _ => None,
        }
    }
    pub fn put_baldur(tree: BaldurFsm) -> Handle {
        put_critter(Critter::Baldur(tree))
    }
    pub fn get_baldur(h: Handle) -> Option<&'static mut BaldurFsm> {
        match get_critter(h) {
            Some(Critter::Baldur(t)) => Some(t),
            _ => None,
        }
    }
}
/// One controller runtime per actor; Crawler retains its original graph state.
#[derive(Clone, Copy)]
enum Runtime {
    Crawler(hk_sim::crawler_fsm::Crawler),
    Runner(RunnerRuntime),
    Climber(ClimberRuntime),
    Vengefly(VengeflyRuntime),
    FsmActor(FsmRuntime),
    Gruzzer(GruzzerRuntime),
    AcidFlyer(AcidFlyerRuntime),
    Mosquito(MosquitoRuntime),
    MossWalker(MossWalkerRuntime),
    MossCharger(MossChargerRuntime),
    FatFly(FatFlyRuntime),
    Baldur(BaldurRuntime),
    Aspid(AspidRuntime),
    Hatcher(HatcherRuntime),
    HatcherBaby(BabyRuntime),
    ZombieShield(ZombieShieldRuntime),
    MossKnight(moss_knight::Knight),
    VengeflyKing(vengefly_king::King),
    MegaMossCharger(mega_moss_charger::Mega),
    HuskGuard(HuskGuardRuntime),
    Blocker(BlockerRuntime),
    Pigeon(PigeonRuntime),
    HornetEncounter(hornet_encounter::Sighted),
    /// No senses and no body: only the looping clip's clock advances.
    Static {
        animation_tick: u32,
    },
    FalseKnight(FalseKnightRuntime),
    Mawlek(MawlekRuntime),
    GruzMother(GruzRuntime),
}
// `EnemyWorld` is a field of `frame::Game`, which is a local of `main`, so the
// widest `Runtime` variant is paid thirty-two times inside main's stack frame.
// The Hatcher and its cage member are both far narrower than the boss; this
// holds the pair to that promise rather than leaving it to a later measurement.
// 92 since the boss carries its Head's clip and the Death Head's slide: eight
// bytes a slot, 256 bytes of main's frame in all.
const _: () = assert!(core::mem::size_of::<Runtime>() == 92,
    "a controller runtime wider than the False Knight's grows main's stack frame by 32 of the difference");
impl Actor {
    /// RecoilByDirection is shared by direct hits and the shell trigger. A
    /// shell push bypasses HealthManager, leaving its hit direction untouched.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn start_recoil(&mut self, spec: &ActorSpec, kind: u16, facing: i32, magnitude: i32) {
        let recoil_ticks = match spec.controller {
            ActorController::Crawler { recoil_steps } => recoil_steps as u16,
            _ => spec.recoil_ticks,
        };
        // The Mosquito's `SetRecoilSpeed` zeroes it for a lunge; otherwise
        // it recoils at the cooked speed, which carries the 50 Hz step
        // quantisation of its duration.
        let recoil_speed = self.mosquito().map_or(spec.recoil_speed, |m| {
            if m.recoil_speed() == 0 {
                0
            } else {
                spec.recoil_speed
            }
        });
        let recoil_speed = match &mut self.runtime {
            Runtime::FsmActor(f) => {
                if f.recoil_speed >= 0 { f.recoil_speed } else { recoil_speed }
            }
            _ => recoil_speed,
        };
        let recoil_speed = psx_math::int32::mul_shr_i32(recoil_speed, magnitude, 16);
        // `Recoil.UpdatePhysics` runs in FixedUpdate: a recoilDuration of 0.15 s is eight 20 ms steps
        // (the eighth starts with 0.01 s left), so the hit carries the actor 0.16 s of its speed. The
        // nine ticks here are the duration at 60 Hz, so the speed takes up the difference (divided
        // first: exact to a 65536th of a unit a second). The Crawler's eight are the steps themselves.
        // A recoilDuration of 0.25 s is thirteen steps in fifteen ticks: 26/25 of the speed.
        let recoil_speed = match recoil_ticks {
            9 => recoil_speed / 15 * 16,
            15 => recoil_speed / 25 * 26,
            _ => recoil_speed,
        };
        self.recoil_left = recoil_ticks;
        self.recoil = match kind {
            2 => [0, recoil_speed],
            3 => [0, -recoil_speed],
            _ => [facing * recoil_speed, 0],
        };
        // A wall or roof Moss Walker's `Recoil` is frozen (`Wall`/`Roof`
        // SetRecoilFreeze): `Recoil::Freeze` zeroes its velocity instead.
        if let Runtime::MossWalker(ref mut m) = self.runtime {
            if !m.recoils() {
                m.stopped();
                self.recoil_left = 0;
            }
        }
    }
    fn runner(&self) -> Option<RunnerRuntime> {
        if let Runtime::Runner(r) = self.runtime {
            Some(r)
        } else {
            None
        }
    }
    fn runner_mut(&mut self) -> Option<&mut RunnerRuntime> {
        if let Runtime::Runner(r) = &mut self.runtime {
            Some(r)
        } else {
            None
        }
    }
    fn climber(&self) -> Option<ClimberRuntime> {
        if let Runtime::Climber(c) = self.runtime {
            crate::modules::require(crate::modules::CLIMBER).then_some(c)
        } else {
            None
        }
    }
    fn climber_mut(&mut self) -> Option<&mut ClimberRuntime> {
        if let Runtime::Climber(c) = &mut self.runtime {
            crate::modules::require(crate::modules::CLIMBER).then_some(c)
        } else {
            None
        }
    }
    fn vengefly(&self) -> Option<VengeflyRuntime> {
        if let Runtime::Vengefly(v) = self.runtime {
            fsm3_ready(crate::modules::VENGEFLY, crate::modules::FSM3_VENGEFLY3).then_some(v)
        } else {
            None
        }
    }
    /// The Shaker's gas hit box is on and overlaps `body`; while it is on the cloud puffs every twelve ticks (the boss emitters'
    /// `bleed` of the scene's Shaker look, host/hk-cook break_effects/fx.rs).
    #[inline(never)]
    fn gas_touch(&self, body: [i32; 4]) -> bool {
        let Runtime::Runner(r) = &self.runtime else { return false };
        // The tree's own `Gas Hit Box` when the Shaker runs its tree (dev builds): on while its ActivateGameObject has it on, at
        // the scale its SetScale and iTweenScaleTo leave.
        #[cfg(feature = "dev-ram-8m")]
        let (age, scale) = match r.tree.and_then(walker_trees::get) {
            Some(t) => match t.gas() {
                Some(g) => g,
                None => return false,
            },
            None => match r.controller.gas_age() {
                Some(age) => (age, hk_sim::runner::gas_scale(age)),
                None => return false,
            },
        };
        #[cfg(not(feature = "dev-ram-8m"))]
        let (age, scale) = match r.controller.gas_age() {
            Some(age) => (age, hk_sim::runner::gas_scale(age)),
            None => return false,
        };
        if age % 12 == 0 {
            crate::boss_fx::request(crate::boss_fx::BLEED, self.x, self.y, self.scene);
        }
        hk_sim::polygon_hits_box(&hk_sim::runner::gas_polygon_scaled(scale, r.facing(), [self.x, self.y]), body)
    }
    /// A compact-tier family actor whose module and action code are resident. Every resident site asks this one
    /// copy; everything else about the tier is code in the `actor_fsm` module, so a new family adds nothing here.
    #[inline(never)]
    fn fsm_ready(&self) -> bool {
        match &self.runtime {
            Runtime::FsmActor(f) => {
                fsm3_ready(crate::modules::ACTOR_FSM, crate::modules::FSM_FAMILY_TREES[f.family as usize])
            }
            _ => false,
        }
    }
    fn gruzzer(&self) -> Option<GruzzerRuntime> {
        if let Runtime::Gruzzer(g) = self.runtime {
            fsm3_ready(crate::modules::GRUZZER, crate::modules::FSM3_GRUZZER3).then_some(g)
        } else {
            None
        }
    }
    fn acid_flyer(&self) -> Option<AcidFlyerRuntime> {
        if let Runtime::AcidFlyer(f) = self.runtime {
            crate::modules::require(crate::modules::MOSQUITO).then_some(f)
        } else {
            None
        }
    }
    fn mosquito(&self) -> Option<MosquitoRuntime> {
        if let Runtime::Mosquito(m) = self.runtime {
            crate::modules::require(crate::modules::MOSQUITO).then_some(m)
        } else {
            None
        }
    }
    /// The Mosquito's `TileDetector` in the world while it still has one: a
    /// nail target and part of its terrain body, mirrored with its facing.
    fn mosquito_tile(&self, spec: &ActorSpec) -> Option<[i32; 4]> {
        let ActorController::Mosquito { tile, .. } = spec.controller else {
            return None;
        };
        let Runtime::Mosquito(m) = self.runtime else {
            return None;
        };
        if !m.tile_detector() {
            return None;
        }
        let b = if self.walk.direction < 0 {
            tile
        } else {
            [-tile[2], tile[1], -tile[0], tile[3]]
        };
        Some([self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]])
    }
    /// A live patroller on a fixed path, which advances off view (`FAR_RATE`): a compact-tier family that moves without
    /// gravity, so its step reads no terrain.
    fn far_patroller(&self) -> bool {
        // `fsm_ready` first: the family table lives in the `actor_fsm` module.
        !self.health.dead
            && self.fsm_ready()
            && matches!(&self.runtime, Runtime::FsmActor(f) if hk_sim::fsm_actor::moves(f.family) && !hk_sim::fsm_actor::gravity(f.family))
    }
    fn moss_walker(&self) -> Option<MossWalkerRuntime> {
        if let Runtime::MossWalker(m) = self.runtime {
            crate::modules::require(crate::modules::MOSS_WALKER).then_some(m)
        } else {
            None
        }
    }
    fn fat_fly(&self) -> Option<&FatFlyRuntime> {
        match &self.runtime {
            Runtime::FatFly(f) if crate::modules::require(crate::modules::FAT_FLY) => Some(f),
            _ => None,
        }
    }
    /// By reference: the runtime is wide, and a copy out and back is resident code at every site.
    fn moss_charger(&self) -> Option<&MossChargerRuntime> {
        match &self.runtime {
            Runtime::MossCharger(m) if crate::modules::require(crate::modules::MOSS_CHARGER) => Some(m),
            _ => None,
        }
    }
    /// The Moss Knight, while its module (`moss_knight`) is in. Out of line: the module test is
    /// resident code at each of its dozen sites otherwise.
    #[inline(never)]
    fn moss_knight(&self) -> Option<&moss_knight::Knight> {
        match &self.runtime {
            Runtime::MossKnight(k) if crate::modules::require(crate::modules::MOSS_KNIGHT) => Some(k),
            _ => None,
        }
    }
    /// The Massive Moss Charger, while its module (`mega_moss_charger`) is in.
    #[inline(never)]
    fn mega_moss_charger(&self) -> Option<&mega_moss_charger::Mega> {
        match &self.runtime {
            Runtime::MegaMossCharger(m) if crate::modules::require(crate::modules::MEGA_MOSS_CHARGER) => Some(m),
            _ => None,
        }
    }
    /// The Vengefly King, while its module (`gruz_mother`) is in.
    #[inline(never)]
    fn vengefly_king(&self) -> Option<&vengefly_king::King> {
        match &self.runtime {
            Runtime::VengeflyKing(k) if crate::modules::require(crate::modules::GRUZ_MOTHER) => Some(k),
            _ => None,
        }
    }
    /// A buried Moss Walker: `SetInvincible` with preventInvincibleEffect (no
    /// recoil, no effect), NonBouncer active and DamageHero 0.
    fn buried(&self) -> bool {
        matches!(self.runtime, Runtime::MossWalker(m) if m.hidden())
    }
    /// What a walk reads as buried (HK_ACT_BURIED, and no foe in HK_ACT): a buried Moss Walker, or a Moss Charger in
    /// its tuft (`Init`, `Hidden`, `Emerge Pause`, `Submerge CD`: collider and renderer off), which nothing can hit and
    /// which hurts nothing (its frame box is `NO_FRAME_BOX` while hidden, so `buried` need not know it).
    #[inline(never)]
    fn walk_buried(&self) -> bool {
        self.buried() || matches!(&self.runtime, Runtime::MossCharger(m) if !m.visible())
    }
    /// `HealthManager.IsBlockingByDirection` for a hit from `cardinal` (0 right, 1 up, 2 left, 3 down) that no
    /// `Spell Vulnerable` tag lets through: the nail's, and Thorns of Agony's (attack type Generic). The live
    /// `SetInvincible` of a Zombie Shield, a shut Blocker, a Moss Charger or a buried Moss Walker, and the Acid Flyer's
    /// `invincibleFromDirection`, ride in as the `invincible` flag `ActorHealth` tests.
    #[inline(never)]
    fn blocking_params(&self, spec: &ActorSpec, cardinal: u8) -> hk_sim::EnemyParams {
        match (self.zombie_shield(), self.blocker()) {
            (Some(shield), _) => hk_sim::EnemyParams {
                invincible: shield.controller.blocks(cardinal),
                ..spec.health
            },
            // The Blocker's shell is the same live `SetInvincible`, but
            // it leaves `invincibleFromDirection` at the authored 0 and
            // `IsBlockingByDirection` answers true for every cardinal in
            // that case, so a shut Blocker blocks the pogo too.
            (_, Some(blocker)) => hk_sim::EnemyParams {
                invincible: blocker.controller.invincible(),
                ..spec.health
            },
            // `invincibleFromDirection` 7: up and down slashes bounce
            // off; the body is never invincible otherwise.
            _ if self.acid_flyer_shell(spec).is_some() => hk_sim::EnemyParams {
                invincible: hk_sim::acid_flyer::blocks(cardinal, false),
                ..spec.health
            },
            _ if self.buried() => hk_sim::EnemyParams {
                invincible: true,
                ..spec.health
            },
            // `HealthManager.invincible` from the start; `In Air` clears it.
            // The Moss Knight's shield is the same live `SetInvincible` and direction.
            _ if self.moss_knight().is_some() => hk_sim::EnemyParams {
                invincible: self.moss_knight().is_some_and(|k| k.controller.blocks(cardinal, false)),
                ..spec.health
            },
            _ if matches!(self.runtime, Runtime::MossCharger(_)) => hk_sim::EnemyParams {
                invincible: self.moss_charger().is_some_and(|m| m.invincible()),
                ..spec.health
            },
            // `SetInvincible` from `Submerge CD` until `Emerge`/`Leap Start`.
            _ if matches!(self.runtime, Runtime::MegaMossCharger(_)) => hk_sim::EnemyParams {
                invincible: self.mega_moss_charger().is_none_or(|m| m.invincible()),
                ..spec.health
            },
            // A compact-tier family's `invincibleFromDirection` (the Acid Walker's 4: a down-slash is blocked).
            _ if self.fsm_blocks_from() != 0 => hk_sim::EnemyParams {
                invincible: hk_sim::fsm_actor::blocks(self.fsm_blocks_from(), cardinal),
                ..spec.health
            },
            // A compact-tier tree's SetInvincible, once it has written one (the Plant Turret's Hide and Wake).
            _ if matches!(self.runtime, Runtime::FsmActor(f) if f.invincible != 0) => hk_sim::EnemyParams {
                invincible: matches!(self.runtime, Runtime::FsmActor(f) if f.invincible == 2),
                ..spec.health
            },
            _ => spec.health,
        }
    }
    /// A compact-tier family's `invincibleFromDirection` (0: none).
    fn fsm_blocks_from(&self) -> u8 {
        match &self.runtime {
            Runtime::FsmActor(f) if self.fsm_ready() => hk_sim::fsm_actor::blocks_from(f.family),
            _ => 0,
        }
    }
    /// A compact-tier family's `Shell` (the Acid Walker's): its world box at the object's position, unmirrored, while the
    /// object lives.
    fn fsm_shell(&self) -> Option<[i32; 4]> {
        let Runtime::FsmActor(f) = &self.runtime else { return None };
        if !self.fsm_ready() || self.health.dead {
            return None;
        }
        let b = hk_sim::fsm_actor::shell(f.family)?;
        Some([self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]])
    }
    /// The object carries `BigBouncer`: the Acid Flyer, or a compact-tier family that has it.
    fn big_bouncer(&self, spec: &ActorSpec) -> bool {
        self.acid_flyer_shell(spec).is_some()
            || matches!(&self.runtime, Runtime::FsmActor(f) if self.fsm_ready() && hk_sim::fsm_actor::bounce_high(f.family))
    }
    /// A down-slash blocked on a compact-tier object or its Shell: its tree takes BLOCKED DOWN.
    // Out of line in every build: the guarded call into the module stays in this function, the caller
    // host/module_edges.json approves. Inlined into `frame::simulate` (as the 8 MiB dev link did), the
    // publisher sees an unapproved resident call into the module and refuses the image.
    #[inline(never)]
    fn fsm_blocked_down(&mut self) {
        if let Runtime::FsmActor(f) = &mut self.runtime {
            f.fsm.blocked_down();
        }
        // The Acid Flyer's shell relays it to the root (`Block Bounce`) when its trees drive it.
        if let Runtime::AcidFlyer(f) = &mut self.runtime {
            if let Some(t) = f.tree().filter(|_| crate::modules::require(crate::modules::MOSQUITO)) {
                t.blocked_down([self.x, self.y], [self.x, self.y]);
            }
        }
    }
    /// The detached `Shell`'s world box: it follows the body and never mirrors.
    fn acid_flyer_shell(&self, spec: &ActorSpec) -> Option<[i32; 4]> {
        let ActorController::AcidFlyer { shell, .. } = spec.controller else {
            return None;
        };
        Some([
            self.x + shell[0],
            self.y + shell[1],
            self.x + shell[2],
            self.y + shell[3],
        ])
    }
    fn baldur(&self) -> Option<BaldurRuntime> {
        if let Runtime::Baldur(b) = self.runtime {
            crate::modules::require(crate::modules::BALDUR).then_some(b)
        } else {
            None
        }
    }
    fn baldur_mut(&mut self) -> Option<&mut BaldurRuntime> {
        if let Runtime::Baldur(b) = &mut self.runtime {
            crate::modules::require(crate::modules::BALDUR).then_some(b)
        } else {
            None
        }
    }
    fn aspid(&self) -> Option<AspidRuntime> {
        if let Runtime::Aspid(a) = self.runtime {
            crate::modules::require(crate::modules::ASPID).then_some(a)
        } else {
            None
        }
    }
    fn hatcher(&self) -> Option<HatcherRuntime> {
        if let Runtime::Hatcher(h) = self.runtime {
            crate::modules::require(crate::modules::HATCHER).then_some(h)
        } else {
            None
        }
    }
    fn baby(&self) -> Option<BabyRuntime> {
        if let Runtime::HatcherBaby(b) = self.runtime {
            crate::modules::require(crate::modules::HATCHER).then_some(b)
        } else {
            None
        }
    }
    fn zombie_shield(&self) -> Option<ZombieShieldRuntime> {
        if let Runtime::ZombieShield(z) = self.runtime {
            crate::modules::require(crate::modules::HUSKS).then_some(z)
        } else {
            None
        }
    }
    fn zombie_shield_mut(&mut self) -> Option<&mut ZombieShieldRuntime> {
        // Only the shield runtime can call sword_box. An eager tuple
        // condition reports a missing HUSKS module for every other actor.
        if let Runtime::ZombieShield(z) = &mut self.runtime {
            crate::modules::require(crate::modules::HUSKS).then_some(z)
        } else {
            None
        }
    }
    fn blocker(&self) -> Option<BlockerRuntime> {
        if let Runtime::Blocker(b) = self.runtime {
            crate::modules::require(crate::modules::BALDUR).then_some(b)
        } else {
            None
        }
    }
    fn husk_guard(&self) -> Option<HuskGuardRuntime> {
        if let Runtime::HuskGuard(g) = self.runtime {
            crate::modules::require(crate::modules::HUSKS).then_some(g)
        } else {
            None
        }
    }
    fn pigeon(&self) -> Option<PigeonRuntime> {
        if let Runtime::Pigeon(p) = self.runtime {
            crate::modules::require(crate::modules::PIGEON).then_some(p)
        } else {
            None
        }
    }
    /// One of Hornet's Greenpath sightings; her code rides the Pigeon's module.
    fn hornet_encounter(&self) -> Option<hornet_encounter::Sighted> {
        if let Runtime::HornetEncounter(h) = self.runtime {
            crate::modules::require(crate::modules::PIGEON).then_some(h)
        } else {
            None
        }
    }
    /// A cage member still in the cage: `Control`'s `Inert`.
    fn parked_baby(&self) -> bool {
        self.baby()
            .is_some_and(|b| b.phase() == hk_sim::hatcher::BabyPhase::Inert)
    }
    /// The `Death` state, which recycles instead of removing: hp back to five,
    /// the dead flag cleared, the body reparented to the cage and moved to the
    /// cage's own origin, which is where the placement already puts it.
    ///
    /// `geo_paid` and `dream_taken` deliberately survive, because `Death` does
    /// not reset either source component: the baby drops no Geo at all, and its
    /// `EnemyDreamnailReaction` pays once and stays paid until the scene reloads.
    fn park_baby(&mut self, placement: &hk_sim::ActorPlacement, spec: &ActorSpec) {
        self.x = placement.x;
        self.y = placement.y;
        self.vy = 0;
        self.recoil_left = 0;
        self.recoil = [0; 2];
        self.health.refill(spec.health);
        if let Runtime::HatcherBaby(baby) = &mut self.runtime {
            baby.park();
            baby.animation_tick = 0;
        }
    }
    fn immobile(&self) -> Option<u32> {
        if let Runtime::Static { animation_tick } = self.runtime {
            Some(animation_tick)
        } else {
            None
        }
    }
    // Boss and husk code streams with its rooms (modules.rs): these refuse a
    // runtime whose module is not resident, so it is inert rather than a call
    // into a trap.
    fn false_knight(&self) -> Option<FalseKnightRuntime> {
        if let Runtime::FalseKnight(b) = self.runtime {
            crate::modules::require(crate::modules::FALSE_KNIGHT).then_some(b)
        } else {
            None
        }
    }
    fn mawlek(&self) -> Option<MawlekRuntime> {
        if let Runtime::Mawlek(m) = self.runtime {
            crate::modules::require(crate::modules::MAWLEK).then_some(m)
        } else {
            None
        }
    }
    fn gruz(&self) -> Option<GruzRuntime> {
        if let Runtime::GruzMother(g) = self.runtime {
            crate::modules::require(crate::modules::GRUZ_MOTHER).then_some(g)
        } else {
            None
        }
    }
    /// A reserve fly still waiting under the room.
    /// `EnemyDeathEffects.enemyDeathType`, and how far under the enemy its `effectOrigin` lies (Q16), as every placement of
    /// these families authors them.
    fn death_kind(&self) -> (crate::hit_fx::Death, i32) {
        use crate::hit_fx::Death;
        match self.runtime {
            Runtime::HatcherBaby(_) => (Death::Small, ONE / 2),
            Runtime::HuskGuard(_) => (Death::Large, 2 * ONE),
            Runtime::Blocker(_)
            | Runtime::GruzMother(_)
            | Runtime::Mawlek(_)
            | Runtime::MegaMossCharger(_)
            | Runtime::VengeflyKing(_) => (Death::Large, 0),
            // The walkers' -0.2, under the width of a drop on the rest.
            _ => (Death::Infected, ONE / 5),
        }
    }
    fn parked_reserve(&self) -> bool {
        self.gruzzer().is_some_and(|f| f.parked)
            || matches!(self.runtime, Runtime::Vengefly(f) if f.parked || f.descend != 0)
    }
    fn seat_gruz(&mut self, boss: GruzRuntime) {
        self.runtime = Runtime::GruzMother(boss);
        if !boss.controller.asleep() {
            self.publish_gruz(boss);
        }
    }
    fn publish_gruz(&self, boss: GruzRuntime) {
        unsafe {
            HK_GZ_HP = self.health.hp as i32;
            HK_GZ_PHASE = boss.controller.phase() as u32;
            HK_GZ_X = self.x;
            HK_GZ_Y = self.y;
            HK_GZ_ARENA = boss.arena.phase() as u32;
            HK_GZ_ACTIVATED = u32::from(boss.arena.activated());
        }
    }
    /// Write the Mawlek back and mirror what a route reads off it, the False
    /// Knight's `seat_false_knight` rule: every exit goes through here, and a
    /// lurking body publishes nothing because nothing on it can move.
    fn seat_mawlek(&mut self, boss: MawlekRuntime) {
        self.runtime = Runtime::Mawlek(boss);
        if boss.controller.phase() != hk_sim::mawlek::Phase::Dormant {
            self.publish_mawlek(boss);
        }
    }
    fn publish_mawlek(&self, boss: MawlekRuntime) {
        unsafe {
            HK_MW_HP = self.health.hp as i32;
            HK_MW_X = self.x;
            HK_MW_Y = self.y;
            HK_MW_PHASE = boss.controller.phase() as u32;
            HK_MW_ACTIVE = u32::from(boss.controller.active());
            HK_MW_ARENA = boss.arena.phase() as u32;
            HK_MW_ACTIVATED = u32::from(boss.arena.activated());
        }
    }
    /// Write the boss back and mirror what a route reads off it.
    ///
    /// The runtime is `Copy` and is taken out, stepped and put back from three
    /// places: the tick that advances it, the nail pass that strikes it, and
    /// the dead path that keeps the arena counting through `End Wait`. Every
    /// one of those goes through here, so the live values cannot be published
    /// by two of the three and quietly go stale in the other.
    ///
    /// Dormant is free and stays free. None of these can move while the boss
    /// hangs in the ceiling waiting on one AABB, and `sync_region` published
    /// them once when the actor was seated, so the tick the room spends most of
    /// its life in pays nothing for them.
    fn seat_false_knight(&mut self, boss: FalseKnightRuntime) {
        self.runtime = Runtime::FalseKnight(boss);
        if boss.controller.phase() != hk_sim::false_knight::Phase::Dormant {
            self.publish_false_knight(boss);
        }
    }
    /// The one place the fight's live values reach a route.
    fn publish_false_knight(&self, boss: FalseKnightRuntime) {
        unsafe {
            HK_FK_HP = self.health.hp as i32;
            HK_FK_HEAD_HP = boss.head.hp as i32;
            HK_FK_ACTIVE =
                u32::from(boss.controller.phase() != hk_sim::false_knight::Phase::Dormant);
            HK_FK_EXPOSED = u32::from(boss.controller.head_exposed());
            HK_FK_STUNNED = boss.controller.stunned() as u32;
            HK_FK_ARENA = boss.arena.phase() as u32;
            HK_FK_ACTIVATED = u32::from(boss.arena.activated());
        }
    }
    fn is_flyer(&self) -> bool {
        matches!(
            self.runtime,
            Runtime::Vengefly(_)
                | Runtime::Gruzzer(_)
                | Runtime::Baldur(_)
                | Runtime::Aspid(_)
                | Runtime::Hatcher(_)
                | Runtime::HatcherBaby(_)
        )
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn new(scene: usize, placement: &hk_sim::ActorPlacement, spec: &ActorSpec) -> Self {
        let seed = roll(placement.source_id);
        Self {
            scene,
            source_id: placement.source_id,
            x: placement.x,
            y: placement.y,
            vy: 0,
            grounded: false,
            initial_direction: placement.initial_direction as i8,
            spawn_quarter: ((placement.rotation_q16 + 45 * ONE).div_euclid(90 * ONE)).rem_euclid(4)
                as i8,
            spawn_state: SpawnState::Pending,
            health: ActorHealth::new(spec.health),
            walk: WalkState::new(
                placement.initial_direction,
                placement.random_start_direction && seed & 0x80000000 != 0,
            ),
            recoil_left: 0,
            recoil_fixed_accumulator: 0,
            recoil: [0; 2],
            corpse: None,
            geo_paid: false,
            journal: placement.journal,
            dream_taken: false,
            located: crate::disc::Located::NONE,
            runtime: match spec.controller {
                ActorController::Crawler { .. } => {
                    let crawler=hk_sim::crawler_fsm::Crawler::new(scene,placement.source_id,seed);
                    // Other native geometry fixtures author synthetic actor IDs.
                    // Production has no fallback for an unbound placement.
                    #[cfg(test)]
                    let crawler=crawler.or_else(||{let (s,id,_,_)=hk_sim::crawler_fsm::GRAPHS[0];hk_sim::crawler_fsm::Crawler::new(s as usize,id,seed)});
                    Runtime::Crawler(crawler.expect("Crawler original graph binding"))
                },
                ActorController::Runner { params, .. } => {
                    // A mirrored placement starts facing right; the cooker takes
                    // the sign from the transform, so both are supported now.
                    assert!(
                        placement.initial_direction.abs() == 1 && !placement.random_start_direction,
                        "unsupported Runner initial facing variant"
                    );
                    Runtime::Runner(RunnerRuntime {
                        controller: if scene == 44 && placement.source_id == 14796 {
                            // The cooker pins this original Temple Walker's
                            // startInactive; its independent Swipe FSM is ready.
                            hk_sim::runner::Runner::with_facing(params, placement.initial_direction as i8).with_inactive_walker()
                        } else { hk_sim::runner::Runner::with_facing(
                            params,
                            placement.initial_direction as i8,
                        ) },
                        rng: seed,
                        vx: 0,
                        animation_tick: 0,
                        #[cfg(feature = "dev-ram-8m")]
                        tree: walker_tree(
                            scene,
                            placement.source_id,
                            params,
                            placement.initial_direction as i8,
                            scene == 44 && placement.source_id == 14796,
                            seed,
                        ),
                    })
                }
                ActorController::Climber { .. } => Runtime::Climber(ClimberRuntime {
                    // Unit positive scale is the recognizer's contract, so the
                    // authored rotation is the whole of the starting pose.
                    controller: hk_sim::climber::Climber::new(
                        [placement.x, placement.y],
                        placement.rotation_q16,
                        1,
                        placement.start_right,
                    )
                    .expect("validated Climber placement"),
                    velocity: [0; 2],
                    animation_tick: 0,
                    clip: hk_sim::climber::Clip::Walk,
                    end_token: None,
                }),
                ActorController::Vengefly { reserve, .. } => Runtime::Vengefly(VengeflyRuntime {
                    controller: hk_sim::vengefly::Vengefly::facing_from(
                        [placement.x, placement.y],
                        seed,
                        if placement.initial_direction > 0 { 1 } else { -1 },
                    ),
                    animation_tick: 0,
                    clip: hk_sim::vengefly::Clip::Idle,
                    parked: reserve,
                    alert: false,
                    descend: 0,
                }),
                ActorController::VengeflyKing => Runtime::VengeflyKing(vengefly_king::seat(seed)),
                ActorController::MegaMossCharger => {
                    Runtime::MegaMossCharger(mega_moss_charger::seat([placement.x, placement.y], seed))
                }
                ActorController::FsmActor { family, vary, .. } => {
                    Self::spawn_fsm_actor(family, seed, placement, vary)
                }
                ActorController::Gruzzer => Runtime::Gruzzer(GruzzerRuntime {
                    controller: hk_sim::gruzzer::Gruzzer::new(seed),
                    activation: if scene == 4 && (7038..=7046).contains(&placement.source_id) { 255 } else { 0 },
                    animation_tick: 0,
                    reserve: false,
                    parked: false,
                    reported: false,
                }),
                ActorController::GruzzerReserve { .. } => Runtime::Gruzzer(GruzzerRuntime {
                    controller: hk_sim::gruzzer::Gruzzer::new(seed),
                    activation: 0,
                    animation_tick: 0,
                    reserve: true,
                    parked: true,
                    reported: false,
                }),
                // `Battle Control`'s `Init`: a won arena takes `Activate`, which
                // destroys the gates and the `Giant Fly` (`sync_region` then
                // seats it dead and the reserve stays parked for good).
                ActorController::GruzMother => {
                    let activated =
                        crate::persist::get(crate::persist::Kind::BattleScene, scene, 0).is_some();
                    let arena = hk_sim::boss::Arena::new(activated);
                    crate::battle_gates::arena_entry(
                        scene,
                        arena.enter().contains(hk_sim::boss::Action::QuickOpenGates),
                    );
                    let controller = if activated {
                        hk_sim::gruz_mother::GruzMother::gone()
                    } else {
                        hk_sim::gruz_mother::GruzMother::new(seed)
                    };
                    Runtime::GruzMother(GruzRuntime {
                        controller,
                        arena,
                        tick: 0,
                        separated: false,
                        rumble: false,
                        grounded: false,
                        box_sprite: NO_BOX,
                        body_loop: GZ_LOOP_OFF,
                    })
                }
                // Facing left as authored (the art faces left); `Idle`'s first
                // FaceObject turns it toward the hero.
                ActorController::AcidFlyer {
                    amount,
                    speed,
                    lead,
                    ..
                } => Runtime::AcidFlyer(AcidFlyerRuntime {
                    controller: hk_sim::acid_flyer::AcidFlyer::with_lead(amount, speed, lead),
                    origin_y: placement.y,
                    animation_tick: 0,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: acid_flyer_tree(scene, placement.source_id, seed),
                }),
                // `Check Type` on the placement's world rotation and y scale;
                // `Check Dir` on its x scale, which the cook writes as the facing.
                ActorController::MossWalker { flip_y, .. } => Runtime::MossWalker(MossWalkerRuntime {
                    controller: hk_sim::moss_walker::MossWalker::new(
                        if placement.initial_direction > 0 { 1 } else { -1 },
                        placement.start_alert,
                        seed,
                        hk_sim::moss_walker::Surface::check_type(
                            ((placement.rotation_q16 + 45 * ONE).div_euclid(90 * ONE)).rem_euclid(4) as u8,
                            flip_y,
                        ),
                    ),
                    animation_tick: 0,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: moss_walker_tree(
                        scene,
                        placement.source_id,
                        if placement.initial_direction > 0 { 1 } else { -1 },
                        placement.rotation_q16,
                        flip_y,
                        seed,
                    ),
                }),
                ActorController::FatFly { .. } => Runtime::FatFly(FatFlyRuntime {
                    controller: hk_sim::fat_fly::FatFly::new(placement.start_right, seed),
                    animation_tick: 0,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: fat_fly_tree(scene, placement.source_id, placement.start_right, seed),
                }),
                // `Init`: `X Min`/`X Max` are the tuft's x less/plus half the range box's width, 2 inside.
                ActorController::MossCharger { range, scale_y, .. } => Runtime::MossCharger(MossChargerRuntime {
                    controller: hk_sim::moss_charger::MossCharger::scaled(
                        [placement.x, placement.y],
                        (range[2] - range[0]) / 2 - hk_sim::moss_charger::RANGE_MARGIN,
                        seed,
                        scale_y,
                    ),
                    animation_tick: 0,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: moss_charger_tree(
                        scene,
                        placement.source_id,
                        [range[2] - range[0], range[3] - range[1]],
                        scale_y,
                        seed,
                    ),
                }),
                ActorController::Mosquito { .. } => Runtime::Mosquito(MosquitoRuntime {
                    controller: hk_sim::mosquito::Mosquito::new([placement.x, placement.y], seed),
                    animation_tick: 0,
                    hit_terrain: false,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: mosquito_tree(scene, placement.source_id, seed),
                }),
                ActorController::Baldur { .. } => Runtime::Baldur(BaldurRuntime {
                    controller: hk_sim::baldur::Baldur::new(seed),
                    animation_tick: 0,
                    clip: hk_sim::baldur::Clip::Idle,
                    vx: 0,
                    wall: false,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: baldur_tree(scene, placement.source_id, if placement.initial_direction > 0 { 1 } else { -1 }, seed),
                }),
                ActorController::Aspid { .. } => {
                    let controller = if placement.start_alert {
                        hk_sim::aspid::Aspid::new_alert([placement.x, placement.y], seed)
                    } else {
                        hk_sim::aspid::Aspid::new([placement.x, placement.y], seed)
                    };
                    Runtime::Aspid(AspidRuntime {
                        controller,
                        activation: if (scene == 5 && matches!(placement.source_id, 5314 | 5315))
                            || (scene == 9 && placement.source_id == 4166)
                            || (scene == 17 && placement.source_id == 4931) { 255 } else { 0 },
                        animation_tick: 10,
                        clip: hk_sim::aspid::Clip::Fly,
                        #[cfg(feature = "dev-ram-8m")]
                        tree: aspid_tree(scene, placement.source_id, seed),
                    })
                }
                ActorController::Hatcher { max_hatched, .. } => {
                    let controller = if placement.start_alert {
                        hk_sim::hatcher::Hatcher::new_alert([placement.x, placement.y], seed)
                    } else {
                        hk_sim::hatcher::Hatcher::new([placement.x, placement.y], seed)
                    };
                    // The arena's `Hatcher NP` counts what it releases.
                    let controller = if max_hatched != 0 {
                        controller.with_cap(max_hatched)
                    } else {
                        controller
                    };
                    Runtime::Hatcher(HatcherRuntime {
                        controller,
                        activation: if scene == 17 && placement.source_id == 5007 { 255 } else { 0 },
                        animation_tick: hk_sim::hatcher::FLY_START_TICKS,
                        clip: hk_sim::hatcher::Clip::Fly,
                        #[cfg(feature = "dev-ram-8m")]
                        tree: hatcher_tree(scene, placement.source_id, seed, false),
                    })
                }
                // `Init` parks it where the cooker found it, which is the cage.
                ActorController::HatcherBaby => Runtime::HatcherBaby(BabyRuntime {
                    controller: hk_sim::hatcher::Baby::new(seed),
                    animation_tick: 0,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: hatcher_tree(scene, placement.source_id, seed, true),
                }),
                ActorController::MossKnight { flags, .. } => Runtime::MossKnight(moss_knight::seat(
                    scene,
                    placement.initial_direction,
                    flags,
                    seed,
                )),
                ActorController::ZombieShield { .. } => {
                    // Its Walker carries the Runner's own `rightScale` of -1,
                    // so the cooked sign is the placement's transform mirror.
                    assert!(
                        placement.initial_direction.abs() == 1 && !placement.random_start_direction,
                        "unsupported Zombie Shield initial facing variant"
                    );
                    Runtime::ZombieShield(ZombieShieldRuntime {
                        controller: hk_sim::zombie_shield::ZombieShield::with_facing(
                            placement.initial_direction as i8,
                        ),
                        rng: seed,
                        animation_tick: 0,
                        parried: false,
                    })
                }
                ActorController::HuskGuard { .. } => Runtime::HuskGuard(HuskGuardRuntime {
                    controller: hk_sim::husk_guard::HuskGuard::new(
                        placement.x,
                        placement.initial_direction as i8,
                        seed,
                    ),
                    animation_tick: 0,
                    swipe_left: 0,
                    run_loop: false,
                }),
                // `Init` plays `Closed` and raises the shell; `Direction` then
                // branches on the FSM's own `Facing Right`, which the cook
                // writes as the placement's `initial_direction` after proving
                // the transform mirror agrees (host/blocker.py `_launch`).
                ActorController::Blocker { sleeps, .. } => Runtime::Blocker(BlockerRuntime {
                    controller: hk_sim::blocker::Blocker::new(sleeps, placement.initial_direction > 0),
                    rng: seed,
                    animation_tick: 0,
                }),
                // Which idle loop it plays and which frame of it are draws off
                // this seed, and so is the mirror, which `Set Frame` flips from
                // the placement's authored one rather than writing outright.
                ActorController::Pigeon { spawn_range, .. } => Runtime::Pigeon(PigeonRuntime {
                    controller: hk_sim::pigeon::Pigeon::new(
                        seed,
                        placement.initial_direction as i8,
                    ),
                    animation_tick: 0,
                    near_gone: if spawn_range != 0 { 2 } else { 0 },
                    spawn_range,
                    #[cfg(feature = "dev-ram-8m")]
                    tree: pigeon_tree(scene, placement.source_id, placement.initial_direction as i8, seed),
                }),
                ActorController::HornetEncounter { sighting, .. } => {
                    Runtime::HornetEncounter(hornet_encounter::Sighted::new(sighting, spec.walk_clip))
                }
                ActorController::Static { .. } => Runtime::Static { animation_tick: 0 },
                // `initial_direction` carries the sign the cooker read off the
                // placement's transform scale, and a positive source scale is
                // the art as authored, which that field writes as -1.
                //
                // `Pause` -> `Init`, which the source takes on the arena's first
                // frame. The `Battle Scene`'s PersistentBoolItem is a SceneData
                // item and `falseKnightFirstPlop` a PlayerData bool, both in
                // `persist`, so a cleared arena is still cleared after a scene
                // reload, a death respawn or a boot from the card.
                // `Pause` -> `Init` -> `Dormant`, or `Battle Control`'s
                // `Activate` destroying the body when the arena is already won
                // (`sync_region` then seats it dead). `initial_direction` is
                // the Walker's facing, from the placement's scale against its
                // negative rightScale.
                ActorController::Mawlek { .. } => {
                    // A scene load recreates the hero's `Roar Lock` and the
                    // arena at their start states.
                    unsafe {
                        ROAR_LOCK = false;
                        MW_PIECE_WAIT = false;
                    }
                    let activated =
                        crate::persist::get(crate::persist::Kind::BattleScene, scene, 0).is_some();
                    let arena = hk_sim::boss::Arena::with_end_wait(
                        activated,
                        hk_sim::mawlek::ARENA_END_TICKS,
                    );
                    crate::battle_gates::arena_entry(
                        scene,
                        arena.enter().contains(hk_sim::boss::Action::QuickOpenGates),
                    );
                    let controller = if activated {
                        hk_sim::mawlek::Mawlek::gone()
                    } else {
                        hk_sim::mawlek::Mawlek::new(
                            seed,
                            placement.x,
                            placement.initial_direction as i8,
                        )
                    };
                    let mut boss = MawlekRuntime {
                        controller,
                        arena,
                        clips: [0; 5],
                        ticks: [0; 5],
                        spit: 0,
                        vx: 0,
                        gravity: 0,
                        mesh: true,
                        vulnerable: false,
                        arm_hitbox: [false; 2],
                        parried: [false; 2],
                        separated: false,
                        blown: activated,
                    };
                    for (part, clip) in hk_sim::mawlek::Mawlek::INITIAL_CLIPS {
                        boss.play(part, clip);
                    }
                    Runtime::Mawlek(boss)
                }
                ActorController::FalseKnight { .. } => {
                    let arena = hk_sim::boss::Arena::new(
                        crate::persist::get(crate::persist::Kind::BattleScene, scene, 0).is_some(),
                    );
                    let first_plop =
                        crate::persist::player(crate::persist::FALSE_KNIGHT_FIRST_PLOP);
                    // Of `Init`'s actions the gates are the only ones with
                    // anywhere to go: `CameraLockArea B` is authored world the
                    // cook already lays down, and the arena floor the defeated
                    // branch activates is cooked terrain nothing can break.
                    crate::battle_gates::arena_entry(
                        scene,
                        arena.enter().contains(hk_sim::boss::Action::QuickOpenGates),
                    );
                    Runtime::FalseKnight(FalseKnightRuntime {
                        controller: hk_sim::false_knight::FalseKnight::new(seed, first_plop),
                        arena,
                        head: ActorHealth::new(FALSE_KNIGHT_HEAD),
                        animation_tick: 0,
                        clip: hk_sim::false_knight::Clip::Idle,
                        vx: 0,
                        gravity: hk_sim::false_knight::GRAVITY_IDLE,
                        kinematic: true,
                        hitter: false,
                        contact_damage: spec.health.contact_damage,
                        summon: 0,
                        separated: false,
                        head_clip: hk_sim::false_knight::HeadClip::Idle,
                        head_tick: 0,
                        blown: false,
                        death_head: 0,
                        death_head_tick: 0,
                        death_head_travel: 0,
                    })
                }
            },
        }
    }
    fn local_bounds(&self, spec: &ActorSpec) -> [i32; 4] {
        let b = spec.bounds;
        if self.fsm_ready() {
            return self.fsm_bounds(spec);
        }
        if let Some(k) = self.vengefly_king() {
            return vengefly_king::frame_box(k, spec);
        }
        if let Some(m) = self.mega_moss_charger() {
            return mega_moss_charger::frame_box(m);
        }
        if let Some(m) = self.moss_charger() {
            return m.collider().unwrap_or(NO_FRAME_BOX);
        }
        if let Some(climber) = self.climber() {
            // The source box collider turns with the transform; at rest the
            // rotation is cardinal, so the rotated box is again axis aligned.
            // The cooked box is already in the spawn pose, so only the turns
            // taken since spawn rotate it: a ceiling placement starts at 180
            // and its authored box is the upside-down one.
            let q = climber.quarter() - self.spawn_quarter as i32;
            let corners = [
                rotate_quarter([b[0], b[1]], q),
                rotate_quarter([b[2], b[3]], q),
            ];
            return [
                corners[0][0].min(corners[1][0]),
                corners[0][1].min(corners[1][1]),
                corners[0][0].max(corners[1][0]),
                corners[0][1].max(corners[1][1]),
            ];
        }
        if self.is_flyer() || self.walk.direction == self.initial_direction as i32 {
            b
        } else {
            [-b[2], b[1], -b[0], b[3]]
        }
    }
    /// One 60 Hz step of the kinematic Climber: motion along its surface
    /// direction, then the controller's ray-driven sensing or turn/stun timers.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_climber(
        &mut self,
        c: &mut ClimberRuntime,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) {
        use hk_sim::climber::{Action, Phase};
        c.animation_tick = c.animation_tick.saturating_add(1);
        // Its AudioSource loops `climer` (volume 0.277) from the start of the scene.
        crate::scene_sfx::loop_near(crate::scene_sfx::CLIMER, [self.x, self.y], 1135, 4096);
        let cast = |ray| climber_ray_hit(ray, count, edge);
        let apply =
            |actor: &mut Self, c: &mut ClimberRuntime, actions: hk_sim::climber::Actions| {
                for action in actions.iter() {
                    match action {
                        Action::Position(p) => {
                            actor.x = p[0];
                            actor.y = p[1];
                        }
                        Action::Velocity(v) => c.velocity = v,
                        Action::Rotation(_) => {}
                        Action::Play(clip) => {
                            c.clip = clip;
                            c.animation_tick = 0;
                        }
                        Action::AwaitEndOfFrame(token) => c.end_token = Some(token),
                    }
                }
            };
        match c.controller.phase() {
            Phase::AwaitAttachment => {
                let ray = c
                    .controller
                    .attachment_ray()
                    .expect("attachment ray while awaiting");
                let actions = c
                    .controller
                    .attach(cast(ray))
                    .expect("Climber attachment inside validated bounds");
                apply(self, c, actions);
                // StartCoroutine(Walk) runs its first iteration immediately.
                let actions = c
                    .controller
                    .walk_frame([self.x, self.y], |r| cast(r).is_some())
                    .expect("Climber walk inside validated bounds");
                apply(self, c, actions);
            }
            Phase::Walking => {
                self.x += c.velocity[0] / 60;
                self.y += c.velocity[1] / 60;
                let actions = c
                    .controller
                    .walk_frame([self.x, self.y], |r| cast(r).is_some())
                    .expect("Climber walk inside validated bounds");
                apply(self, c, actions);
            }
            Phase::Turning => {
                let actions = c
                    .controller
                    .turn_frame([self.x, self.y])
                    .expect("Climber turn inside validated bounds");
                apply(self, c, actions);
            }
            Phase::Stunned => {
                let actions = c.controller.stun_tick();
                apply(self, c, actions);
            }
            Phase::StunEndOfFrame => {
                if let Some(token) = c.end_token.take() {
                    let actions = c.controller.end_of_frame(token);
                    apply(self, c, actions);
                }
            }
            Phase::Dead => {}
        }
        // Every source Climber keeps its authored +1 scale and never flips it,
        // so the art is drawn as authored: -1 in this file's mirror convention,
        // where +1 mirrors (see `prepare_draws`). A vertical-strike corpse
        // takes this sign too.
        self.walk.direction = -1;
    }
    /// A shield push and a nail strike use the same animated hurt box.
    /// moss_knight() checks the actor and requires the live module first.
    #[inline(never)]
    fn hurt_bounds(&self, spec: &ActorSpec) -> [i32; 4] {
        match self.moss_knight() {
            Some(knight) => moss_knight::hurt_box(self, knight, spec),
            None => self.bounds(spec),
        }
    }
    fn bounds(&self, spec: &ActorSpec) -> [i32; 4] {
        let b = self.local_bounds(spec);
        [self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]]
    }
    /// Source `Check Health` on the body and `Health Check` on the `Head`.
    /// Neither HealthManager lets its owner die from a nail: zero on the body
    /// restores 65 and staggers, zero on the exposed Head restores 40 and ends
    /// the stagger, and only the third of those reaches the death sequence.
    ///
    /// `hits` is the attacker's own shape test against a world box, because the
    /// nail is a polygon and the Vengeful Spirit ball is a box. Returns whether
    /// it reached a box at all, so the caller answers it with the same recoil an
    /// invulnerable enemy gets, and what the hit was.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn strike_false_knight(
        &mut self,
        boss: &mut FalseKnightRuntime,
        spec: &ActorSpec,
        hits: &dyn Fn([i32; 4]) -> bool,
        damage: u16,
    ) -> (bool, Hit) {
        if boss.controller.head_exposed() {
            // `Opened` drops the Head hitbox out of its parked position; the
            // armour around it is invincible for as long as the window lasts.
            if !hits(boss.head_box(self.x, self.y)) {
                return (false, Hit::Ignored);
            }
            let hit = boss.head.hit(FALSE_KNIGHT_HEAD, damage);
            let actions = if boss.head.dead {
                // `Health Check`: SetHP 40 then STUN END, so the Head survives
                // to be exposed again. Three of these are the whole fight.
                boss.head = ActorHealth::new(FALSE_KNIGHT_HEAD);
                boss.controller.head_reached_zero()
            } else if hit == Hit::Damaged {
                boss.controller.head_hit()
            } else {
                return (true, hit);
            };
            self.apply_false_knight(boss, actions);
            return (true, Hit::Damaged);
        }
        if !hits(self.bounds(spec)) {
            return (false, Hit::Ignored);
        }
        if boss.controller.invincible() {
            return (true, Hit::Blocked);
        }
        let hit = self.health.hit(spec.health, damage);
        if !self.health.dead {
            return (true, hit);
        }
        // `Check Health`: ZERO HP sends STUN and SetHP 65, so the body never
        // dies. Reaching zero is what staggers it, which is the only way in.
        self.health = ActorHealth::new(spec.health);
        let actions = boss.controller.body_reached_zero();
        // `Check Health` is refused while the boss is invincible or still
        // dropping, so the counter follows what the controller did rather than
        // what the nail asked for: an empty list is a stagger that did not
        // happen and the body is back at 65 either way.
        if !actions.is_empty() {
            unsafe { HK_FK_STAGGERS = HK_FK_STAGGERS.saturating_add(1) }
        }
        self.apply_false_knight(boss, actions);
        (true, Hit::Damaged)
    }
    // Actors and corpses share the materialized terrain of their owning view;
    // the copy is rebuilt only when that view or the exclusion epoch changes.
    #[inline(never)]
    fn advance_in_view(
        &mut self,
        spec: &ActorSpec,
        state: &State,
        active: &Region,
        active_room: &Room,
        target: &Region,
        target_room: &Room,
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        let count = target_room.counts[5];
        let (edges, slot) = actor_edges(state, active, active_room, target, target_room);
        unsafe {
            ACTOR_SLOT = slot;
        }
        // The light tier's RayCast2d reads the room's edges as a slice (dev builds' trees, `walker_trees::terrain`).
        #[cfg(feature = "dev-ram-8m")]
        walker_trees::set_terrain(edges);
        // SAFETY: single-threaded; the compact tier's RayCast2d reads it in this actor's step (`fsm_terrain`).
        unsafe { FSM_TERRAIN = (edges.as_ptr(), edges.len()) }
        self.advance_body(spec, active_room, count, terrain(edges), context, emit);
        unsafe {
            ACTOR_SLOT = NO_SLOT;
        }
    }
    fn advance_body(
        &mut self,
        spec: &ActorSpec,
        room: &Room,
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        if self.health.dead {
            // On its first tick the corpse is pushed out of any terrain it was made inside,
            // away from where the enemy's body stood (`Corpse::depenetrate`).
            let fresh = spec.corpse.is_some_and(|cs| self.corpse.is_some_and(|c| c.fresh(*cs)));
            let free = if fresh {
                let body = self.local_bounds(spec);
                [self.x + (body[0] + body[2]) / 2, self.y + (body[1] + body[3]) / 2]
            } else {
                [0, 0]
            };
            if let (Some(corpse), Some(corpse_spec)) = (&mut self.corpse, spec.corpse) {
                if let Runtime::FsmActor(f) = &mut self.runtime {
                    if f.dying && is_gulka(f.family)
                        && gulka_acid(self.scene, corpse, &mut f.fixed_acc, f.vel, f.art_rotation) {
                        return;
                    }
                }
                if fresh {
                    corpse.depenetrate(*corpse_spec, free, count, &edge);
                }
                let flying = corpse.phase == hk_sim::CorpsePhase::Air;
                let prior = corpse.bounce_stamp();
                let gulka = matches!(&self.runtime, Runtime::FsmActor(f) if is_gulka(f.family));
                // sharedassets140:160 ObjectBounce.speedThreshold = 0.1.
                corpse.tick_with_threshold(*corpse_spec, count, &edge, if gulka { 6_554 } else { ONE });
                if gulka && prior != corpse.bounce_stamp() {
                    gulka_bounce(corpse);
                }
                let (phase, vx) = (corpse.phase, corpse.vx);
                if let Some(turn) = self.corpse_turn() {
                    turn.step(phase, vx);
                }
                let Some(corpse) = &self.corpse else { return };
                // `Corpse.Smash`: a breaker corpse bursts the moment it lands (`Corpse::tick`), with its
                // `splatAudioClipTable` and blood. One that fell out of the world just goes.
                if flying && corpse_spec.breaker && corpse.phase != hk_sim::CorpsePhase::Air && corpse.y >= -10 * ONE {
                    let hatcher = matches!(self.runtime, Runtime::Hatcher(_));
                    crate::scene_sfx::corpse_smash([corpse.x, corpse.y]);
                    crate::hit_fx::smash([corpse.x, corpse.y], hatcher);
                    if hatcher {
                        // `CorpseHatcher.Smash` frees two of the cage where it fell.
                        for _ in 0..2 {
                            emit(RunnerEvent {
                                scene: self.scene,
                                source_id: self.source_id,
                                position: [corpse.x, corpse.y],
                                facing: corpse.facing,
                                kind: RunnerEventKind::Release { velocity: [0; 2] },
                            });
                        }
                    }
                }
                // A held corpse's second clip is its `Burst`, which frees the shiny `Corpse Egg Sac`'s
                // `Init` parked on it (game/src/pickups.rs `release`; the table says who holds one).
                if flying && corpse_spec.hold_ticks != 0 && corpse.phase != hk_sim::CorpsePhase::Air {
                    crate::pickups::release(self.source_id);
                }
            }
            // `End Wait` runs after the boss's death event, so the arena has to
            // keep counting for the two seconds the source waits before BG OPEN.
            if let Some(mut boss) = self.false_knight() {
                let actions = boss.arena.tick();
                self.apply_battle_scene(actions);
                self.seat_false_knight(boss);
            }
            // The corpse runs its own FSM and the arena its 10.5 s after it.
            if let Some(mut boss) = self.mawlek() {
                self.advance_mawlek_corpse(&mut boss, count, &edge, emit);
                self.seat_mawlek(boss);
            }
            // Gruz Mother's corpse, then its burster; the arena counts the
            // reserve flies down behind them.
            if let Some(mut boss) = self.gruz() {
                self.advance_gruz_dead(&mut boss, count, &edge, emit);
                self.seat_gruz(boss);
            }
            if self.fsm_ready() {
                self.advance_fsm_dead();
            }
            // A Moss Knight's own arena counts its death and opens the gates after it.
            let scene = self.scene;
            if let Runtime::MossKnight(k) = &mut self.runtime {
                if crate::modules::require(crate::modules::MOSS_KNIGHT) {
                    moss_knight::dead_tick(scene, k);
                }
            }
            // The Vengefly King's corpse, its summons still descending and Zote.
            if self.vengefly_king().is_some() {
                vengefly_king::dead_tick(self, count, &edge, emit);
            }
            // The Massive Moss Charger's corpse and its Nibblers.
            if self.mega_moss_charger().is_some() && crate::modules::require(crate::modules::MEGA_MOSS_CORPSE) {
                mega_moss_corpse::dead_tick(self, count, &edge, context);
            }
        } else {
            self.advance(spec, room, count, edge, context, emit);
        }
    }
    fn advance(
        &mut self,
        spec: &ActorSpec,
        room: &Room,
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        if self.spawn_state == SpawnState::Blocked {
            return;
        }
        if let Some(mut climber) = self.climber() {
            // Kinematic: no gravity solve, no spawn resolution; the source
            // attachment ray places the body on its surface.
            self.spawn_state = SpawnState::Ready;
            self.advance_climber(&mut climber, count, &edge);
            self.runtime = Runtime::Climber(climber);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut fly) = self.vengefly() {
            self.spawn_state = SpawnState::Ready;
            self.advance_vengefly(&mut fly, spec, count, &edge, context);
            self.runtime = Runtime::Vengefly(fly);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if self.fsm_ready() {
            // A family under gravity resolves its spawn against the terrain on its first step (`advance_fsm_actor`).
            if !matches!(&self.runtime, Runtime::FsmActor(f) if hk_sim::fsm_actor::gravity(f.family)) {
                self.spawn_state = SpawnState::Ready;
            }
            self.advance_fsm_actor(spec, context, count, &edge, emit);
            return;
        }
        if let Some(mut fly) = self.gruzzer() {
            self.spawn_state = SpawnState::Ready;
            self.advance_gruzzer(&mut fly, spec, count, &edge, context);
            self.runtime = Runtime::Gruzzer(fly);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut fly) = self.acid_flyer() {
            self.spawn_state = SpawnState::Ready;
            self.advance_acid_flyer(&mut fly, context);
            self.runtime = Runtime::AcidFlyer(fly);
            return;
        }
        if let Some(mut m) = self.moss_walker() {
            self.advance_moss_walker(&mut m, spec, count, &edge, context);
            self.runtime = Runtime::MossWalker(m);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if self.fat_fly().is_some() {
            self.spawn_state = SpawnState::Ready;
            self.advance_fat_fly(spec, count, &edge, context, emit);
            return;
        }
        if self.moss_charger().is_some() {
            self.spawn_state = SpawnState::Ready;
            self.advance_moss_charger(spec, count, &edge, context);
            return;
        }
        if let Some(mut m) = self.mosquito() {
            self.spawn_state = SpawnState::Ready;
            self.advance_mosquito(&mut m, spec, count, &edge, context);
            self.runtime = Runtime::Mosquito(m);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut roller) = self.baldur() {
            self.advance_baldur(&mut roller, spec, count, &edge, context);
            self.runtime = Runtime::Baldur(roller);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut aspid) = self.aspid() {
            self.spawn_state = SpawnState::Ready;
            self.advance_aspid(&mut aspid, spec, count, &edge, context, emit);
            self.runtime = Runtime::Aspid(aspid);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut hatcher) = self.hatcher() {
            self.spawn_state = SpawnState::Ready;
            self.advance_hatcher(&mut hatcher, spec, count, &edge, context, emit);
            self.runtime = Runtime::Hatcher(hatcher);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut baby) = self.baby() {
            self.spawn_state = SpawnState::Ready;
            self.advance_baby(&mut baby, spec, count, &edge, context);
            self.runtime = Runtime::HatcherBaby(baby);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if self.vengefly_king().is_some() {
            vengefly_king::advance(self, spec, count, &edge, context, emit);
            return;
        }
        if self.mega_moss_charger().is_some() {
            self.spawn_state = SpawnState::Ready;
            mega_moss_charger::advance(self, count, &edge, context);
            return;
        }
        if let Some(mut boss) = self.gruz() {
            self.advance_gruz(&mut boss, spec, count, &edge, context, emit);
            self.seat_gruz(boss);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut boss) = self.mawlek() {
            self.advance_mawlek(&mut boss, spec, count, &edge, context, emit);
            self.seat_mawlek(boss);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut boss) = self.false_knight() {
            self.advance_false_knight(&mut boss, spec, count, &edge, context, emit);
            self.seat_false_knight(boss);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut blocker) = self.blocker() {
            // Also bodiless: the Blocker has no Rigidbody2D and no Recoil, so
            // it keeps its authored transform for its whole life and never
            // reaches the terrain solver below.
            self.spawn_state = SpawnState::Ready;
            self.advance_blocker(&mut blocker, spec, room, context, emit);
            self.runtime = Runtime::Blocker(blocker);
            return;
        }
        if let Some(mut bird) = self.pigeon() {
            // Bodiless for a different reason from the Blocker's: the Pigeon
            // has a Rigidbody2D, but its only collider is a trigger, so the
            // source body never touches terrain either and there is nothing
            // here for the solver to do.
            self.spawn_state = SpawnState::Ready;
            self.advance_pigeon(&mut bird, count, &edge, context);
            self.runtime = Runtime::Pigeon(bird);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(mut sighted) = self.hornet_encounter() {
            // GP1 and GP2 have no collider at all and GP3's body is solved in `advance` from
            // her jump on; none of them reaches the shared solver below.
            self.spawn_state = SpawnState::Ready;
            hornet_encounter::advance(self, &mut sighted, spec, count, &edge, context);
            self.runtime = Runtime::HornetEncounter(sighted);
            assert!(
                self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
                "enemy left validated Q16 scene bounds"
            );
            return;
        }
        if let Some(animation_tick) = self.immobile() {
            // No Rigidbody2D, so the source object cannot be pushed out of
            // terrain or fall: it keeps its authored transform and loops.
            self.spawn_state = SpawnState::Ready;
            // The Egg Sac (the one static actor) throbs: `mossy_vagabonds_infected_throb`, volume 0.75, pitch 1.53.
            crate::scene_sfx::loop_near(crate::scene_sfx::MOSSY_VAGABONDS_INFECTED_THROB, [self.x, self.y], 3072, 6267);
            self.runtime = Runtime::Static {
                animation_tick: animation_tick.saturating_add(1),
            };
            return;
        }
        let b = self.local_bounds(spec);
        let offset = b[0] + (b[2] - b[0]) / 2;
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        // Installed Physics2DSettings: gravity.y=-60, max translation speed=100;
        // supported Crawler Rigidbody2D: gravityScale=1, linearDamping=0.
        // runner-crossroads70/enemy-trace.csv: first Runner settles y=2.45249987.
        // crossroads68/landing/room.hk edge118 is floor y=1 at x37..49;
        // body bottom=-1.4375 gives .015 separation (Q16 983). Preserve that
        // grounded clearance in the bounded solver; contact/Sweep/draw bounds
        // remain the source box. Otherwise its lowest horizontal Sweep lies
        // exactly on Terrain and the segment model invents a perpetual wall.
        //
        // The Zombie Shield carries the same `Walker` and is read by the same
        // Sweep model, so it takes the same clearance. The original placement
        // survey also measures this contact offset on the falling Crawlers and
        // Husk Guard: it belongs to the Rigidbody floor contact, not a family.
        let foot_skin = 983;
        let gravity = if let ActorController::Runner { params, .. } = spec.controller {
            params.gravity
        } else if self.moss_knight().is_some_and(|k| k.controller.dormant()) {
            // `Sleep` sets the body kinematic; `Wake` makes it dynamic again.
            0
        } else {
            60 * ONE
        };
        let mut p = Params {
            gravity,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1] - foot_skin,
            top: b[3],
            ..Params::ZERO
        };
        if self.spawn_state == SpawnState::Pending {
            // The source Rigidbody2D may begin slightly inside Terrain. Resolve
            // once when its collision apron is resident, never on grid swaps or
            // later jump/recoil motion. Unsupported overlapping geometry leaves
            // this actor suspended until a scene reset, without retrying per tick.
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, &edge) {
                self.spawn_state = SpawnState::Blocked;
                return;
            }
            self.x = body.x - offset;
            self.y = body.y;
            self.spawn_state = SpawnState::Ready;
        }
        let vx = if let Some(mut runner) = self.runner() {
            runner.animation_tick = runner.animation_tick.saturating_add(1);
            let senses = self.runner_senses(&runner, spec, room, context, count, &edge);
            #[cfg(feature = "dev-ram-8m")]
            let tree = runner.tree.is_some();
            #[cfg(not(feature = "dev-ram-8m"))]
            let tree = false;
            let actions = if tree {
                self.step_walker_tree(&mut runner, senses, spec, count, &edge)
            } else {
                runner.controller.step(senses, |w, e| RunnerRuntime::choose(&mut runner.rng, w, e))
            };
            self.apply_runner_actions(&mut runner, actions, emit);
            self.runner_grains(&runner);
            let vx = runner.vx;
            self.runtime = Runtime::Runner(runner);
            vx
        } else if let Some(mut shield) = self.zombie_shield() {
            self.advance_zombie_shield(&mut shield, spec, room, count, &edge, context, emit)
        } else if self.moss_knight().is_some() {
            moss_knight::advance(self, spec, count, &edge, context, emit)
        } else if let Some(mut guard) = self.husk_guard() {
            self.advance_husk_guard(&mut guard, spec, room, count, &edge, context, emit)
        } else {
            let senses =
                hk_sim::walker_senses(self.bounds(spec), self.walk.direction, count, &edge);
            if let Runtime::Crawler(mut crawler)=self.runtime {
                if fsm3_ready(crate::modules::CRAWLER, crate::modules::FSM3_CRAWLER3) {
                    self.advance_crawler_fsm(&mut crawler,spec,senses)
                } else { 0 }
            } else { self.walk.tick(spec.walk, senses.0, senses.1, senses.2) }
        };
        // A completed source turn can mirror the asymmetric collider offset.
        let b = self.local_bounds(spec);
        let offset = b[0] + (b[2] - b[0]) / 2;
        body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        p.half_width = (b[2] - b[0]) / 2;
        p.bottom = b[1] - foot_skin;
        p.top = b[3];
        p.speed = vx.abs();
        body.step_near(p, vx.signum(), false, count, &edge, edge_columns());
        self.vy = body.vy;
        self.grounded = body.grounded;
        let fixed = matches!(spec.controller, ActorController::Crawler { .. });
        let crawler_fixed = if fixed {
            self.recoil_fixed_accumulator += 50;
            if self.recoil_fixed_accumulator >= 60 {
                self.recoil_fixed_accumulator -= 60;
                true
            } else { false }
        } else { true };
        if crawler_fixed {
            // Recoil.UpdatePhysics sweeps a separate transform displacement;
            // it does not replace the walking rigidbody velocity. Reuse the
            // bounded terrain solver for that displacement, preserving gravity.
            // The terrain integrator divides velocity by 60. A 20 ms source
            // displacement therefore supplies 6/5 of the unchanged velocity.
            recoil_step!(self, body, p, count, &edge, vertical, no_gravity, scaled(fixed));
        }
        self.x = body.x - offset;
        self.y = body.y;
        assert!(
            self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE,
            "enemy left validated Q16 scene bounds"
        );
    }
    #[inline(never)]
    fn advance_crawler_fsm(&mut self,crawler:&mut hk_sim::crawler_fsm::Crawler,spec:&ActorSpec,senses:(bool,bool,bool))->i32{
        // Its AudioSource loops `crawler` from the start of the scene.
        crate::scene_sfx::loop_near(crate::scene_sfx::CRAWLER, [self.x, self.y], 4096, 4096);
        // The Wait timers that run on real time count the simulation's own ticks, the ones a hit stop holds
        // included. The VBlank counter stands still over the ticks one long frame runs together, so on it a
        // timer ended early or late by up to a frame.
        #[cfg(not(test))]
        let real_ticks=crawler.elapsed_real_ticks(unsafe { crate::input::CONSUMED });
        #[cfg(test)]
        let real_ticks=1;
        let mut env=hk_sim::fsm3::Env::new();
        env.walk=self.walk;env.walk_params=spec.walk;env.senses=senses;env.pos=[self.x,self.y,0];
        env.dt_real=real_ticks as i32*65536;
        crawler.step(&mut env);
        self.walk=env.walk;self.x=env.pos[0];self.y=env.pos[1];
        self.runtime=Runtime::Crawler(*crawler);env.velocity
    }
    // The Husk Warrior's and the Husk Guard's ticks, each its own function so
    // the husks can stream as a code module. Return the walking speed.
    #[inline(never)]
    fn advance_zombie_shield(
        &mut self,
        shield: &mut ZombieShieldRuntime,
        spec: &ActorSpec,
        room: &Room,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) -> i32 {
        shield.animation_tick = shield.animation_tick.saturating_add(1);
        let senses = self.shield_senses(shield, spec, room, context, count, edge);
        let was = shield.controller.clip();
        let actions = shield
            .controller
            .tick(senses, |e| ZombieShieldRuntime::counter(&mut shield.rng, e));
        for action in actions.iter() {
            // The Walker shares the Runner's zombie_five_footstep loop.
            // The shield and lunge actions have their own one-shots.
            use hk_sim::zombie_shield::Action;
            match action {
                Action::Play(a) => {
                    use hk_sim::zombie_shield::Clip;
                    shield.animation_tick = 0;
                    use crate::scene_sfx as sfx;
                    let at = [self.x, self.y];
                    // Shield and lunge sounds each draw a pitch from 0.9 to 1.1.
                    if a.clip == Clip::ShieldFront || a.clip == Clip::ShieldTop {
                        // Shield Start and its chosen aim state each have a
                        // zero-delay one-shot. Only aim repeats on a turn.
                        if !matches!(was, Clip::ShieldFront | Clip::ShieldTop) {
                            sfx::play_at_pitch(sfx::ZOMBIE_SHIELD_RAISE, at, 3686, 4506);
                        }
                        sfx::play_at_pitch(sfx::ZOMBIE_SHIELD_MOVE, at, 3686, 4506);
                    }
                    if a.clip == Clip::A1Lunge || a.clip == Clip::A3Lunge1 || a.clip == Clip::A3Lunge2 || a.clip == Clip::A3Lunge3 {
                        sfx::warrior_sword(at);
                        crate::hit_fx::throw(&grains::SHIELD_KICK, [self.x, self.y], -shield.controller.facing(), 0);
                    }
                }
                Action::AudioPlay => self.emit_runner(RunnerEventKind::AudioPlay, emit),
                Action::AudioStop => self.emit_runner(RunnerEventKind::AudioStop, emit),
                Action::Velocity(_) => {}
            }
        }
        self.walk.direction = shield.controller.facing();
        let vx = shield.controller.velocity_x();
        self.runtime = Runtime::ZombieShield(*shield);
        vx
    }
    #[inline(never)]
    fn advance_husk_guard(
        &mut self,
        guard: &mut HuskGuardRuntime,
        spec: &ActorSpec,
        room: &Room,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) -> i32 {
        use hk_sim::husk_guard::{self as g, Action};
        guard.animation_tick = guard.animation_tick.saturating_add(1);
        guard.swipe_left = guard.swipe_left.saturating_sub(1);
        let pos = [self.x, self.y];
        let facing = guard.controller.facing();
        let world = |b| g::facing_box(b, facing, pos);
        let in_alert_range = overlap(world(g::ALERT), context.hero_body);
        let can_see_hero = in_alert_range
            && hk_sim::runner_senses::line_of_sight(pos, context.hero, true, count, edge)
                .unwrap_or(false);
        let senses = g::Senses {
            position: pos,
            hero: context.hero,
            can_see_hero,
            in_alert_range,
            in_attack_range: overlap(world(g::ATTACK), context.hero_body),
            in_dormant_range: guard.controller.phase() == g::Phase::Dormant
                && overlap(world(g::DORMANT_ATTACK), context.hero_body),
            hero_above: overlap(world(g::OVERHEAD), context.hero_body),
            completed: guard.completed(spec, room),
        };
        let actions = guard.controller.tick(senses);
        let ActorController::HuskGuard {
            spurt_clip,
            slam_clip,
            ..
        } = spec.controller
        else {
            panic!("Husk Guard runtime with other metadata")
        };
        for action in actions.iter() {
            match action {
                Action::Play(animation) => {
                    guard.animation_tick = 0;
                    husk_guard_sound(animation.clip);
                    if animation.clip == g::Clip::StompLand {
                        crate::hit_fx::throw(&grains::GUARD_STOMP_DUST, pos, facing, 0);
                        crate::hit_fx::throw(&grains::GUARD_STOMP_ROCKS, pos, facing, 0);
                    }
                }
                Action::Swipe => guard.swipe_left = g::SWIPE_TICKS,
                Action::Slam(p) => {
                    // `Impact`: the club lands (the stomp's slam is `Land`'s own).
                    if guard.controller.clip() == g::Clip::Attack {
                        husk_guard_heard(HG_CLUB);
                        crate::scene_sfx::play(crate::scene_sfx::ZOMBIE_GUARD_CLUB);
                        crate::hit_fx::throw(&grains::GUARD_CLUB_DUST, pos, facing, 0);
                        crate::hit_fx::throw(&grains::GUARD_CLUB_ROCKS, pos, facing, 0);
                    }
                    emit(RunnerEvent {
                        scene: self.scene,
                        source_id: self.source_id,
                        position: p,
                        facing,
                        kind: RunnerEventKind::Effect { clip: slam_clip },
                    });
                }
                Action::Shockwaves(p) => {
                    for dir in [1, -1] {
                        emit(RunnerEvent {
                            scene: self.scene,
                            source_id: self.source_id,
                            position: p,
                            facing: dir,
                            kind: RunnerEventKind::GuardWave { spurt_clip },
                        });
                    }
                }
            }
        }
        // `Run`'s AudioSource loops `zombie_guard_footstep` (min 39, max 50 from the camera); it keeps going until the next state stops it.
        if guard.controller.clip() == g::Clip::Run {
            // level58:5221 and level78:1299 set RumblingSmall only in Run.
            crate::camera::rumble_small();
            let level = hk_sim::fixed::source_rolloff(
                self.x - context.camera[0],
                self.y - context.camera[1],
                39,
                50,
            );
            crate::scene_sfx::loop_offer(crate::scene_sfx::ZOMBIE_GUARD_RUN_LOOP, level, 4096);
            husk_guard_heard(HG_RUN);
            guard.run_loop = true;
            crate::hit_fx::stream(&grains::GUARD_RUN, pos, facing, 0);
        } else {
            guard.run_loop = false;
        }
        self.walk.direction = facing;
        let vx = guard.controller.velocity_x();
        self.walk.direction = guard.controller.facing();
        self.runtime = Runtime::HuskGuard(*guard);
        vx
    }
    // The compact tier's adapter functions below stream as the `actor_fsm` module (code_modules.py); each is its own
    // function so resident code holds one call per site.
    /// A new compact-tier actor: the tree spawned running, its first clip playing (or, for a family whose tree turns its
    /// object, seated at its placement's rotation to start on its first step).
    #[inline(never)]
    fn spawn_fsm_actor(family: u8, seed: u32, placement: &hk_sim::ActorPlacement, vary: [i32; 2]) -> Runtime {
        let (state, rotation) = (placement.state, placement.rotation_q16);
        // The tree's memory is this placement's slice of the room's state block; without the block the object stays a still prop.
        let Some(block) = crate::modules::fsm_state_block() else {
            return Runtime::Static { animation_tick: 0 };
        };
        // SAFETY: the cook sized the block for every placement's slice; `state` is this one's offset.
        let mem = unsafe { block.add(state as usize) }.cast();
        let (clip, animation_tick) = hk_sim::fsm_actor::rest(family);
        // A tree that turns or moves its object reads the hero or its own position on entry: it starts on the first step.
        if hk_sim::fsm_actor::turns(family) || hk_sim::fsm_actor::moves(family) {
            // SAFETY: the cook gave every placement of the scene its own word-aligned slice of the block, sized for its family.
            let fsm = unsafe { hk_sim::fsm_actor::FsmActor::seat(family, mem, rotation) };
            return Runtime::FsmActor(FsmRuntime {
                fsm,
                animation_tick,
                clip,
                family,
                dying: false,
                started: false,
                seed,
                invincible: 0,
                vel: [0; 2],
                // Placement direction -1 draws the authored art, +1 mirrors it.
                scale_x: -placement.initial_direction * ONE,
                fixed_acc: 0,
                contacts: 0,
                contacts_enter: 0,
                art_rotation: 0,
                switched: 0,
                gravity_scale: hk_sim::fsm_actor::gravity_scale(family),
                recoil_speed: -1,
                attack_direction: 0,
                looping: hk_sim::fsm_actor::voice_loop(family).is_some_and(|(_, awake)| awake),
            });
        }
        // SAFETY: as above.
        let (fsm, out) = unsafe {
            hk_sim::fsm_actor::FsmActor::new(family, seed, mem, rotation, hk_sim::fsm_actor::Senses::trigger(false), &vary)
        };
        let (clip, animation_tick) = out.play.unwrap_or((clip, animation_tick));
        let invincible = fsm.invincible().map_or(0, |on| 1 + u8::from(on));
        let mut f = FsmRuntime {
            fsm,
            animation_tick,
            clip,
            family,
            dying: false,
            started: true,
            seed,
            invincible,
            vel: [0; 2],
            scale_x: ONE,
            fixed_acc: 0,
            contacts: 0,
            contacts_enter: 0,
            art_rotation: 0,
            switched: 0,
            gravity_scale: hk_sim::fsm_actor::gravity_scale(family),
            recoil_speed: -1,
            attack_direction: 0,
            looping: hk_sim::fsm_actor::voice_loop(family).is_some_and(|(_, awake)| awake),
        };
        f.apply(&out);
        Runtime::FsmActor(f)
    }
    /// One 60 Hz step of a compact-tier family: whether the hero's body is in the trigger box (the actor's own frame,
    /// turned by the placement's quarter), then the trees; an object they make (CreateObject, FireAtTarget) goes to the
    /// shot pool through `emit`.
    #[inline(never)]
    fn advance_fsm_actor(
        &mut self,
        spec: &ActorSpec,
        context: RunnerContext,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        let ActorController::FsmActor { trigger, vary, clips, .. } = spec.controller else {
            panic!("FsmActor runtime with other metadata")
        };
        let Runtime::FsmActor(f) = &mut self.runtime else { return };
        let mirror = |b: [i32; 4], sx: i32| if sx < 0 { [-b[2], b[1], -b[0], b[3]] } else { b };
        let t = hk_sim::fsm_actor::turned(trigger, self.spawn_quarter as i32);
        let hb = context.hero_body;
        let inside = if f.family == FAMILY_PLANT_TURRET_RIGHT {
            // level141:797 detaches. Its four world corners stay fixed as
            // the Gulka rotates, and the tree separately raycasts terrain.
            hk_sim::polygon_hits_box(&hk_sim::fsm_actor::ALERT_PLANT_TURRET_RIGHT, hb)
        } else {
            hb[0] <= self.x + t[2] && hb[2] >= self.x + t[0] && hb[1] <= self.y + t[3] && hb[3] >= self.y + t[1]
        };
        let edges = fsm_terrain();
        f.animation_tick = f.animation_tick.saturating_add(1);
        // Unity's 50 Hz fixed steps inside the 60 Hz tick.
        let moves = hk_sim::fsm_actor::moves(f.family);
        let mut fixed_steps = 0;
        if moves {
            f.fixed_acc += 50;
            while f.fixed_acc >= 60 {
                f.fixed_acc -= 60;
                fixed_steps += 1;
            }
        }
        // The terrain child's trigger box (the Acid Walker's Wall Range), mirrored with the object's x scale.
        let terrain_inside = hk_sim::fsm_actor::terrain_box(f.family).is_some_and(|b| {
            let b = mirror(b, f.scale_x);
            hk_sim::fsm_actor::box_in_terrain([self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]], edges)
        });
        let senses = hk_sim::fsm_actor::Senses {
            inside,
            pos: [self.x, self.y, 0],
            hero: [context.hero[0], context.hero[1], 0],
            terrain: edges.as_ptr(),
            terrain_count: edges.len().min(u16::MAX as usize) as u16,
            trigger_frame: hk_sim::fsm_actor::triggered(f.family, f.clip, f.animation_tick),
            terrain_inside,
            vel: f.vel,
            scale_x: f.scale_x,
            fixed_steps,
            contacts: f.contacts,
            attack_direction: f.attack_direction,
            contacts_enter: f.contacts_enter,
            art_rotation: f.art_rotation,
        };
        let out = if f.started {
            f.fsm.tick(senses)
        } else {
            f.started = true;
            let rotation = f.fsm.rotation();
            // SAFETY: `seat` was given this placement's slice of the state block; the trees start in it now.
            unsafe { f.fsm.start(f.seed, rotation, senses, &vary) }
        };
        if let Some((clip, from)) = out.play {
            f.clip = clip;
            f.animation_tick = from;
            // SAFETY: single-threaded; a probe the walks read.
            unsafe { HK_FSM_ACTOR_PLAY = u32::from(f.family) << 8 | u32::from(clip) }
        }
        f.invincible = f.fsm.invincible().map_or(0, |on| 1 + u8::from(on));
        f.apply(&out);
        f.sound(&out, [self.x, self.y]);
        let (at, quarter) = ([self.x, self.y], self.spawn_quarter as i32);
        if (f.family, f.clip) == (FAMILY_PLANT_TRAP, CLIP_SNAP_READY) {
            crate::hit_fx::stream(&grains::TRAP_READY, at, 1, quarter);
        } else if matches!(f.family, FAMILY_PLANT_TURRET | FAMILY_PLANT_TURRET_RIGHT) && out.play.map(|p| p.0) == Some(CLIP_TURRET_WAKE) {
            crate::hit_fx::throw(&grains::TURRET_BURST, at, 1, quarter);
        } else if (f.family, f.clip) == (FAMILY_GRASS_HOPPER, CLIP_HOPPER_JUMP) {
            crate::hit_fx::stream(&grains::HOPPER_TRAIL, at, 1, 0);
        }
        // A body its tree made kinematic (SetIsKinematic2d) moves as a kinematic one, without gravity or terrain.
        let gravity = hk_sim::fsm_actor::gravity(f.family) && f.switched & FSM_KINEMATIC == 0;
        let gravity_scale = f.gravity_scale;
        if moves && !gravity {
            // A kinematic body: the velocity the tree left moves it each fixed step; nothing stops it (no terrain contact).
            (f.vel, f.scale_x) = (out.vel, out.scale_x);
            self.x += f.vel[0] / 50 * i32::from(fixed_steps);
            self.y += f.vel[1] / 50 * i32::from(fixed_steps);
        } else if moves {
            let fed_vy = f.vel[1];
            (f.vel, f.scale_x) = (out.vel, out.scale_x);
            let vx = f.vel[0];
            // A dynamic body under gravity (Rigidbody2D gravity scale 1, rotation frozen): the shared terrain solver
            // with the tree's horizontal speed, as the walking enemies' body (`advance`), on the family's body box.
            // The body box is the frame's whatever the trees did to the collider: the terrain solver stands in for the
            // Rigidbody2D, which the hero's nail never sees.
            let b = self.fsm_frame_bounds(spec);
            let offset = b[0] + (b[2] - b[0]) / 2;
            let foot_skin = 983;
            let p = Params {
                // Rigidbody2D gravity scaled by the tree's gravityScale (1 unless SetGravity2dScale wrote one).
                gravity: psx_math::int32::mul_shr_i32(60 * ONE, gravity_scale, 16),
                fall: 100 * ONE,
                half_width: (b[2] - b[0]) / 2,
                bottom: b[1] - foot_skin,
                top: b[3],
                speed: vx.abs(),
                ..Params::ZERO
            };
            let mut body = Player::spawn(self.x + offset, self.y);
            // A vertical speed the tree wrote this tick (the Prayer Slug's bump hop) replaces the body's; otherwise the tree
            // hands back the one it was given.
            body.vy = if out.vel[1] != fed_vy { out.vel[1] } else { self.vy };
            body.grounded = self.grounded && body.vy <= 0;
            if self.spawn_state == SpawnState::Pending {
                if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                    self.spawn_state = SpawnState::Blocked;
                    return;
                }
                self.spawn_state = SpawnState::Ready;
            }
            let before = body.x;
            let rising = body.vy > 0;
            body.step_near(p, vx.signum(), false, count, edge, edge_columns());
            // CheckCollisionSide: a horizontal move the terrain cut short touched the wall on that side (right 2, left 8); a
            // body standing on a floor touches down (4), and a rise a ceiling stopped touched up (1).
            let want = vx.signum() * (vx.abs() / 60);
            let mut contacts = if want != 0 && body.x - before != want { if want > 0 { 2 } else { 8 } } else { 0 };
            if body.grounded {
                contacts |= 4;
            } else if rising && body.vy == 0 {
                // A rise that stopped is a roof only when an edge lies along the box's top (an apex can also read zero).
                let (top, hw) = (body.y + p.top, p.half_width);
                let roof = (0..count).any(|i| {
                    let [x0, y0, x1, y1] = edge(i);
                    if x0 == x1 || body.x + hw <= x0.min(x1) || body.x - hw >= x0.max(x1) {
                        return false;
                    }
                    let x = body.x.clamp(x0.min(x1), x0.max(x1));
                    let h = if y0 == y1 { y0 } else { y0 + hk_sim::fixed::mul_div_i32(x - x0, y1 - y0, x1 - x0) };
                    (h - top).abs() <= ONE / 32
                });
                if roof {
                    contacts |= 1;
                }
            }
            self.vy = body.vy;
            self.grounded = body.grounded;
            self.x = body.x - offset;
            self.y = body.y;
            if let Runtime::FsmActor(f) = &mut self.runtime {
                f.vel[1] = body.vy;
                f.contacts_enter = contacts & !f.contacts;
                f.contacts = contacts;
                // SAFETY: single-threaded; a probe the walks read.
                if f.contacts_enter != 0 {
                    unsafe { HK_FSM_ACTOR_CONTACTS = HK_FSM_ACTOR_CONTACTS.wrapping_add(1) }
                }
            }
            assert!(self.x.abs() < 512 * ONE && self.y.abs() < 512 * ONE, "enemy left validated Q16 scene bounds");
        }
        let Runtime::FsmActor(f) = &mut self.runtime else { return };
        // A family with no shot art (255) makes nothing the pool can draw.
        if out.spawn.count != 0 && hk_sim::fsm_actor::shot_slot(f.family) != 255 {
            let s = out.spawn;
            // The action's position: an offset from the spawn point, or the world position when it named none.
            let at = if s.how & hk_sim::fsm3::SPAWN_NO_POINT != 0 {
                s.place
            } else {
                let p = hk_sim::fsm_actor::point_at(f.family, s.point, [self.x, self.y], f.fsm.rotation());
                [p[0] + s.place[0], p[1] + s.place[1]]
            };
            // FireAtTarget: from where the object is made toward the target (the hero) plus its offset, at its speed. An
            // unfired object would stand still; no admitted family makes one.
            let velocity = if s.target == hk_format::fsm3::ENT_HERO {
                let deg = hk_sim::fsm3::atan2_deg(context.hero[1] + s.offset[1] - at[1], context.hero[0] + s.offset[0] - at[0]);
                hk_sim::fsm3::turn([s.speed, 0], deg)
            } else {
                [0, 0]
            };
            let shot_clip = clips[hk_sim::fsm_actor::shot_slot(f.family) as usize];
            crate::fx::spit_flash(self.scene, [self.x, self.y], f.fsm.rotation());
            // SAFETY: as above.
            unsafe { HK_FSM_ACTOR_SHOTS = HK_FSM_ACTOR_SHOTS.wrapping_add(1) }
            emit(RunnerEvent {
                scene: self.scene,
                source_id: self.source_id,
                position: [self.x, self.y],
                facing: -1,
                kind: RunnerEventKind::Fire {
                    velocity,
                    offset: [at[0] - self.x, at[1] - self.y],
                    goop: false,
                    shot_clip,
                    impact_clip: SPIKE_BALL,
                },
            });
        }
    }
    /// The turn of a corpse its `SpinSelfSimple` spins, in the animation clock its dead flyer has no more use for.
    #[inline(never)]
    fn corpse_turn(&mut self) -> Option<CorpseTurn<'_>> {
        match &mut self.runtime {
            Runtime::Gruzzer(f) => Some(CorpseTurn { state: &mut f.animation_tick, kick: 402, rolls: false }),
            Runtime::FatFly(f) => Some(CorpseTurn { state: &mut f.animation_tick, kick: 290, rolls: true }),
            _ => None,
        }
    }
    /// Its angle in Q16 degrees.
    fn corpse_angle(&self) -> i32 {
        match &self.runtime {
            Runtime::Gruzzer(GruzzerRuntime { animation_tick, .. }) | Runtime::FatFly(FatFlyRuntime { animation_tick, .. }) => {
                (animation_tick & 0xFFFF) as i32 * 360
            }
            _ => 0,
        }
    }
    /// A killed compact-tier object keeps its own death clock even if
    /// its corpse is still travelling through the room.
    #[inline(never)]
    fn advance_fsm_dead(&mut self) {
        let Runtime::FsmActor(f) = &mut self.runtime else { return };
        if f.dying {
            f.animation_tick = f.animation_tick.saturating_add(1);
        } else if let Some(clip) = hk_sim::fsm_actor::death(f.family) {
            f.dying = true;
            f.clip = clip;
            f.animation_tick = 0;
        }
        if f.dying && is_gulka(f.family) {
            if let Some(body) = &self.corpse {
                f.art_rotation = gulka_air_turn(f.art_rotation, f.animation_tick, body.phase);
                if f.animation_tick < 120 {
                    fsm_corpse_spurt(self.scene, f.art_rotation, f.seed, f.animation_tick + 1, body, &mut f.vel);
                }
            }
        }
    }
    /// tk2d puts the playing frame's collider on the object: none while the trap rests.
    #[inline(never)]
    fn fsm_bounds(&self, spec: &ActorSpec) -> [i32; 4] {
        // A Collider2D the trees switched off is neither hit nor hits.
        if matches!(&self.runtime, Runtime::FsmActor(f) if f.switched & FSM_NO_COLLIDER != 0) {
            return NO_FRAME_BOX;
        }
        self.fsm_frame_bounds(spec)
    }
    /// The box the playing frame puts on the object, whatever its collider's switch.
    #[inline(never)]
    fn fsm_frame_bounds(&self, spec: &ActorSpec) -> [i32; 4] {
        let Runtime::FsmActor(f) = &self.runtime else { return NO_FRAME_BOX };
        if f.dying {
            return NO_FRAME_BOX;
        }
        fsm_body_bounds(
            hk_sim::fsm_actor::hurt_box(f.family, f.clip, f.animation_tick),
            spec.bounds,
            f.scale_x,
            self.spawn_quarter as i32,
        )
    }
    /// The clip and tick to draw; `None` once a killed object's death clip has played out.
    #[inline(never)]
    /// With it, the object's turn as the draw reads it (Q16 degrees): its tree's rotation, or the placement's quarter.
    /// And the facing the draw mirrors by: -1 draws the art as authored, 1 mirrors it (a negative x scale).
    fn fsm_draw(&self, spec: &ActorSpec) -> Option<(u16, u32, i32, i32)> {
        let Runtime::FsmActor(f) = &self.runtime else { return None };
        if let (Some(body), Some(profile)) = (&self.corpse, spec.corpse) {
            if !body.visible() {
                return None;
            }
            // advance_fsm_dead starts the clock on the first tick after the kill.
            let age = if f.dying { f.animation_tick.saturating_add(1) } else { 0 };
            let (clip, tick) = fsm_corpse_pose(f.family, f.seed, age, body, profile);
            let spin = if f.dying && is_gulka(f.family) { f.art_rotation } else { 0 };
            return Some((clip, tick, spin, body.facing));
        }
        if f.dying && hk_sim::fsm_actor::finished(f.family, f.clip, f.animation_tick) {
            return None;
        }
        // A MeshRenderer the trees switched off draws nothing (the object lives on).
        if f.switched & FSM_HIDDEN != 0 && !f.dying {
            return None;
        }
        // A family with no death clip is gone when it dies (its corpse is not presented).
        if self.health.dead && hk_sim::fsm_actor::death(f.family).is_none() {
            return None;
        }
        let mut turn = if hk_sim::fsm_actor::turns(f.family) { f.fsm.rotation() } else { self.spawn_quarter as i32 * 90 * ONE };
        // A sprite on a child the tree turns (the Grass Hopper's): the child's turn over the object's.
        if hk_sim::fsm_actor::turns_art(f.family) {
            turn = (turn + f.art_rotation).rem_euclid(360 * ONE);
        }
        Some((f.clip_id(spec), f.animation_tick, turn, if f.scale_x < 0 { 1 } else { -1 }))
    }
    fn vengefly_senses(
        &self,
        context: RunnerContext,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::vengefly::Senses {
        use hk_sim::runner_senses as q;
        let pos = [self.x, self.y];
        // Alert Range New: a 7.804-unit circle trigger against the hero body box.
        let hb = context.hero_body;
        let dx = pos[0].clamp(hb[0], hb[2]) - pos[0];
        let dy = pos[1].clamp(hb[1], hb[3]) - pos[1];
        const RADIUS: i32 = 511463; // 7.804 Q16
        let in_alert_range = hk_sim::fixed::within(dx, dy, RADIUS);
        let can_see_hero = match q::line_of_sight(pos, context.hero, in_alert_range, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Vengefly LOS outside validated coordinates"),
        };
        hk_sim::vengefly::Senses {
            position: pos,
            hero: context.hero,
            can_see_hero,
        }
    }
    /// One 60 Hz step of the Buzzer: FSM tick, then the gravity-free body
    /// moves by its velocity against terrain, plus any Recoil displacement.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_vengefly(
        &mut self,
        fly: &mut VengeflyRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        fly.animation_tick = fly.animation_tick.saturating_add(1);
        let senses = self.vengefly_senses(context, count, edge);
        if core::mem::take(&mut fly.alert) {
            // `Start Alert`: a summoned fly startles at once rather than idling where it appears.
            let actions = fly.controller.took_damage(senses);
            fly.apply(actions);
        }
        let actions = fly.controller.tick(senses);
        // `chaser`'s Startle plays one of three clips; its AudioSource loops `buzzer_fly` (volume 0.8) from the start.
        {
            use crate::scene_sfx as sfx;
            if actions.iter().any(|a| matches!(a, hk_sim::vengefly::Action::StartleSound)) {
                sfx::play_any_at(&[sfx::BUZZER_STARTLE_01, sfx::BUZZER_STARTLE_02, sfx::BUZZER_STARTLE_03], [self.x, self.y]);
            }
            // `Chase Start` sets the AudioSource's pitch to 1.25, `Stop` back to 1 (install read).
            let chasing = fly.controller.phase() == hk_sim::vengefly::Phase::Chase;
            sfx::loop_near(sfx::BUZZER_FLY, [self.x, self.y], 3277, if chasing { 5120 } else { 4096 });
        }
        fly.apply(actions);
        self.walk.direction = fly.controller.facing();
        let v = self.fly_body(spec, fly.controller.velocity(), count, edge);
        fly.controller.settle(v);
    }
    /// One 60 Hz step of the Moss Walker: the senses its FSM reads this tick
    /// (the wake circle and line while buried or due a hide check, the
    /// child point rays every third Walking frame, Ground Range for a turn),
    /// the FSM, then the gravity body at the velocity it last set.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_moss_walker(
        &mut self,
        m: &mut MossWalkerRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::moss_walker as mw;
        use hk_sim::runner_senses as q;
        let pos = [self.x, self.y];
        let hb = context.hero_body;
        let dx = pos[0].clamp(hb[0], hb[2]) - pos[0];
        let dy = pos[1].clamp(hb[1], hb[3]) - pos[1];
        let in_circle = hk_sim::fixed::within(dx, dy, mw::WAKE_RADIUS as i32);
        // The original trees (dev builds, the row switched on): the `Wake Range` child casts its own line to the hero and
        // the three child rays, so only the circle is sampled here.
        let step = if let Some((step, at)) = moss_walker_tree_tick(m, pos, context.hero, in_circle) {
            if let Some(at) = at {
                self.x = at[0];
                self.y = at[1];
            }
            step
        } else {
            let need = m.controller.needs();
            let mut senses = mw::Senses::default();
            if need.wake_range {
                senses.wake_range = match q::line_of_sight(pos, context.hero, in_circle, count, edge) {
                    Ok(value) => value,
                    Err(q::QueryError::ZeroLengthSight) => in_circle,
                    Err(_) => panic!("Moss Walker sight outside validated coordinates"),
                };
            }
            // The art faces left at scale +1, so the scale sign is minus the facing. A wall or roof
            // placement's rays are the floor ones under its transform: the origin takes the rotation
            // and both scales, the direction the rotation alone (`RayCast2dV2` `TransformDirection`).
            let ActorController::MossWalker { flip_y, .. } = spec.controller else {
                return;
            };
            let rotation_degrees_q16 = self.spawn_quarter as i32 * 90 * ONE;
            let ray = |origin: [i32; 2], direction: [i32; 2], length: i32| {
                climber_ray_hit(
                    hk_sim::climber::Ray {
                        position: pos,
                        rotation_degrees_q16,
                        scale_x_sign: -m.controller.facing() as i8,
                        local_origin: [origin[0], if flip_y { -origin[1] } else { origin[1] }],
                        local_direction: direction,
                        length,
                        layer_mask: 256,
                    },
                    count,
                    edge,
                )
                .is_some()
            };
            if need.walk_rays {
                senses.edge = ray(mw::EDGE_ORIGIN, [0, -ONE], mw::EDGE_LENGTH);
                senses.wall = ray(mw::WALL_ORIGIN, [-ONE, 0], mw::WALL_LENGTH);
            }
            if need.ground_ray {
                senses.ground = ray(mw::GROUND_ORIGIN, [0, -ONE], mw::GROUND_LENGTH);
            }
            m.controller.tick(senses)
        };
        let tree = m.tree();
        {
            use crate::scene_sfx as sfx;
            let pos = [self.x, self.y];
            // `Shake`: its emerge and one of three looks; `Walk Start` keys the footstep loop until `Hide`.
            if step.sound == Some(mw::Sound::Emerge) {
                if self.spawn_quarter != 0 || matches!(spec.controller, ActorController::MossWalker { flip_y: true, .. }) {
                    unsafe { HK_MW_SURFACE_WAKES = HK_MW_SURFACE_WAKES.wrapping_add(1) }
                }
                sfx::play_at(sfx::MOSS_FLYER_WALKER_EMERGE, pos);
                sfx::play_any_at(&[sfx::CEILING_DROPPER_LOOK_2, sfx::CEILING_DROPPER_LOOK_4, sfx::CEILING_DROPPER_LOOK_5], pos);
            }
            let footsteps = tree.as_ref().map_or_else(
                || matches!(m.controller.phase(), mw::Phase::WalkStart | mw::Phase::Walking | mw::Phase::TurnCheck | mw::Phase::CancelFrame | mw::Phase::Turn),
                |t| t.footsteps(),
            );
            if footsteps {
                sfx::loop_near(sfx::MOSS_WALKER_FOOTSTEP_LOOP, pos, 4096, 4096);
            }
            // `Shake` sets its `Shake Grass` going, `Wake` stops it; `Hide` throws its `Hide Grass`.
            let quarter = self.spawn_quarter as i32;
            if tree.as_ref().map_or_else(|| m.controller.clip(), |t| t.clip()) == mw::Clip::Shake {
                crate::hit_fx::stream(&grains::WALKER_SHAKE, pos, -m.facing(), quarter);
            } else if step.play == Some(mw::Clip::Bury) {
                crate::hit_fx::throw(&grains::WALKER_HIDE, pos, -m.facing(), quarter);
            }
        }
        m.animation_tick = if step.play.is_some() {
            0
        } else {
            m.animation_tick.saturating_add(1)
        };
        self.walk.direction = m.facing();
        let b = self.local_bounds(spec);
        let offset = b[0] + (b[2] - b[0]) / 2;
        let [vx, vy] = tree.as_ref().map_or_else(|| m.controller.velocity(), |t| t.velocity());
        // `SetGravity2dScale` 1 on a floor, 0 on a wall or roof, which then keep
        // whatever velocity was last set until terrain stops it.
        let gravity = tree.as_ref().map_or_else(|| m.controller.gravity(), |t| t.gravity());
        let mut p = Params {
            speed: vx.abs(),
            gravity: if gravity { 60 * ONE } else { 0 },
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = if gravity { self.vy } else { vy };
        body.grounded = self.grounded;
        if self.spawn_state != SpawnState::Ready {
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                self.spawn_state = SpawnState::Blocked;
                return;
            }
            self.spawn_state = SpawnState::Ready;
        }
        let before = [body.x, body.y];
        body.step_near(p, vx.signum(), false, count, edge, edge_columns());
        // A frictionless body against terrain: Box2D zeroes the normal velocity.
        let blocked = [vx != 0 && body.x - before[0] != vx / 60, vy != 0 && body.y - before[1] != vy / 60];
        if let Some(t) = tree {
            t.blocked(blocked[0], blocked[1] && !gravity);
        } else if blocked[0] || blocked[1] {
            m.controller.stopped();
        }
        // A wall or roof walker's `Recoil` is frozen at speed 0 (`stopped` on the hit).
        if m.recoils() {
            recoil_step!(self, body, p, count, edge, horizontal);
        }
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
    }
    /// One 60 Hz step of the Fat Fly: the FSMs (the Knight's offset is their one sense), the
    /// volley as four pooled shots, then the gravity-free body; a blocked axis is the contact
    /// `Collision Check` turns off (x before y, as its FloatCompares run).
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_fat_fly(
        &mut self,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::fat_fly as ff;
        let (ActorController::FatFly { shot_clip, impact_clip, .. }, Runtime::FatFly(mut f)) =
            (spec.controller, self.runtime)
        else {
            return;
        };
        let step = match fat_fly_tree_tick(&f, [self.x, self.y], context) {
            Some(step) => step,
            None => f.controller.tick([context.hero[0] - self.x, context.hero[1] - self.y]),
        };
        f.animation_tick = if step.play.is_some() { 0 } else { f.animation_tick.saturating_add(1) };
        // Its AudioSource loops `fly_flying`; `Fatty Fly Attack` plays the spit with the volley.
        crate::scene_sfx::loop_near(crate::scene_sfx::FLY_FLYING, [self.x, self.y], 4096, 4096);
        if step.volley {
            crate::scene_sfx::play_at(crate::scene_sfx::SPITTING_ZOMBIE_SPIT, [self.x, self.y]);
            for velocity in ff::VOLLEY {
                emit(RunnerEvent {
                    scene: self.scene,
                    source_id: self.source_id,
                    position: [self.x, self.y],
                    facing: self.walk.direction,
                    kind: RunnerEventKind::Fire { velocity, offset: [0; 2], goop: false, shot_clip, impact_clip },
                });
            }
        }
        let tree = f.tree();
        self.walk.direction = tree.as_ref().map_or_else(|| f.controller.facing(), |t| t.facing());
        let v = tree.as_ref().map_or_else(|| f.controller.velocity(), |t| t.velocity());
        let b = spec.bounds;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let mut body = Player::spawn(self.x + offset, self.y);
        let mut p = Params {
            speed: v[0].abs(),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        body.vy = v[1];
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let moved = [body.x - (self.x + offset), body.y - self.y];
        let blocked = [v[0] != 0 && moved[0] != v[0] / 60, v[1] != 0 && moved[1] != v[1] / 60];
        recoil_step!(self, body, p, count, edge, vertical);
        self.x = body.x - offset;
        self.y = body.y;
        // Box2D zeroes the velocity into a contact; `Collision Check` then re-aims.
        let left = [if blocked[0] { 0 } else { v[0] }, if blocked[1] { 0 } else { v[1] }];
        let side = if blocked[0] {
            Some(if v[0] > 0 { ff::Side::Right } else { ff::Side::Left })
        } else if blocked[1] {
            Some(if v[1] > 0 { ff::Side::Up } else { ff::Side::Down })
        } else {
            None
        };
        if let Some(t) = tree {
            t.moved(left);
            if let Some(side) = side {
                t.bonk(side);
            }
        } else {
            f.controller.moved(left);
            if let Some(side) = side {
                f.controller.bonk(side);
            }
        }
        self.runtime = Runtime::FatFly(f);
    }
    /// One 60 Hz step of the Moss Charger: the senses its FSM reads this tick (the range box
    /// while hidden, `Charge`'s two rays every second frame, the run's two every frame,
    /// `Dig Check` while digging, the floor contact of the last move), the FSM, then the
    /// body: none while it has no collider (hidden, or the last `Escape` frames), else the
    /// frame's box against terrain with the gravity scale it last set.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_moss_charger(
        &mut self,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        let (ActorController::MossCharger { range, .. }, Runtime::MossCharger(mut runtime)) =
            (spec.controller, self.runtime)
        else {
            return;
        };
        self.step_moss_charger(&mut runtime, range, count, edge, context);
        self.runtime = Runtime::MossCharger(runtime);
    }
    #[inline(always)]
    fn step_moss_charger(
        &mut self,
        m: &mut MossChargerRuntime,
        range: [i32; 4],
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::moss_charger as mc;
        let pos = [self.x, self.y];
        if let Some(step) = moss_charger_tree_tick(m, pos, range, context.hero, context.hero_body, self.grounded) {
            return self.finish_moss_charger(m, step, count, edge);
        }
        let need = m.controller.needs();
        let dir = m.controller.dir();
        let mut senses = mc::Senses {
            hero_x: context.hero[0],
            ground_hit: true,
            dig_ground: true,
            floor: self.grounded,
            ..mc::Senses::default()
        };
        if need.range {
            let s = m.controller.start();
            senses.in_range = overlap(
                context.hero_body,
                [s[0] + range[0], s[1] + range[1], s[0] + range[2], s[1] + range[3]],
            );
        }
        // `fromPosition` is added as written and the direction is world (identity transform), so
        // the offsets ahead are given signed here and the ray is never mirrored.
        let ray = |origin: [i32; 2], direction: [i32; 2], length: i32| {
            climber_ray_hit(
                hk_sim::climber::Ray {
                    position: pos,
                    rotation_degrees_q16: 0,
                    scale_x_sign: 1,
                    local_origin: origin,
                    local_direction: direction,
                    length,
                    layer_mask: 256,
                },
                count,
                edge,
            )
            .is_some()
        };
        if need.charge_rays {
            let o = mc::CHARGE_FORWARD_ORIGIN;
            senses.forward_hit = ray(o, [dir * ONE, 0], mc::CHARGE_FORWARD_LENGTH);
            let g = mc::CHARGE_GROUND_ORIGIN;
            senses.ground_hit = ray([dir * g[0], g[1]], [0, -ONE], mc::CHARGE_GROUND_LENGTH);
        }
        if need.run_rays {
            senses.forward_hit = ray([0, 0], [dir * ONE, 0], mc::RUN_FORWARD_LENGTH);
            let g = mc::RUN_GROUND_ORIGIN;
            senses.ground_hit = ray([dir * g[0], g[1]], [0, -ONE], mc::RUN_GROUND_LENGTH);
        }
        if need.dig_ray {
            senses.dig_ground = ray([0, 0], [0, -ONE], mc::DIG_LENGTH);
        }
        let step = m.controller.tick(senses);
        self.finish_moss_charger(m, step, count, edge);
    }
    /// The rest of a Moss Charger's step, for its controller or its tree: the teleport, the sounds, then the body.
    #[inline(always)]
    fn finish_moss_charger(
        &mut self,
        m: &mut MossChargerRuntime,
        step: hk_sim::moss_charger::Step,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) {
        if let Some(p) = step.teleport {
            self.x = p[0];
            self.y = p[1];
            self.grounded = false;
        }
        let tree = m.tree();
        {
            use crate::scene_sfx as sfx;
            use hk_sim::moss_charger::{Phase, Sound};
            let at = [self.x, self.y];
            // `Emerge`, `Burst`, `Submerge` and `Dig` one-shots; the AudioSource loops `moss_charger_charging` in
            // `Charge` and `moss_charger_small_run` once `Direction` set it, until `Submerge` or `On Ground?`.
            // Range checks, not a `match`: a jump table cannot sit in a module (host/code_modules.py rule 2).
            let event = if step.sound == Some(Sound::Emerge) {
                sfx::MOSS_CHARGER_EMERGE
            } else if step.sound == Some(Sound::Burst) {
                sfx::MOSS_CHARGER_LEAFY_EXPLODE
            } else if step.sound == Some(Sound::Submerge) {
                sfx::MOSS_CHARGER_RETURN
            } else if step.sound == Some(Sound::Dig) {
                sfx::GRUB_BURROW
            } else {
                sfx::Sfx::MAX
            };
            if event != sfx::Sfx::MAX {
                sfx::play_at(event, at);
            }
            use hk_sim::moss_charger::Clip;
            let looping = match &tree {
                Some(t) => t.looping(),
                None => match m.controller.phase() {
                    Phase::Charge => Some(Clip::Charge),
                    Phase::Run => Some(Clip::TurnRun),
                    _ => None,
                },
            };
            if looping == Some(Clip::Charge) {
                sfx::loop_near(sfx::MOSS_CHARGER_CHARGING, at, 4096, 4096);
            } else if looping == Some(Clip::TurnRun) {
                sfx::loop_near(sfx::MOSS_CHARGER_SMALL_RUN, at, 4096, 4096);
            }
            let dir = m.dir();
            if step.play == Some(Clip::Appear) {
                crate::hit_fx::throw(&grains::CHARGER_BURST, at, dir, 0);
            } else if step.sound == Some(Sound::Burst) {
                crate::hit_fx::throw(&grains::CHARGER_EXPLODE, at, dir, 0);
            }
            let phase = m.controller.phase();
            if looping == Some(Clip::Charge) {
                crate::hit_fx::stream(&grains::CHARGER_CHARGE, at, dir, 0);
            } else if phase == Phase::SubmergeGrass {
                crate::hit_fx::stream(&grains::CHARGER_SUBMERGE, at, dir, 0);
            } else if phase == Phase::Dig {
                crate::hit_fx::stream(&grains::CHARGER_DIG, at, dir, 0);
            } else if phase == Phase::Hidden {
                // The one sign of where it waits: leaves stirring along its range.
                crate::hit_fx::stream(&grains::CHARGER_RANGE, at, dir, 0);
            }
        }
        m.animation_tick = match &tree {
            Some(t) => t.clip_ticks() as u32,
            None if step.play.is_some() => 0,
            None => m.animation_tick.saturating_add(1),
        };
        self.walk.direction = m.dir();
        let (v, gravity_scale) = match &tree {
            Some(t) => (t.velocity(), t.gravity_scale()),
            None => (m.controller.velocity(), m.controller.gravity_scale()),
        };
        // `Recoil.preventRecoilUp`: an upward strike moves nothing.
        if self.recoil[1] > 0 {
            self.recoil_left = 0;
        }
        let Some(b) = m.collider() else {
            self.x += v[0] / 60;
            self.y += v[1] / 60;
            self.vy = v[1];
            self.grounded = false;
            match tree {
                Some(t) => t.moved_to(v, false),
                None => m.controller.moved_to([self.x, self.y], v),
            }
            return;
        };
        let offset = b[0] + (b[2] - b[0]) / 2;
        // Without gravity (`Emerge` to `Submerge`) the body keeps the tuft's height, which can lie a hair inside the
        // floor (Fungus1_10's second floor: 123 Q16 under y 7). Box2D pushes such a body out and its .01 contact
        // offset keeps it off the floor, so the seam where two floor boxes meet (x 64 there) never stops a charge.
        // The segment solver has neither: lift its box by the walkers' clearance instead, or the charger stands at
        // the seam with its forward ray clear and never sinks.
        let skin = if gravity_scale == 0 { 983 } else { 0 };
        let mut p = Params {
            speed: v[0].abs(),
            gravity: gravity_scale * 60,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1] + skin,
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = v[1];
        let before = body.x;
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        // A blocking contact zeroes the normal velocity (Box2D, no friction).
        let vx = if v[0] != 0 && body.x - before != v[0] / 60 { 0 } else { v[0] };
        recoil_step!(self, body, p, count, edge, horizontal);
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
        match tree {
            Some(t) => t.moved_to([vx, body.vy], body.grounded),
            None => m.controller.moved_to([self.x, self.y], [vx, body.vy]),
        }
    }
    /// One 60 Hz step of the Mosquito: senses (the 8.68 alert circle against
    /// the hero body, then the terrain ray), the FSM, and the gravity-free
    /// body against terrain with Recoil. The box it solves with is the body
    /// united with `TileDetector` while that lives.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_mosquito(
        &mut self,
        m: &mut MosquitoRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::runner_senses as q;
        let pos = [self.x, self.y];
        let hb = context.hero_body;
        let dx = pos[0].clamp(hb[0], hb[2]) - pos[0];
        let dy = pos[1].clamp(hb[1], hb[3]) - pos[1];
        let in_range = hk_sim::fixed::within(dx, dy, hk_sim::mosquito::ALERT_RADIUS as i32);
        let can_see_hero = match q::line_of_sight(pos, context.hero, in_range, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Mosquito LOS outside validated coordinates"),
        };
        let senses = hk_sim::mosquito::Senses {
            position: pos,
            hero: context.hero,
            can_see_hero,
            hit_terrain: m.hit_terrain,
        };
        let step = match mosquito_tree_tick(m, senses, in_range) {
            Some(step) => step,
            None => m.controller.tick(senses),
        };
        {
            use crate::scene_sfx as sfx;
            use hk_sim::mosquito::Sound;
            for sound in step.sounds.iter().flatten() {
                let event = if *sound == Sound::Call {
                    sfx::FLUKE_FAIRY_CALL
                } else if *sound == Sound::Prepare {
                    sfx::MOSQUITO_CHARGE_PREPARE
                } else if *sound == Sound::Charge {
                    sfx::MOSQUITO_CHARGE_CHARGE
                } else {
                    sfx::MOSQUITO_WALL_HIT
                };
                sfx::play_at(event, pos);
            }
            // Its AudioSource loops `mosquito_fly_loop`, stopped from `Attack Antic` until `Recover` plays it again.
            if m.fly_loop() {
                sfx::loop_near(sfx::MOSQUITO_FLY_LOOP, pos, 4096, 4096);
            }
        }
        m.animation_tick = if step.play.is_some() {
            0
        } else {
            m.animation_tick.saturating_add(1)
        };
        self.walk.direction = m.facing();
        let mut b = self.local_bounds(spec);
        if let Some(t) = self.mosquito_tile(spec) {
            b = [
                b[0].min(t[0] - self.x),
                b[1].min(t[1] - self.y),
                b[2].max(t[2] - self.x),
                b[3].max(t[3] - self.y),
            ];
        }
        let offset = b[0] + (b[2] - b[0]) / 2;
        let v = m.velocity();
        let mut body = Player::spawn(self.x + offset, self.y);
        let mut p = Params {
            speed: v[0].abs(),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        body.vy = v[1];
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let moved = [body.x - (self.x + offset), body.y - self.y];
        m.hit_terrain =
            (v[0] != 0 && moved[0] != v[0] / 60) || (v[1] != 0 && moved[1] != v[1] / 60);
        m.controller.settle(hk_sim::fixed::stopped(v, moved));
        recoil_step!(self, body, p, count, edge, vertical);
        self.x = body.x - offset;
        self.y = body.y;
    }
    /// `Tween` moves the transform (the dynamic body never gets a velocity)
    /// and `Idle`'s FaceObject turns it to the hero, restarting TurnToFly.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_acid_flyer(&mut self, fly: &mut AcidFlyerRuntime, context: RunnerContext) {
        if let Some((position, play)) = acid_flyer_tree_tick(fly, [self.x, self.y], context) {
            fly.animation_tick = if play.is_some() { 0 } else { fly.animation_tick.saturating_add(1) };
            self.walk.direction = if fly.tree().is_some_and(|t| t.facing_right()) { 1 } else { -1 };
            self.x = position[0];
            self.y = position[1];
            return;
        }
        if fly.controller.tick(self.x, context.hero[0]).is_some() {
            fly.animation_tick = 0;
        } else {
            fly.animation_tick = fly.animation_tick.saturating_add(1);
        }
        self.walk.direction = if fly.controller.facing_right() { 1 } else { -1 };
        self.y = fly.origin_y + fly.controller.offset();
    }
    /// One 60 Hz step of the Gruzzer: camera wake, constant-speed flight along
    /// the controller angle against terrain, Recoil displacement, then the
    /// blocked side (up, right, down, left, as CheckCollisionSide) re-aims.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_gruzzer(
        &mut self,
        fly: &mut GruzzerRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::gruzzer::{Phase, Side, SPEED};
        let (enabled, animation_start) = hk_sim::aspid::activation_step(
            &mut fly.activation, [context.camera[0], context.camera[1]], self.bounds(spec), 1,
        );
        if animation_start { fly.animation_tick = 0; }
        else if fly.activation == 0 { fly.animation_tick = fly.animation_tick.saturating_add(1); }
        if enabled {
            fly.controller.tick(context.camera, [self.x, self.y, 0]);
            // Its AudioSource loops `fly_flying` (volume 0.8) while the FSMActivator has it on.
            crate::scene_sfx::loop_near(crate::scene_sfx::FLY_FLYING, [self.x, self.y], 3277, 4096);
        }
        self.walk.direction = fly.controller.facing();
        let v = if fly.controller.phase() == Phase::Flying {
            crate::world::debris::rotate([SPEED, 0], fly.controller.angle())
        } else {
            [0; 2]
        };
        let b = spec.bounds;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let mut body = Player::spawn(self.x + offset, self.y);
        let mut p = Params {
            speed: v[0].abs(),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        body.vy = v[1];
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let moved = [body.x - (self.x + offset), body.y - self.y];
        let blocked_x = moved[0] != v[0] / 60;
        let blocked_y = moved[1] != v[1] / 60;
        recoil_step!(self, body, p, count, edge, vertical);
        self.x = body.x - offset;
        self.y = body.y;
        let side = if blocked_y && v[1] > 0 {
            Some(Side::Up)
        } else if blocked_x && v[0] > 0 {
            Some(Side::Right)
        } else if blocked_y && v[1] < 0 {
            Some(Side::Down)
        } else if blocked_x && v[0] < 0 {
            Some(Side::Left)
        } else {
            None
        };
        if let Some(side) = side {
            fly.controller.bonk(side);
        }
    }
    /// The Pigeon's senses: the `Hero Range` child's circle against the hero
    /// body box, and the raycast its FSM only runs while something is inside
    /// that circle. `line_of_sight` short-circuits on `in_range`, so a perched
    /// bird pays one squared distance a tick and visits no terrain at all.
    ///
    /// `Enemy Range`, the second trigger child, is not read. Its own raycast
    /// writes the same hero visibility into the same FSM, and its circle is
    /// contained in this one (centres 0.0544 apart, radii 2.824 and 5.072), so
    /// geometrically it can add nothing. What it would add is *who* may trip
    /// it, which nothing does: see `CHILDREN` in host/pigeon.py.
    fn pigeon_senses(
        &self,
        context: RunnerContext,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::pigeon::Senses {
        use hk_sim::pigeon as p;
        use hk_sim::runner_senses as q;
        let eye = [
            self.x + p::HERO_RANGE_CENTER[0],
            self.y + p::HERO_RANGE_CENTER[1],
        ];
        let hb = context.hero_body;
        let dx = eye[0].clamp(hb[0], hb[2]) - eye[0];
        let dy = eye[1].clamp(hb[1], hb[3]) - eye[1];
        let in_range = hk_sim::fixed::within(dx, dy, p::HERO_RANGE_RADIUS as i32);
        let can_see_hero = match q::line_of_sight(eye, context.hero, in_range, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Pigeon LOS outside validated coordinates"),
        };
        let startled = context.spell_cast && p::Pigeon::startled_by_spell(
            context.hero[0] - self.x,
            context.hero[1] - self.y,
        );
        p::Senses {
            can_see_hero: can_see_hero || startled,
            hero_right: context.hero[0] > self.x,
        }
    }
    /// One 60 Hz step of the Pigeon: the circle and its gated raycast, the FSM
    /// tick, then a trigger body that moves by its own velocity and by nothing
    /// else. No terrain solve, no gravity, no Recoil: the source object has
    /// none of the three.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_pigeon(
        &mut self,
        bird: &mut PigeonRuntime,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::pigeon::{Action, Phase, WORLD_EDGE};
        if matches!(bird.phase(), Phase::Gone | Phase::Dead) {
            return;
        }
        // `Check`: DestroySelf with the hero within `Distance`, compared once (not everyFrame).
        if bird.near_gone > 0 {
            bird.near_gone -= 1;
            if bird.near_gone == 0
                && hk_sim::fixed::within(
                    context.hero[0] - self.x,
                    context.hero[1] - self.y,
                    i32::from(bird.spawn_range) * ONE,
                )
            {
                bird.leave();
                return;
            }
        }
        bird.animation_tick = bird.animation_tick.saturating_add(1);
        // The child range trigger is disabled on takeoff.
        let senses = if bird.phase() == Phase::Flying {
            hk_sim::pigeon::Senses::default()
        } else {
            self.pigeon_senses(context, count, edge)
        };
        #[cfg(feature = "dev-ram-8m")]
        let tree = bird.tree.is_some();
        #[cfg(not(feature = "dev-ram-8m"))]
        let tree = false;
        let actions = if tree { self.pigeon_tree_tick(bird, count, edge, context) } else { bird.controller.tick(senses) };
        for action in actions.iter() {
            match action {
                Action::Play(_, tick) => bird.animation_tick = tick,
                Action::Rise(dy) => {
                    crate::scene_sfx::pigeon_takeoff([self.x, self.y]);
                    self.y += dy;
                }
            }
        }
        // `Invert Scale` and the flight direction are the same mirror the
        // cooked box is measured against, so the hurt box follows the sprite.
        self.walk.direction = bird.facing();
        let v = bird.velocity();
        self.x += v[0] / 60;
        self.y += v[1] / 60;
        // The source keeps the object for five seconds, by which point it is
        // hundreds of units outside the room. Take it off the board at the edge
        // of the validated coordinate range rather than let it leave it.
        if self.x.abs() > WORLD_EDGE || self.y.abs() > WORLD_EDGE {
            self.x = self.x.clamp(-WORLD_EDGE, WORLD_EDGE);
            self.y = self.y.clamp(-WORLD_EDGE, WORLD_EDGE);
            bird.leave();
        }
    }
    /// One tick of the Pigeon's original trees in place of the controller (dev builds, host/critter_families.json): the
    /// `Hero Range` circle overlap, the room's terrain for its child's raycast, and the hero's spell. Nothing happens while
    /// the room's action modules are not resident.
    #[cfg(feature = "dev-ram-8m")]
    fn pigeon_tree_tick(
        &self,
        bird: &mut PigeonRuntime,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) -> hk_sim::pigeon::Actions {
        use hk_sim::pigeon as p;
        let Some(t) = bird.tree.and_then(walker_trees::get_pigeon) else { return p::Actions::default() };
        if !crate::modules::require_all(crate::modules::FSM3_CRITTERS) {
            return p::Actions::default();
        }
        let eye = [self.x + p::HERO_RANGE_CENTER[0], self.y + p::HERO_RANGE_CENTER[1]];
        let hb = context.hero_body;
        let dx = eye[0].clamp(hb[0], hb[2]) - eye[0];
        let dy = eye[1].clamp(hb[1], hb[3]) - eye[1];
        let in_range = hk_sim::fixed::within(dx, dy, p::HERO_RANGE_RADIUS);
        let _ = (count, edge);
        // SAFETY: the simulation is single-threaded; nothing else writes the counter.
        unsafe {
            HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
        }
        let perched = t.phase() != p::Phase::Flying;
        let actions = t.tick(hk_sim::pigeon_fsm::Senses {
            pos: [self.x, self.y],
            hero: context.hero,
            hero_in_range: in_range,
            spell_cast: context.spell_cast,
            terrain: walker_trees::terrain(),
        });
        if perched && t.phase() == p::Phase::Flying {
            // SAFETY: as above.
            unsafe {
                HK_CRITTER_TREE_FLIGHTS = HK_CRITTER_TREE_FLIGHTS.wrapping_add(1);
            }
        }
        actions
    }
    #[cfg(not(feature = "dev-ram-8m"))]
    fn pigeon_tree_tick(
        &self,
        _: &mut PigeonRuntime,
        _: usize,
        _: &impl Fn(usize) -> [i32; 4],
        _: RunnerContext,
    ) -> hk_sim::pigeon::Actions {
        hk_sim::pigeon::Actions::default()
    }
    /// One `FalseyControl` action list against the guest body.
    #[cfg_attr(not(test), optimize(size))]
    fn apply_false_knight(
        &mut self,
        boss: &mut FalseKnightRuntime,
        actions: hk_sim::false_knight::Actions,
    ) {
        use crate::camera::Shake;
        use hk_sim::false_knight::{Action, Effect};
        for action in actions.iter() {
            match action {
                // The source splits the attack art between the body, which
                // plays `Blank`, and the `Hitter` overlay. This port draws one
                // actor, so the overlay's clip plays on the body and the Blank
                // that would have hidden it is dropped.
                Action::Play(clip) | Action::PlayHitter(clip) => {
                    if clip != hk_sim::false_knight::Clip::Blank {
                        boss.clip = clip;
                        boss.animation_tick = 0;
                    }
                }
                Action::Velocity([x, y]) => {
                    boss.vx = x;
                    self.vy = y;
                    self.grounded = false;
                }
                Action::VelocityX(x) => boss.vx = x,
                Action::Gravity(g) => boss.gravity = g,
                Action::Facing(f) => self.walk.direction = -f,
                Action::Hitter(on) => boss.hitter = on,
                Action::ContactDamage(d) => boss.contact_damage = d,
                Action::Kinematic(k) => {
                    boss.kinematic = k;
                    if k {
                        self.vy = 0;
                        boss.vx = 0;
                    }
                }
                Action::KillAllEnemies => {
                    // FalseyControl's Music state follows the entrance drop:
                    // Boss1 as an XA song for the fight, once the head-hit cries are read (scene_sfx.rs `FIGHT_HELD`).
                    crate::scene_sfx::fight_begin(true);
                    crate::music::boss(true);
                    // The same state raises the area title with FALSE_KNIGHT: the original's
                    // card begins to fade in 36 ticks after the landing (hkref, 60 Hz frames).
                    crate::title_card::show_boss(crate::title_card::FALSE_KNIGHT, 36);
                    let cleared = boss.arena.kill_all_enemies();
                    self.apply_battle_scene(cleared);
                }
                Action::Died => {
                    crate::music::boss(false);
                    // The Head has cried its last: the neighbours' stems may load again.
                    crate::scene_sfx::fight_end();
                    boss.arena.enemy_died();
                    self.health.dead = true;
                    // The death state's own PlayerData write, apart from the
                    // arena's: the source keeps both.
                    crate::persist::set_player(crate::persist::FALSE_KNIGHT_DEFEATED);
                    // `Open Map Shop and Journal`, in the same death sequence (host/false_knight.py
                    // PLAYER_DATA): Iselda's door opens and the Crossroads Cornifer has left (mapper.rs).
                    crate::persist::set_player(crate::persist::OPENED_MAPPER_SHOP);
                    crate::persist::set_player(crate::player_data::CORN_CROSSROADS_LEFT as u32);
                    unsafe {
                        HK_FK_DEATHS = HK_FK_DEATHS.saturating_add(1);
                        HK_FK_KILL_CHEATS = crate::cheats::HK_CHEATS;
                    }
                }
                // `Pause Long` sets `falseKnightFirstPlop`, so every later
                // stagger takes the short pause, in this fight and in every
                // one after it that the card carries.
                Action::SetFirstPlop => {
                    crate::persist::set_player(crate::persist::FALSE_KNIGHT_FIRST_PLOP)
                }
                Action::Staggered(_) => unsafe {
                    HK_FK_CONVERSIONS = HK_FK_CONVERSIONS.saturating_add(1)
                },
                Action::Head(clip) => {
                    if clip == hk_sim::false_knight::HeadClip::Hit {
                        unsafe { HK_FK_HEAD_HITS = HK_FK_HEAD_HITS.saturating_add(1) }
                    }
                    boss.head_clip = clip;
                    boss.head_tick = 0;
                }
                // `Set Head Facing` then `Blow`: the Death Head leaves the
                // armour on the side the body faces, at 4 units a second.
                Action::Blow => {
                    boss.blown = true;
                    boss.death_head = 1;
                    boss.death_head_tick = 0;
                    boss.death_head_travel = 0;
                }
                Action::DeathHeadLand => {
                    boss.death_head = 3;
                    boss.death_head_tick = 0;
                }
                Action::CrackFloor => crate::battle_gates::floor_crack(),
                Action::BreakFloor => crate::battle_gates::floor_break(),
                // The `SendEventByName` and the `AudioPlaySimple` that the same
                // source states carry. The actor loop in `tick` skips every
                // actor whose `scene` is not the active region's, so the only
                // fight that can reach the one camera is the one the hero is in
                // the scene of, which is the source's own reach: its
                // `CameraShake` is a single object under `_GameCameras`.
                Action::Effect(effect) => {
                    // Dust at the landings and slams of the upper floor (see `take_fk_dust`).
                    if self.y >= 30 * 65536 {
                        unsafe { FK_DUST = [fk_dust_kind(effect), self.x, self.scene as i32] };
                    }
                    impacts::false_knight(self, effect, -self.walk.direction);
                    match effect {
                    Effect::LandingShake => {
                        crate::camera::request(Shake::Average);
                        crate::audio::boss_land();
                    }
                    Effect::Landing => crate::audio::boss_land(),
                    Effect::Swing => crate::audio::boss_swing(),
                    Effect::BigShake => crate::camera::request(Shake::Big),
                    // The rest of the fight's voices are Crossroads_10's own
                    // scene bank (host/scene_sfx.py), on the scene voice; the
                    // two long roars take the shared voice, which nothing else
                    // uses while they sound, so a slam does not cut them.
                    Effect::Slam => {
                        crate::camera::request(Shake::Big);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_STRIKE_GROUND);
                    }
                    Effect::StunStart => {
                        crate::camera::request(Shake::Big);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_DAMAGE_ARMOUR_FINAL);
                    }
                    Effect::Steam => {
                        crate::camera::request(Shake::Big);
                        crate::scene_sfx::play_shared(crate::scene_sfx::FALSE_KNIGHT_DEATH);
                    }
                    Effect::Blow => crate::camera::request(Shake::Big),
                    // `Floor Break` also takes the mixer to `Silent` over two
                    // seconds, which is where the fight's music ends: the Head
                    // is finished to the sound of the room, not the theme.
                    Effect::FloorBreak => {
                        crate::camera::request(Shake::Big);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_STRIKE_GROUND);
                        crate::music::boss_silence(crate::fk_art::FK_FLOOR_BREAK_SILENCE_TICKS);
                    }
                    Effect::RageSlam => {
                        crate::camera::request(Shake::Average);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_STRIKE_GROUND);
                    }
                    Effect::JumpShake => {
                        crate::camera::request(Shake::Kill);
                        // The head-hit cries are fight rows over his entrance crash and the gate's slam (host/hk-cook
                        // scene_sfx.rs `FIGHT_LENDERS`), 146 and 176 ticks long: read at the landing, before his song
                        // takes the drive, they go up at his first jump, 176 ticks after both began.
                        crate::scene_sfx::fight_go();
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_JUMP);
                    }
                    Effect::Jump => crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_JUMP),
                    Effect::RageJump => {
                        crate::camera::request(Shake::Kill);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_JUMP);
                        crate::scene_sfx::play_shared(crate::scene_sfx::FALSE_KNIGHT_RAGE);
                    }
                    Effect::Entrance => {
                        crate::camera::request(Shake::Big);
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_CEILING_BREAK);
                    }
                    Effect::EntranceLanding => {
                        crate::camera::request(Shake::Average);
                        crate::audio::boss_land();
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_LAND_1ST_TIME);
                    }
                    Effect::Roll => crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_ROLL),
                    Effect::RunStart => {
                        crate::scene_sfx::play(crate::scene_sfx::ZOMBIE_GUARD_FOOTSTEP)
                    }
                    // `Open Uuup` and `Death Open` each fire two
                    // AudioPlayerOneShotSingle actions, the raise and the
                    // move, through separate audio players, so they sound
                    // together: the move takes the shared voice because a
                    // second play on the scene voice would retrigger it.
                    Effect::ArmourOpen => {
                        crate::scene_sfx::play(crate::scene_sfx::ZOMBIE_SHIELD_RAISE);
                        crate::scene_sfx::play_shared(crate::scene_sfx::ZOMBIE_SHIELD_MOVE);
                    }
                    Effect::DeathLand => {
                        crate::scene_sfx::play(crate::scene_sfx::FALSE_KNIGHT_LAND_1ST_TIME)
                    }
                    // Six head-hit cries and five attack cries: fight rows, read in at the fight's start.
                    Effect::HeadHit => crate::scene_sfx::false_knight_head_hit(),
                    Effect::Voice => crate::scene_sfx::false_knight_attack(),
                    // `Death Anim Start` writes `falseKnightDefeated` itself,
                    // ahead of the death event; the arena's own write follows.
                    Effect::DeathStart => {
                        crate::camera::request(Shake::Kill);
                        crate::scene_sfx::play(crate::scene_sfx::BOSS_FINAL_HIT);
                        crate::persist::set_player(crate::persist::FALSE_KNIGHT_DEFEATED);
                    }
                }
                }
                // SUMMON, with `Spawns` written. The summoner is a different
                // object with its own clock, so this is only the send: it is
                // held here and drained once, in `advance_false_knight`, rather
                // than emitted from each of the three places the boss is
                // written back from. Only `tick` ever produces one, and holding
                // it means the other two exits cannot quietly drop it.
                Action::SummonBarrels(spawns) => boss.summon = spawns,
                // Read straight off `tick`'s list in `advance_false_knight`,
                // the only exit that can produce one, so it costs the runtime
                // no byte in each of the thirty-two actor slots.
                Action::Shockwave { .. } => {}
                // `Invincible` and `HeadExposed` are read back off the phase
                // rather than latched, so there is one source of truth for
                // which target the nail reaches.
                //
                Action::Invincible(_) | Action::HeadExposed(_) => {}
            }
        }
    }
    /// `Battle Control`'s actions for every arena: gates and the `Activated`
    /// write. Resident and shared, because the boss code modules carried
    /// identical copies, which the linker's identical-code folding merged into
    /// one module that the other then jumped into.
    ///
    /// The gates broadcast reaches every gate in the room, not only the two at
    /// the arena ends, which is why the gate world is keyed by scene. All five
    /// of Crossroads_10's are cooked terrain, so closing seals the arena rather
    /// than only shutting the middle of it: see game/src/battle_gates.rs.
    fn apply_battle_scene(&mut self, actions: hk_sim::boss::Actions) {
        for action in actions.iter() {
            match action {
                hk_sim::boss::Action::CloseGates => crate::battle_gates::close(self.scene),
                hk_sim::boss::Action::OpenGates | hk_sim::boss::Action::QuickOpenGates => {
                    crate::battle_gates::open(self.scene)
                }
                // `Blow Wait` (Mawlek) and the corpse's `Init` (Gruz Mother)
                // write `Activated` first thing; the card takes it at the next
                // bench, as the False Knight's does.
                hk_sim::boss::Action::Persist => {
                    crate::persist::set(crate::persist::Kind::BattleScene, self.scene, 0, 1)
                }
                // BATTLE START answers the boss that sent START; the camera
                // lock is the authored `CameraLockArea`s; neither arena has a
                // floor to break. KILL ALL ENEMIES (`Kill Zombies`) is only the
                // False Knight's: Gruz Mother's and the Mawlek's `Battle
                // Control` have no such state and count from `Start`
                // (`Arena::start_counting`), so only the False Knight's arena
                // sends it.
                hk_sim::boss::Action::KillMinions => unsafe {
                    MINIONS_KILLED = (self.scene as u8).wrapping_add(1);
                },
                hk_sim::boss::Action::StartBattle
                | hk_sim::boss::Action::ActivateFloor
                | hk_sim::boss::Action::CameraLock(_) => {}
            }
        }
    }
    /// One action list of the Mawlek's five state machines against the guest.
    /// Not generic and never inlined: it runs from the tick, the nail and the
    /// corpse, and one copy of it is 2.7 KB of code the RAM budget pays for.
    #[inline(never)]
    fn apply_mawlek(
        &mut self,
        boss: &mut MawlekRuntime,
        actions: hk_sim::mawlek::Actions,
        emit: &mut dyn FnMut(RunnerEvent),
    ) {
        use crate::camera::Shake;
        use crate::scene_sfx as sfx;
        use hk_sim::mawlek::{Action, Effect, Part};
        for action in actions.iter() {
            match action {
                Action::Play(part, clip) => {
                    boss.play(part, clip);
                    if let Part::Arm(_) = part {
                        if clip == hk_sim::mawlek::Clip::ArmSwipeAntic {
                            unsafe { HK_MW_SWIPES = HK_MW_SWIPES.saturating_add(1) }
                        }
                    }
                    if part == Part::Dummy && clip == hk_sim::mawlek::Clip::DummyJumpAntic {
                        unsafe { HK_MW_LEAPS = HK_MW_LEAPS.saturating_add(1) }
                    }
                }
                Action::Mesh(on) => boss.mesh = on,
                Action::Velocity([x, y]) => {
                    boss.vx = x;
                    self.vy = y;
                    self.grounded = false;
                }
                Action::VelocityX(x) => boss.vx = x,
                Action::Gravity(g) => boss.gravity = g,
                Action::Vulnerable => boss.vulnerable = true,
                Action::ArmHitbox(arm, on) => {
                    boss.arm_hitbox[arm as usize] = on;
                    if on {
                        boss.parried[arm as usize] = false;
                    }
                }
                // Read back off the controller where they are used.
                Action::DummyScale(_) | Action::HeadCollider(_) => {}
                Action::Spray {
                    count,
                    speed,
                    angles,
                } => {
                    unsafe { HK_MW_SPRAYS = HK_MW_SPRAYS.saturating_add(1) }
                    let seed = boss.controller.random();
                    emit(RunnerEvent {
                        scene: self.scene,
                        source_id: self.source_id,
                        position: [self.x, self.y],
                        facing: 0,
                        kind: RunnerEventKind::MawlekShots {
                            count,
                            speed,
                            angles,
                            seed,
                        },
                    });
                }
                Action::HeadShot { speed, angles } => {
                    unsafe { HK_MW_HEAD_SHOTS = HK_MW_HEAD_SHOTS.saturating_add(1) }
                    let seed = boss.controller.random();
                    let [hx, hy] = crate::mawlek_art::MW_HEAD_OFFSET;
                    emit(RunnerEvent {
                        scene: self.scene,
                        source_id: self.source_id,
                        position: [self.x + hx, self.y + hy],
                        facing: 0,
                        kind: RunnerEventKind::MawlekShots {
                            count: 1,
                            speed: [speed, speed],
                            angles,
                            seed,
                        },
                    });
                }
                Action::SpitEffect => boss.spit = 1,
                Action::StartBattle => {
                    unsafe { HK_MW_WOKEN = HK_MW_WOKEN.saturating_add(1) }
                    let started = boss.arena.hero_entered();
                    self.apply_battle_scene(started);
                    // No `Kill Zombies` here: the counter waits from `Start`.
                    let waiting = boss.arena.start_counting();
                    self.apply_battle_scene(waiting);
                }
                Action::Title => crate::title_card::show_boss(crate::title_card::MAWLEK, 0),
                Action::RoarLock(on) => unsafe { ROAR_LOCK = on },
                // `Music`: ApplyMusicCue EnemyBattle, as an XA song like the False
                // Knight's Boss1.
                Action::Music => crate::music::boss_track(crate::music::MAWLEK_TRACK),
                // The corpse's `Music`: BATTLE END, and the mixer to `Silent`
                // over 2 s, which ends the battle music.
                Action::Died => {
                    unsafe {
                        MW_PIECE_WAIT = true;
                    }
                    boss.arena.enemy_died();
                    crate::music::boss_silence(hk_sim::mawlek::DEATH_SILENCE_TICKS);
                    boss.arm_hitbox = [false; 2];
                    unsafe {
                        HK_MW_DEATHS = HK_MW_DEATHS.saturating_add(1);
                        HK_MW_KILL_CHEATS = crate::cheats::HK_CHEATS;
                    }
                }
                // `Blow` lands on `Blow Wait`'s 5.5 s: `End Wait` activates the
                // Heart Piece the same tick.
                Action::Blown => {
                    unsafe {
                        MW_PIECE_WAIT = false;
                    }
                    boss.blown = true;
                    unsafe { HK_MW_BLOWN = HK_MW_BLOWN.saturating_add(1) }
                }
                Action::Effect(effect) => {
                    impacts::mawlek(self, effect);
                    match effect {
                    Effect::WakeJump => {
                        crate::camera::request(Shake::Average);
                        sfx::play(sfx::MAWLEK_JUMP_OFFSCREEN);
                    }
                    Effect::WakeLand => {
                        crate::camera::request(Shake::Big);
                        sfx::play(sfx::ZOMBIE_GUARD_CLUB);
                    }
                    Effect::Roar => sfx::play_shared(sfx::MAWLEK_SCREAM),
                    Effect::BigSpit => sfx::play(sfx::MAWLEK_BIG_SPIT),
                    Effect::Jump => {
                        crate::camera::request(Shake::Kill);
                        sfx::play(sfx::MAWLEK_JUMP);
                    }
                    Effect::Land => {
                        crate::camera::request(Shake::Average);
                        sfx::play(sfx::ZOMBIE_GUARD_CLUB);
                    }
                    Effect::ArmCall => sfx::play(sfx::MAWLEK_CALL),
                    Effect::ArmWhip => sfx::play(sfx::MAWLEK_WHIP),
                    // AudioPlayerOneShot between its two clips, weights 1:1.
                    Effect::HeadSpit => sfx::play(if boss.controller.random() & 1 == 0 {
                        sfx::MAWLEK_SPIT
                    } else {
                        sfx::MAWLEK_SPIT_B
                    }),
                    Effect::CorpseInit => {
                        crate::camera::request(Shake::Average);
                        sfx::play(sfx::BOSS_FINAL_HIT);
                    }
                    Effect::CorpseSteam => {
                        crate::camera::request(Shake::Big);
                        sfx::play_shared(sfx::BOSS_GUSHING);
                    }
                    // `Sting`'s `Boss Defeat`, from XA once (host/hk-cook/src/xa_music.rs).
                    Effect::Sting => crate::music::sting(crate::music::BOSS_DEFEAT_TRACK),
                    Effect::Blow => {
                        crate::camera::request(Shake::Big);
                        sfx::play(sfx::BOSS_EXPLODE);
                    }
                    }
                }
            }
        }
    }
    /// One 60 Hz step of Brooding Mawlek and the arena it drives.
    ///
    /// `Dormant` is one box against the hero and the Dummy's lurk loop: the
    /// body is not solved at all until it wakes, because `Init` set its gravity
    /// to 0 and nothing moves it.
    #[inline(never)]
    fn advance_mawlek(
        &mut self,
        boss: &mut MawlekRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::mawlek as mw;
        let ActorController::Mawlek { wake } = spec.controller else {
            panic!("Mawlek runtime with other metadata")
        };
        for tick in boss.ticks.iter_mut() {
            *tick = tick.saturating_add(1);
        }
        if boss.spit != 0 {
            boss.spit = boss.spit.saturating_add(1);
            let (_, frames, fps, ..) = crate::mawlek_art::MW_ART_CLIPS[crate::mawlek_art::SPIT];
            if boss.spit as u32 > frames as u32 * 60 * 65536 / fps {
                boss.spit = 0;
            }
        }
        let phase = boss.controller.phase();
        if phase == mw::Phase::Gone {
            return;
        }
        let hero_in_wake = phase == mw::Phase::Dormant
            && overlap(
                MawlekRuntime::relative(wake, self.x, self.y),
                context.hero_body,
            );
        if phase == mw::Phase::Dormant && !hero_in_wake {
            return;
        }
        let arena = boss.arena.tick();
        self.apply_battle_scene(arena);
        let b = self.local_bounds(spec);
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: boss.vx.abs(),
            gravity: psx_math::int32::mul_shr_i32(60 * ONE, boss.gravity, 16),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        if !boss.separated {
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                self.spawn_state = SpawnState::Blocked;
                return;
            }
            boss.separated = true;
            self.spawn_state = SpawnState::Ready;
        }
        if phase != mw::Phase::Dormant {
            body.step_near(p, boss.vx.signum(), false, count, edge, edge_columns());
        }
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
        // The Walker's Sweeps, only on the ticks it walks: a wall within half
        // a unit of the box and the floor under the edge ahead.
        let facing = boss.controller.walker_facing() as i32;
        let (wall_ahead, floor_ahead) = if boss.controller.walking() {
            let half = (b[2] - b[0]) / 2;
            let cx = self.x + offset;
            let reach = cx + facing * (half + ONE / 2);
            let wall = segment_hits_terrain([cx, self.y], [reach, self.y], count, edge)
                || segment_hits_terrain(
                    [cx, self.y + b[1] + ONE / 4],
                    [reach, self.y + b[1] + ONE / 4],
                    count,
                    edge,
                );
            let edge_x = cx + facing * (half + ONE);
            let floor = segment_hits_terrain(
                [edge_x, self.y + b[1] + ONE / 8],
                [edge_x, self.y + b[1] - ONE / 4],
                count,
                edge,
            );
            (wall, floor)
        } else {
            (false, true)
        };
        let range = |arm: usize| {
            overlap(
                MawlekRuntime::relative(crate::mawlek_art::MW_ARM_RANGE[arm], self.x, self.y),
                context.hero_body,
            )
        };
        let senses = mw::Senses {
            self_x: self.x,
            hero_x: context.hero[0],
            head_x: self.x + crate::mawlek_art::MW_HEAD_OFFSET[0],
            grounded: body.grounded,
            hero_in_wake,
            hero_in_arm: [
                boss.controller.arm_watching(0) && range(0),
                boss.controller.arm_watching(1) && range(1),
            ],
            wall_ahead,
            floor_ahead,
        };
        let actions = boss.controller.tick(senses);
        if boss.controller.phase() == mw::Phase::WakeRoar {
            crate::hit_fx::roar([self.x, self.y], Some(crate::hit_fx::Gush::MawlekRoar));
        }
        self.apply_mawlek(boss, actions, &mut |event| emit(event));
    }
    /// The corpse's life: its FSM on the controller, the arena counting down
    /// behind it, and the prefab's own gravity-1 body falling to the floor.
    fn advance_mawlek_corpse(
        &mut self,
        boss: &mut MawlekRuntime,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        let arena = boss.arena.tick();
        self.apply_battle_scene(arena);
        if boss.blown {
            return;
        }
        boss.ticks[1] = boss.ticks[1].saturating_add(1);
        let actions = boss.controller.tick(hk_sim::mawlek::Senses::default());
        self.apply_mawlek(boss, actions, &mut |event| emit(event));
        let b = crate::mawlek_art::MW_CORPSE_BOX;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: boss.vx.abs(),
            gravity: 60 * ONE,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        if !boss.separated {
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                return;
            }
            boss.separated = true;
        }
        body.step_near(p, boss.vx.signum(), false, count, edge, edge_columns());
        // ponytail: the corpse stops sliding when it lands rather than running
        // Box2D friction down; add the friction if a frame shows the slide.
        if body.grounded {
            boss.vx = 0;
        }
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
    }
    /// The nail or a spell against the body's box and, while `Start` has it
    /// on, the Head's: both are one HealthManager, the Head's collider finds
    /// its parent's. Returns whether either box was reached, and the hit.
    #[inline(never)]
    fn strike_mawlek(
        &mut self,
        boss: &mut MawlekRuntime,
        spec: &ActorSpec,
        hits: &dyn Fn([i32; 4]) -> bool,
        damage: u16,
        fling: [i32; 2],
    ) -> (bool, Hit) {
        let head = boss.controller.head_collider()
            && hits(MawlekRuntime::relative(
                crate::mawlek_art::MW_HEAD_BOX,
                self.x,
                self.y,
            ));
        if !head && !hits(self.bounds(spec)) {
            return (false, Hit::Ignored);
        }
        let params = hk_sim::EnemyParams {
            invincible: !boss.vulnerable,
            ..spec.health
        };
        let hit = self.health.strike(params, damage);
        if hit.landed() {
            unsafe { HK_MW_HITS = HK_MW_HITS.saturating_add(1) }
        }
        if hit == Hit::Killed {
            let actions = boss.controller.die();
            self.apply_mawlek(boss, actions, &mut no_runner_event);
            // EnemyDeathEffects spawns the corpse where the body was and flings
            // it at `corpseFlingSpeed` the way the killing blow went.
            boss.separated = false;
            boss.ticks[1] = 0;
            boss.vx = fling[0];
            self.vy = fling[1];
            self.grounded = false;
        }
        (true, hit)
    }
    /// `Battle Control` answered for Gruz Mother's arena.
    /// One action list of Gruz Mother's state machines against the guest.
    #[inline(never)]
    fn apply_gruz(
        &mut self,
        boss: &mut GruzRuntime,
        actions: hk_sim::gruz_mother::Actions,
        emit: &mut dyn FnMut(RunnerEvent),
    ) {
        use crate::camera::Shake;
        use crate::scene_sfx as sfx;
        use hk_sim::gruz_mother::{self as gz, Action, Sound};
        for action in actions.iter() {
            match action {
                Action::Play(clip) => {
                    boss.tick = 0;
                    match clip {
                        gz::Clip::ChargeAntic
                            if boss.controller.phase() == gz::Phase::ChargeAntic =>
                        unsafe { HK_GZ_CHARGES = HK_GZ_CHARGES.saturating_add(1) },
                        gz::Clip::ChargeAntic => unsafe {
                            HK_GZ_SLAMS = HK_GZ_SLAMS.saturating_add(1)
                        },
                        _ => {}
                    }
                }
                // Read back off the controller where they are used: the
                // invincibility, the `Hero Damager` and the snore.
                Action::Invincible(_) | Action::HeroDamager | Action::SnoreOff => {}
                // The body's AudioSource: `Fly`, `Buzz` and `Super End` play
                // big_fly_flying, `Charge` swaps in big_fly_charge_loop, `Charge
                // Antic` and `Charge Recover *` stop it. `advance_gruz` offers
                // the loop to the scene's loop voice each tick it plays.
                Action::Loop(l) => {
                    boss.body_loop = match l {
                        gz::Loop::Off => GZ_LOOP_OFF,
                        gz::Loop::Flying => GZ_LOOP_FLYING,
                        gz::Loop::Charge => GZ_LOOP_CHARGE,
                    };
                    unsafe { HK_GZ_LOOP = u32::from(boss.body_loop) }
                }
                Action::Title => {
                    crate::title_card::show_boss(crate::title_card::BIGFLY, 0);
                    // The gates close: the body loops take the neighbours' stems' bytes for the fight.
                    crate::scene_sfx::fight_begin(false);
                }
                Action::StartBattle => {
                    unsafe { HK_GZ_WOKEN = HK_GZ_WOKEN.saturating_add(1) }
                    let started = boss.arena.hero_entered();
                    self.apply_battle_scene(started);
                    // `Start`: Battle Enemies 7 and an every-frame compare,
                    // which `Clearing` is. Its `Battle Control` has no `Kill
                    // Zombies` state, so the floor's husks keep walking.
                    boss.arena.set_enemies(gz::BATTLE_ENEMIES);
                    let counting = boss.arena.start_counting();
                    self.apply_battle_scene(counting);
                }
                // `Fly`'s ApplyMusicCue EnemyBattle, the Mawlek's cue too.
                Action::Music => crate::music::boss_track(crate::music::MAWLEK_TRACK),
                Action::Sound(sound) => sfx::play(match sound {
                    Sound::Startle => sfx::BIG_FLY_SNORE_STARTLE,
                    Sound::WallHit => sfx::BIG_FLY_WALL_HIT,
                    Sound::FinalHit => sfx::GRUZ_FINAL_HIT,
                    Sound::Gushing => sfx::GRUZ_GUSHING,
                    Sound::Explode => sfx::GRUZ_EXPLODE,
                    Sound::Gurgle1 => sfx::BIG_FLY_STOMACHE_PROBLEMS_1,
                    Sound::Gurgle2 => sfx::BIG_FLY_STOMACHE_PROBLEMS_2,
                    Sound::GurgleFinal => sfx::BIG_FLY_STOMACHE_PROBLEMS_FINAL_AND_EXPLODE,
                }),
                Action::Shake(gz::Shake::Average) => crate::camera::request(Shake::Average),
                Action::Shake(gz::Shake::Big) => crate::camera::request(Shake::Big),
                Action::Rumble(on) => boss.rumble = on,
                Action::Impact(side) => {
                    use hk_sim::gruzzer::Side;
                    let turn = match side {
                        Side::Down => 0,
                        Side::Right => 1,
                        Side::Up => 2,
                        Side::Left => 3,
                    };
                    impacts::gruz(self, turn);
                    unsafe { HK_GZ_IMPACTS = HK_GZ_IMPACTS.saturating_add(1) }
                }
                // The corpse's `Music` (the mixer to `Silent` over 2 s) and its
                // `Init`, which writes the arena's `Activated` at once.
                Action::Died => {
                    crate::music::boss_silence(120);
                    // The body loops are done: the neighbours' stems may load again.
                    crate::scene_sfx::fight_end();
                    crate::persist::set(crate::persist::Kind::BattleScene, self.scene, 0, 1);
                    unsafe {
                        HK_GZ_DEATHS = HK_GZ_DEATHS.saturating_add(1);
                        HK_GZ_KILL_CHEATS = crate::cheats::HK_CHEATS;
                    }
                }
                Action::Sting => crate::music::sting(crate::music::BOSS_DEFEAT_TRACK),
                Action::Blown => {
                    boss.separated = false;
                    boss.box_sprite = NO_BOX;
                    boss.grounded = false;
                    self.vy = 0;
                    unsafe { HK_GZ_BLOWN = HK_GZ_BLOWN.saturating_add(1) }
                }
                Action::Geo => unsafe { GZ_GEO = Some((self.scene, [self.x, self.y])) },
                Action::Burst => crate::camera::request(Shake::Average),
                Action::ReleaseFlies => {
                    unsafe { HK_GZ_RELEASED = HK_GZ_RELEASED.saturating_add(1) }
                    emit(RunnerEvent {
                        scene: self.scene,
                        source_id: self.source_id,
                        position: [self.x, self.y],
                        facing: boss.facing(),
                        kind: RunnerEventKind::ReleaseReserve,
                    });
                }
            }
        }
    }
    /// One 60 Hz step of Gruz Mother alive. Asleep it is one polygon test and
    /// the clip clock: nothing moves it (gravity 0, velocity 0).
    #[inline(never)]
    fn advance_gruz(
        &mut self,
        boss: &mut GruzRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::gruz_mother::{self as gz, Motion};
        use hk_sim::gruzzer::Side;
        boss.tick = boss.tick.saturating_add(1);
        if boss.controller.phase() == gz::Phase::Gone {
            return;
        }
        let hero = context.hero;
        if boss.controller.asleep() {
            let mut range = crate::gruz_art::GZ_RANGE;
            for p in range.iter_mut() {
                *p = [self.x + p[0], self.y + p[1]];
            }
            let hero_in_range = hk_sim::polygon_hits_box(&range, context.hero_body);
            let actions = boss.controller.tick(gz::Senses {
                position: [self.x, self.y],
                hero,
                hero_in_range,
                bonk: None,
                landed: false,
            });
            self.apply_gruz(boss, actions, emit);
            return;
        }
        let arena = boss.arena.tick();
        self.apply_battle_scene(arena);
        let (frame, changed) = boss.frame_box(spec.bounds);
        let b = boss.body(frame);
        let v = match boss.controller.motion() {
            Motion::Vector(v) => v,
            Motion::Polar { angle, speed } => crate::world::debris::rotate([speed, 0], angle),
        };
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: v[0].abs(),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        if !boss.separated || changed {
            // It sleeps where it was authored; the first step out resolves it
            // from any terrain it was placed into, and so does every frame
            // whose box grows into terrain (Box2D pushes a resized collider out).
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                if !boss.separated {
                    self.spawn_state = SpawnState::Blocked;
                    return;
                }
            }
            boss.separated = true;
            self.spawn_state = SpawnState::Ready;
        }
        let start = [body.x, body.y];
        body.vy = v[1];
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let moved = [body.x - start[0], body.y - start[1]];
        let blocked_x = moved[0] != v[0] / 60;
        let blocked_y = moved[1] != v[1] / 60;
        self.x = body.x - offset;
        self.y = body.y;
        let bonk = if blocked_y && v[1] > 0 {
            Some(Side::Up)
        } else if blocked_x && v[0] > 0 {
            Some(Side::Right)
        } else if blocked_y && v[1] < 0 {
            Some(Side::Down)
        } else if blocked_x && v[0] < 0 {
            Some(Side::Left)
        } else {
            None
        };
        let actions = boss.controller.tick(gz::Senses {
            position: [self.x, self.y],
            hero,
            hero_in_range: false,
            bonk,
            landed: false,
        });
        self.apply_gruz(boss, actions, emit);
        // The body's AudioSource (volume 1, the actor rolloff 39 to 50) while
        // it plays. Its rows come last in Crossroads_04's bank, so where the
        // bank had no room they are refused and nothing sounds.
        let body_loop = match boss.body_loop {
            GZ_LOOP_FLYING => Some(crate::scene_sfx::BIG_FLY_FLYING),
            GZ_LOOP_CHARGE => Some(crate::scene_sfx::BIG_FLY_CHARGE_LOOP),
            _ => None,
        };
        if let Some(event) = body_loop {
            crate::scene_sfx::loop_near(event, [self.x, self.y], 4096, 4096);
        }
    }
    /// The corpse hangs where the body died (its prefab has no Rigidbody2D);
    /// the burster it blows out falls on gravity 1 with ObjectBounce 0.5.
    fn advance_gruz_dead(
        &mut self,
        boss: &mut GruzRuntime,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::gruz_mother::{self as gz, Motion};
        boss.tick = boss.tick.saturating_add(1);
        let arena = boss.arena.tick();
        self.apply_battle_scene(arena);
        if boss.rumble {
            // sharedassets40:224 Steam to Blow, then :183 Gurg 3 to Spawn.
            if boss.controller.burster() {
                crate::camera::rumble_small();
            } else {
                crate::camera::rumble_medium();
            }
        }
        let phase = boss.controller.phase();
        if matches!(phase, gz::Phase::Gone | gz::Phase::Spawned) {
            return;
        }
        let still = gz::Senses {
            position: [self.x, self.y],
            ..gz::Senses::default()
        };
        if !boss.controller.burster() {
            let actions = boss.controller.tick(still);
            self.apply_gruz(boss, actions, emit);
            return;
        }
        let (frame, changed) = boss.frame_box(crate::gruz_art::GZ_BURSTER_BOX);
        let b = boss.body(frame);
        let Motion::Vector(v) = boss.controller.motion() else {
            return;
        };
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: v[0].abs(),
            gravity: gz::BURSTER_GRAVITY,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        if !boss.separated || changed {
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) && !boss.separated {
                return;
            }
            boss.separated = true;
        }
        let start = [body.x, body.y];
        body.vy = v[1];
        body.grounded = boss.grounded && v[1] <= 0;
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let moved_x = body.x - start[0];
        let blocked_x = moved_x != v[0] / 60;
        self.x = body.x - offset;
        self.y = body.y;
        // ObjectBounce: an entering contact faster than the threshold reflects
        // off it and keeps `bounceFactor` of the speed; slower, the contact
        // stops that axis (Box2D's friction ends the slide on the floor).
        let speed = distance_q16(v[0], v[1]);
        let fast = speed > gz::BURSTER_BOUNCE_THRESHOLD;
        let half = |value: i32| psx_math::int32::mul_shr_i32(value, gz::BURSTER_BOUNCE, 16);
        let landed = body.grounded && !boss.grounded;
        let mut next = [v[0], body.vy];
        if landed {
            next = if fast {
                [half(v[0]), -half(v[1])]
            } else {
                [0, 0]
            };
        } else if body.grounded {
            next = [0, 0];
        }
        if blocked_x {
            next[0] = if fast { -half(v[0]) } else { 0 };
        }
        boss.grounded = body.grounded && next[1] <= 0;
        boss.controller.set_velocity(next);
        let actions = boss.controller.tick(gz::Senses {
            landed: body.grounded,
            ..still
        });
        self.apply_gruz(boss, actions, emit);
    }
    /// The nail or a spell against the body. `Invincible` refuses it (the
    /// hero is not yet in `Battle Range`); asleep the first hit wakes it.
    #[inline(never)]
    fn strike_gruz(
        &mut self,
        boss: &mut GruzRuntime,
        spec: &ActorSpec,
        hits: &dyn Fn([i32; 4]) -> bool,
        damage: u16,
    ) -> (bool, Hit) {
        let (frame, _) = boss.frame_box(spec.bounds);
        let b = boss.body(frame);
        let sink = if boss.controller.sunk() {
            hk_sim::gruz_mother::SLAM_SINK
        } else {
            0
        };
        if !hits([
            self.x + b[0],
            self.y + b[1] - sink,
            self.x + b[2],
            self.y + b[3] - sink,
        ]) {
            return (false, Hit::Ignored);
        }
        let params = hk_sim::EnemyParams {
            health: hk_sim::gruz_mother::HEALTH,
            contact_damage: 0,
            evasion_ticks: hk_sim::gruz_mother::INVULNERABLE_TICKS,
            invincible: boss.controller.invincible(),
            damage_override: false,
        };
        let hit = self.health.strike(params, damage);
        if hit.landed() {
            unsafe { HK_GZ_HITS = HK_GZ_HITS.saturating_add(1) }
            let actions = if hit == Hit::Killed {
                boss.controller.die()
            } else {
                boss.controller.took_damage()
            };
            self.apply_gruz(boss, actions, &mut no_runner_event);
        }
        (true, hit)
    }
    /// One 60 Hz step of the False Knight and the arena it drives.
    ///
    /// Two very different costs, and `Phase::Dormant` is what keeps them apart.
    /// Until `BATTLE START` the source body hangs kinematic in the ceiling slab
    /// above the arena and the only thing running is `Battle Control`'s
    /// `Detect`, which is one box against the hero and nothing else: no solver,
    /// no terrain ray, no clip clock. That gate is load-bearing, because
    /// Crossroads_10 carried no actors at all before the boss and the frame is
    /// stall-bound.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn advance_false_knight(
        &mut self,
        boss: &mut FalseKnightRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::false_knight as fk;
        let ActorController::FalseKnight {
            trigger,
            barrel_clip,
            barrel_spawn_y,
            ..
        } = spec.controller
        else {
            panic!("False Knight runtime with other metadata")
        };
        if boss.controller.phase() == fk::Phase::Dormant {
            // `Detect`: the hero's collider entered the Battle Scene trigger.
            // The arena waits for the boss's art (a room whose stream is read after its gate): it is in place
            // long before a walk from the door gets here, so this holds the fight a moment at most.
            if overlap(trigger, context.hero_body) && fk_art_ready() {
                let started = boss.arena.hero_entered();
                // `Detect` arms once; a hero who walks back through the curtain
                // gets an empty list rather than a second count.
                if !started.is_empty() {
                    unsafe { HK_FK_TRIGGERED = HK_FK_TRIGGERED.saturating_add(1) }
                }
                // Only hero_entered can send BATTLE START. Run it before
                // CloseGates here, inside the guarded False Knight module.
                // Neither the resident corpse timer nor KillMinions can
                // start a fight, so those use only the common scene handler.
                if started.contains(hk_sim::boss::Action::StartBattle) {
                    let actions = boss.controller.battle_start();
                    self.apply_false_knight(boss, actions);
                }
                self.apply_battle_scene(started);
            }
            return;
        }
        let arena = boss.arena.tick();
        self.apply_battle_scene(arena);
        // The Head has a HealthManager of its own, so it has its own 0.15 s
        // invulnerability window; the caller only ticks the body's.
        boss.head.tick();
        boss.animation_tick = boss.animation_tick.saturating_add(1);
        boss.head_tick = boss.head_tick.saturating_add(1);
        if boss.death_head != 0 {
            boss.death_head_tick = boss.death_head_tick.saturating_add(1);
        }
        if boss.death_head == 1 {
            // The Death Head leaves the armour at floor height, so it slides
            // rather than falls: a wall a unit up stops it.
            let [x, y] = boss.death_head_at(self.x, self.y);
            let step = if boss.controller.facing_right() {
                1
            } else {
                -1
            } * crate::fk_art::FK_DEATH_HEAD_SPEED
                / 60;
            if segment_hits_terrain([x, y + ONE], [x + step, y + ONE], count, edge) {
                boss.death_head = 2;
            } else {
                boss.death_head_travel += step;
            }
        }
        // The death tail (`boss_fx`): the camera holds the Death Head in frame while it is out; the armour
        // bleeds every 12 ticks of `Steam` and bursts as `Blow` opens it. The head's y is the floor's: the
        // body's origin is its middle.
        let head = boss.death_head_at(self.x, self.y);
        if boss.death_head != 0 {
            crate::camera::frame_x(head[0]);
        }
        if boss.death_head == 1 && boss.death_head_tick == 1 {
            crate::boss_fx::request(crate::boss_fx::BURST, self.x, head[1], self.scene);
        } else if boss.controller.phase() == hk_sim::false_knight::Phase::Dying(1)
            && boss.animation_tick % 12 == 0
        {
            crate::boss_fx::request(crate::boss_fx::BLEED, self.x, head[1], self.scene);
        }
        let b = self.local_bounds(spec);
        let offset = b[0] + (b[2] - b[0]) / 2;
        let p = Params {
            speed: boss.vx.abs(),
            // SetGravity2dScale against the installed Physics2DSettings gravity.
            gravity: psx_math::int32::mul_shr_i32(60 * ONE, boss.gravity, 16),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        if !boss.separated {
            // `Start Fall` turns gravity on while the body is still inside the
            // ceiling slab it is authored in. The source body is not solved
            // against terrain; this one is, so it is separated once here, with
            // the same resolution every other actor spawns through.
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                self.spawn_state = SpawnState::Blocked;
                return;
            }
            boss.separated = true;
            self.spawn_state = SpawnState::Ready;
            unsafe { HK_FK_DROPPED = HK_FK_DROPPED.saturating_add(1) }
        }
        if !boss.kinematic {
            body.step_near(p, boss.vx.signum(), false, count, edge, edge_columns());
        }
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
        let phase = boss.controller.phase();
        // Only the states that read a sense pay for it. `Walls Check` is a
        // one-shot state the source enters out of `Determine Jump` (and `Walls Check 2`, out of `S Antic`), which only
        // `Move Choice` reaches and only `Idle` reaches that; `JA Fall` is the
        // one place the 9.5-unit fall ray is read; and `GetDistance` is read by
        // `Move Choice` and by `Run`. Casting all three every tick would put
        // three passes over the view's terrain on a stall-bound frame.
        let idle = phase == fk::Phase::Idle;
        let walls = boss.controller.casts_walls();
        let falling = matches!(phase, fk::Phase::JumpAttackAir | fk::Phase::DeathAir);
        let distance = if idle || phase == fk::Phase::Run {
            distance_q16(context.hero[0] - self.x, context.hero[1] - self.y)
        } else {
            0
        };
        let senses = fk::Senses {
            self_x: self.x,
            hero_x: context.hero[0],
            distance,
            velocity_y: body.vy,
            velocity_x: boss.vx,
            grounded: body.grounded,
            wall_left: walls
                && segment_hits_terrain(
                    [self.x, self.y],
                    [self.x - fk::WALL_RAY_DISTANCE, self.y],
                    count,
                    edge,
                ),
            wall_right: walls
                && segment_hits_terrain(
                    [self.x, self.y],
                    [self.x + fk::WALL_RAY_DISTANCE, self.y],
                    count,
                    edge,
                ),
            ground_below: falling
                && segment_hits_terrain(
                    [self.x, self.y],
                    [self.x, self.y - fk::FALL_RAY_DISTANCE],
                    count,
                    edge,
                ),
        };
        let actions = boss.controller.tick(senses);
        let wave = actions.iter().find_map(|a| match a {
            fk::Action::Shockwave { right, .. } => Some(right),
            _ => None,
        });
        self.apply_false_knight(boss, actions);
        // level48:256 holds RumblingMed from Run to JA Check Hero Pos
        // (or Stun Start), and again from Steam through Ready until Blow.
        if matches!(boss.controller.phase(), fk::Phase::Run | fk::Phase::Dying(1..=2)) {
            crate::camera::rumble_medium();
        }
        // The one exit that reaches `FK Barrel Summon`. The other two write the
        // boss back on a nail hit and on the arena's own countdown, and neither
        // source path sends SUMMON from either of those.
        if boss.summon != 0 {
            let spawns = core::mem::take(&mut boss.summon);
            emit(RunnerEvent {
                scene: self.scene,
                source_id: self.source_id,
                position: [self.x, self.y],
                facing: self.walk.direction,
                kind: RunnerEventKind::Summon {
                    spawns,
                    spawn_y: barrel_spawn_y,
                    barrel_clip,
                },
            });
        }
        // `S Attack Recover` spawns the wave at `Shockwave X Origin` ahead of
        // the body and `FK_WAVE_ORIGIN_Y` below its transform, in world units:
        // SpawnObjectFromGlobalPool adds the offset to the spawn point unscaled.
        if let Some(right) = wave {
            let dir = if right { 1 } else { -1 };
            emit(RunnerEvent {
                scene: self.scene,
                source_id: self.source_id,
                position: [
                    self.x + dir * fk::SHOCKWAVE_X_ORIGIN,
                    self.y + crate::fk_art::FK_WAVE_ORIGIN_Y,
                ],
                facing: dir,
                kind: RunnerEventKind::Shockwave,
            });
        }
    }
    /// One 60 Hz step of the Baldur: FSM tick from last frame's contacts, then
    /// the gravity body (scale 0.8) moves at the held x velocity and the
    /// Recoil displacement, and this frame's wall/ground contacts are kept.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_baldur(
        &mut self,
        roller: &mut BaldurRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::baldur::Action;
        use hk_sim::runner_senses as q;
        roller.animation_tick = roller.animation_tick.saturating_add(1);
        let b = spec.bounds;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let pos = [self.x, self.y];
        // Alert Range New: 21.14 x 1.9 trigger box at y +0.31 against the hero body.
        let hb = context.hero_body;
        let alert = [
            pos[0] - 692715,
            pos[1] - 41943,
            pos[0] + 692715,
            pos[1] + 82575,
        ];
        let in_alert_range =
            alert[0] <= hb[2] && alert[2] >= hb[0] && alert[1] <= hb[3] && alert[3] >= hb[1];
        let can_see_hero = match q::line_of_sight(pos, context.hero, in_alert_range, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Baldur LOS outside validated coordinates"),
        };
        let actions = match baldur_tree_tick(roller, pos, context.hero, in_alert_range, can_see_hero, self.vy, self.grounded) {
            Some(actions) => actions,
            None => roller.controller.tick(hk_sim::baldur::Senses {
                actor_x: self.x,
                hero_x: context.hero[0],
                can_see_hero,
                wall: roller.wall,
                grounded: self.grounded,
            }),
        };
        for action in actions.iter() {
            match action {
                Action::VelocityX(v) => roller.vx = v,
                Action::Velocity(v) => {
                    roller.vx = v[0];
                    self.vy = v[1];
                    self.grounded = false;
                }
                Action::Play(clip) => {
                    // `Start` and `Stop` play `roller_curl` on the AudioSource.
                    if matches!(clip, hk_sim::baldur::Clip::Start | hk_sim::baldur::Clip::Stop) {
                        crate::scene_sfx::play_at(crate::scene_sfx::ROLLER_CURL, pos);
                    }
                    roller.clip = clip;
                    roller.animation_tick = 0;
                }
                Action::Facing(f) => self.walk.direction = f,
            }
        }
        // `Left or right?` keys `roller_rolling` until `Stop` or a `Collide *`, which plays `roller_hit_wall`.
        if roller.rolling() {
            rolling(pos, 0);
        }
        let was_wall = roller.wall;
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        let mut p = Params {
            speed: roller.vx.abs(),
            gravity: 48 * ONE,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        if self.spawn_state == SpawnState::Pending {
            if !hk_sim::resolve_actor_spawn(&mut body, p, count, edge) {
                self.spawn_state = SpawnState::Blocked;
                return;
            }
            self.spawn_state = SpawnState::Ready;
        }
        let old_x = body.x;
        body.step_near(p, roller.vx.signum(), false, count, edge, edge_columns());
        roller.wall = roller.vx != 0 && body.x != old_x + roller.vx / 60;
        if roller.wall && !was_wall {
            crate::scene_sfx::play_at(crate::scene_sfx::ROLLER_HIT_WALL, pos);
        }
        // Recoil.UpdatePhysics Translates the transform: the body's own velocity and its ground contact are the
        // roll's, taken before the Recoil displacement, so a Baldur struck in the air goes on falling.
        self.vy = body.vy;
        self.grounded = body.grounded;
        recoil_step!(self, body, p, count, edge, vertical, no_gravity);
        self.x = body.x - offset;
        self.y = body.y;
    }
    /// One 60 Hz step of the Aspid: senses (alert circle plus sight, unalert
    /// circle, clear ray), FSM tick, gravity-free body against terrain, recoil.
    /// One 60 Hz step of the Blocker, which is three box overlaps and a clip.
    ///
    /// `CheckAlertRangeByName` reads an `AlertRange` child, and `AlertRange`
    /// is driven by `PlayMakerTriggerStay` on the child's own trigger box, so
    /// the sense is the hero's collider against that box. All three boxes are
    /// `hk_sim::blocker` constants in the actor's own frame, reflected for an
    /// unmirrored (left-facing) placement; `host/blocker.py` proves the
    /// authored boxes against them before a placement is admitted.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_blocker(
        &mut self,
        blocker: &mut BlockerRuntime,
        spec: &ActorSpec,
        room: &Room,
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::blocker::Action;
        blocker.animation_tick = blocker.animation_tick.saturating_add(1);
        let at = |b: [i32; 4]| {
            overlap(
                [self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]],
                context.hero_body,
            )
        };
        let [alert, attack, unalert] = blocker.controller.boxes();
        let senses = hk_sim::blocker::Senses {
            in_alert_range: at(alert),
            in_attack_range: at(attack),
            in_unalert_range: at(unalert),
            completed: blocker.completed(spec, room),
            can_roller: crate::blocker_roller::can_spawn(),
        };
        let actions = blocker
            .controller
            .tick(senses, |r| BlockerRuntime::sample(&mut blocker.rng, r));
        let ActorController::Blocker {
            shot_clip,
            impact_clip,
            ..
        } = spec.controller
        else {
            panic!("Blocker runtime with other metadata")
        };
        {
            use crate::scene_sfx as sfx;
            use hk_sim::blocker::Clip;
            // `Open` and `Close`/`Sleep 1` (the Close1 clip) play their one-shots; `Fire`, whichever branch, one of two spits.
            for action in actions.iter() {
                // Compares, not a `match`: a jump table cannot sit in a module (host/code_modules.py rule 2).
                let event = if let Action::Play(a) = action {
                    if a.clip == Clip::Open {
                        sfx::BLOCKER_OPEN
                    } else if a.clip == Clip::Close1 {
                        sfx::BLOCKER_CLOSE
                    } else {
                        sfx::Sfx::MAX
                    }
                } else {
                    sfx::Sfx::MAX - 1
                };
                if event == sfx::Sfx::MAX - 1 {
                    sfx::play_any_at(&[sfx::BLOCKER_SPIT, sfx::BLOCKER_SPIT_B], [self.x, self.y]);
                } else if event != sfx::Sfx::MAX {
                    sfx::play_at(event, [self.x, self.y]);
                }
            }
        }
        for action in actions.iter() {
            match action {
                Action::Play(a) => {
                    blocker.animation_tick = 0;
                    // `Close2` and `Sleep 2`.
                    if a.clip == hk_sim::blocker::Clip::Close2 {
                        crate::hit_fx::throw(&grains::BLOCKER_CLOSE, [self.x, self.y], -self.walk.direction, 0);
                    }
                }
                Action::Fire { offset, velocity } => emit(RunnerEvent {
                    scene: self.scene,
                    source_id: self.source_id,
                    position: [self.x, self.y],
                    facing: self.walk.direction,
                    kind: RunnerEventKind::Fire {
                        velocity,
                        offset,
                        goop: true,
                        shot_clip,
                        impact_clip,
                    },
                }),
                Action::Roller { offset, velocity } => emit(RunnerEvent {
                    scene: self.scene,
                    source_id: self.source_id,
                    position: [self.x, self.y],
                    facing: self.walk.direction,
                    kind: RunnerEventKind::Roller { velocity, offset },
                }),
            }
        }
    }
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_aspid(
        &mut self,
        aspid: &mut AspidRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::aspid::Action;
        use hk_sim::runner_senses as q;
        let (enabled, animation_start) = hk_sim::aspid::activation_step(
            &mut aspid.activation, [context.camera[0], context.camera[1]], self.bounds(spec),
            if self.scene == 9 && self.source_id == 4166 { 1 }
                else if self.source_id == 5315 { 3 } else { 2 },
        );
        if animation_start { aspid.animation_tick = 0; }
        else if aspid.activation == 0 { aspid.animation_tick = aspid.animation_tick.saturating_add(1); }
        let pos = [self.x, self.y];
        // Its AudioSource loops `spitter_fly_loop` while the FSMActivator has it on.
        if enabled {
            crate::scene_sfx::loop_near(crate::scene_sfx::SPITTER_FLY_LOOP, pos, 4096, 4096);
        }
        let hb = context.hero_body;
        let dx = pos[0].clamp(hb[0], hb[2]) - pos[0];
        let dy = pos[1].clamp(hb[1], hb[3]) - pos[1];
        const ALERT: i32 = 511463; // 7.804
        const UNALERT: i32 = 792986; // 12.1
        let in_alert = hk_sim::fixed::within(dx, dy, ALERT);
        let in_unalert = hk_sim::fixed::within(dx, dy, UNALERT);
        let sight = |gate: bool| match q::line_of_sight(pos, context.hero, gate, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Aspid LOS outside validated coordinates"),
        };
        let clear = sight(true);
        let senses = hk_sim::aspid::Senses {
            position: pos,
            hero: context.hero,
            can_see_hero: in_alert && clear,
            in_unalert_range: in_unalert && clear,
            sight_clear: clear,
        };
        // The tree plays `Fire`'s sound itself (`Action::Sound`); for the controller its caller does.
        let (actions, tree) = if !enabled {
            (hk_sim::aspid::Actions::new(), false)
        } else if let Some(actions) = aspid_tree_tick(aspid, pos, context, clear, in_alert, in_unalert) {
            (actions, true)
        } else {
            (aspid.controller.tick(senses), false)
        };
        let ActorController::Aspid {
            shot_clip,
            impact_clip,
            ..
        } = spec.controller
        else {
            panic!("Aspid runtime with other metadata")
        };
        for action in actions.iter() {
            match action {
                Action::Play(clip, tick) => {
                    aspid.clip = clip;
                    aspid.animation_tick = tick;
                }
                Action::Facing(f) => self.walk.direction = f,
                Action::Fire(velocity) => {
                    // `spitter` Fire's one shot and, for the controller, its sound (the Fat Fly
                    // throws the same bullet with a sound of its own, which no bank carries yet).
                    if !tree {
                        crate::scene_sfx::play(crate::scene_sfx::ASPID_SPIT);
                    }
                    crate::hit_fx::spit(pos, velocity);
                    emit(RunnerEvent {
                        scene: self.scene,
                        source_id: self.source_id,
                        position: pos,
                        facing: self.walk.direction,
                        kind: RunnerEventKind::Fire {
                            velocity,
                            offset: [0; 2],
                            goop: false,
                            shot_clip,
                            impact_clip,
                        },
                    })
                }
                Action::Sound(clip, pitch) => critter_sound(clip, pitch, pos),
                Action::Velocity(_) => {}
            }
        }
        let v = self.fly_body(spec, aspid.velocity(), count, edge);
        aspid.controller.settle(v);
    }
    /// The gravity-free dynamic body the Vengefly, the Aspid, the Hatcher and its babies share: the bounded solver
    /// carries `v` against the resident terrain, then the Recoil displacement if one is due. Returns what terrain left of
    /// `v`, for the controller to steer from.
    fn fly_body(
        &mut self,
        spec: &ActorSpec,
        v: [i32; 2],
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> [i32; 2] {
        let b = spec.bounds;
        let offset = b[0] + (b[2] - b[0]) / 2;
        let mut body = Player::spawn(self.x + offset, self.y);
        let mut p = Params {
            speed: v[0].abs(),
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        body.vy = v[1];
        body.step_near(p, v[0].signum(), false, count, edge, edge_columns());
        let left = hk_sim::fixed::stopped(v, [body.x - (self.x + offset), body.y - self.y]);
        recoil_step!(self, body, p, count, edge, vertical);
        self.x = body.x - offset;
        self.y = body.y;
        left
    }
    /// One 60 Hz step of the Hatcher: the `alert_range` sense (the 7.804 circle
    /// and an unobstructed line), the FSM tick, then the shared flying body.
    /// A `Release` leaves as an event because the baby that answers it is
    /// another actor in the same pool, which this borrow cannot reach.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_hatcher(
        &mut self,
        hatcher: &mut HatcherRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::hatcher::Action;
        use hk_sim::runner_senses as q;
        let (enabled, animation_start) = hk_sim::aspid::activation_step(
            &mut hatcher.activation, [context.camera[0], context.camera[1]], self.bounds(spec), 2,
        );
        if !enabled {
            self.fly_body(spec, [0; 2], count, edge);
            return;
        }
        if animation_start { hatcher.animation_tick = 0; }
        else if hatcher.activation == 0 { hatcher.animation_tick = hatcher.animation_tick.saturating_add(1); }
        let pos = [self.x, self.y];
        let hb = context.hero_body;
        let dx = pos[0].clamp(hb[0], hb[2]) - pos[0];
        let dy = pos[1].clamp(hb[1], hb[3]) - pos[1];
        const ALERT: i32 = hk_sim::hatcher::ALERT_RADIUS as i32;
        let in_alert = hk_sim::fixed::within(dx, dy, ALERT);
        let clear = match q::line_of_sight(pos, context.hero, true, count, edge) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Hatcher LOS outside validated coordinates"),
        };
        let senses = hk_sim::hatcher::Senses {
            position: pos,
            hero: context.hero,
            alert_range: in_alert && clear,
            cage_children: context.cage_children,
        };
        // Its AudioSource loops `hatcher_fly_loop`; `Fire` plays `hatcher_give_birth` as it releases a baby: the tree asks
        // for it (`Action::Sound`, at its player's drawn pitch), the controller's caller plays it with the release.
        crate::scene_sfx::loop_near(crate::scene_sfx::HATCHER_FLY_LOOP, [self.x, self.y], 4096, 4096);
        let (actions, tree) = match hatcher_tree_tick(hatcher, pos, context, in_alert) {
            Some(actions) => (actions, true),
            None => (hatcher.controller.tick(senses), false),
        };
        for action in actions.iter() {
            if let Action::Release { .. } = action {
                if !tree {
                    crate::scene_sfx::play_at(crate::scene_sfx::HATCHER_GIVE_BIRTH, [self.x, self.y]);
                }
            }
            match action {
                Action::Play(clip, tick) => {
                    hatcher.clip = clip;
                    hatcher.animation_tick = tick;
                }
                Action::Facing(f) => self.walk.direction = f,
                Action::Release { position, velocity } => emit(RunnerEvent {
                    scene: self.scene,
                    source_id: self.source_id,
                    position,
                    facing: self.walk.direction,
                    kind: RunnerEventKind::Release { velocity },
                }),
                Action::Sound(clip, pitch) => critter_sound(clip, pitch, [self.x, self.y]),
                Action::Velocity(_) => {}
            }
        }
        let v = self.fly_body(spec, hatcher.velocity(), count, edge);
        hatcher.controller.settle(v);
    }
    /// One 60 Hz step of a released baby. A parked one never reaches here: the
    /// tick skips it before the terrain its cage sits outside is even resolved.
    // Its own function so the family can stream as a code module.
    #[inline(never)]
    fn advance_baby(
        &mut self,
        baby: &mut BabyRuntime,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        context: RunnerContext,
    ) {
        use hk_sim::hatcher::BabyAction;
        baby.animation_tick = baby.animation_tick.saturating_add(1);
        let actions = match baby_tree_tick(baby, [self.x, self.y], context) {
            Some(actions) => actions,
            None => baby.controller.tick([self.x, self.y], context.hero),
        };
        for action in actions.iter() {
            match action {
                BabyAction::Facing(f) => self.walk.direction = f,
                BabyAction::Velocity(_) => {}
            }
        }
        let v = self.fly_body(spec, baby.velocity(), count, edge);
        baby.controller.settle(v);
    }
    fn runner_senses(
        &self,
        runner: &RunnerRuntime,
        spec: &ActorSpec,
        room: &Room,
        context: RunnerContext,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::runner::Senses {
        use hk_sim::runner_senses as q;
        let pos = [self.x, self.y];
        let ActorController::Runner { alert, .. } = spec.controller else {
            panic!("Runner senses without Runner metadata")
        };
        // Body and alert boxes come from the placement (facing-left frame); the
        // level37 Runner shape is `Shape::RUNNER`.
        let shape = q::Shape::from_placement(spec.bounds, alert, self.initial_direction as i32);
        let expected =
            q::body_bounds_of(shape, pos, runner.facing()).expect("Runner bounds");
        assert_eq!(
            self.bounds(spec),
            expected,
            "unsupported Runner collider variant"
        );
        let in_alert_range =
            q::alert_overlap_of(shape, pos, context.hero_body).expect("Runner alert bounds");
        let can_see_hero = match q::line_of_sight_near(
            pos,
            context.hero,
            in_alert_range,
            count,
            edge,
            edges_near,
        ) {
            Ok(value) => value,
            // Coincident transform points have no proven Physics2D equivalent;
            // conservatively suppress sight (TOOK DAMAGE still reacts).
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Runner LOS outside validated coordinates"),
        };
        let probes = q::walker_queries_near(
            shape,
            pos,
            runner.facing(),
            count,
            edge,
            edges_near,
        )
        .expect("Runner Sweep outside validated coordinates");
        hk_sim::runner::Senses {
            camera_in_start_range: hk_sim::runner::camera_in_start_range(
                context.camera,
                [self.x, self.y, 66],
            ),
            hero_x: context.hero[0],
            actor_x: self.x,
            in_alert_range,
            can_see_hero,
            wall: probes.wall,
            floor_ahead: probes.floor_ahead,
            completed: runner.completed(spec, room),
            grounded: self.grounded,
        }
    }
    /// The Zombie Shield's senses, which are the Runner's: the same `Walker`
    /// Sweep pair, the same `LineOfSightDetector`, and one `AlertRange` that
    /// both the Walker's turn-to-face-hero and `ZombieShieldControl` read.
    fn shield_senses(
        &self,
        shield: &ZombieShieldRuntime,
        spec: &ActorSpec,
        room: &Room,
        context: RunnerContext,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::zombie_shield::Senses {
        use hk_sim::runner_senses as q;
        let pos = [self.x, self.y];
        let ActorController::ZombieShield { attack, .. } = spec.controller else {
            panic!("Zombie Shield senses without Zombie Shield metadata")
        };
        let shape = q::Shape::from_placement(spec.bounds, attack, self.initial_direction as i32);
        let facing = shield.controller.facing();
        let expected = q::body_bounds_of(shape, pos, facing).expect("Zombie Shield bounds");
        assert_eq!(
            self.bounds(spec),
            expected,
            "unsupported Zombie Shield collider variant"
        );
        let in_attack_range =
            q::alert_overlap_of(shape, pos, context.hero_body).expect("Zombie Shield alert bounds");
        let can_see_hero = match q::line_of_sight_near(
            pos,
            context.hero,
            in_attack_range,
            count,
            edge,
            edges_near,
        ) {
            Ok(value) => value,
            Err(q::QueryError::ZeroLengthSight) => false,
            Err(_) => panic!("Zombie Shield LOS outside validated coordinates"),
        };
        let probes = q::walker_queries_with(shape, pos, facing, count, edge, edges_near, false)
            .expect("Zombie Shield Sweep outside validated coordinates");
        hk_sim::zombie_shield::Senses {
            camera_in_start_range: hk_sim::runner::camera_in_start_range(
                context.camera,
                [self.x, self.y, 66],
            ),
            position: pos,
            hero: context.hero,
            in_attack_range,
            can_see_hero,
            wall: probes.wall,
            floor_ahead: probes.floor_ahead,
            completed: shield.completed(spec, room),
        }
    }
    /// Recoil's global RECOIL HORIZONTAL for the Runner, after TOOK DAMAGE: the tree's (with the Walker's probes) when it
    /// drives, else the controller's (dev builds; a retail build calls the controller directly).
    #[cfg(feature = "dev-ram-8m")]
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn horizontal_recoil(
        &self,
        runner: &mut RunnerRuntime,
        senses: hk_sim::runner::Senses,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::runner::Actions {
        if runner.tree.is_some() {
            if !crate::modules::require_all(crate::modules::FSM3_WALKERS) {
                return hk_sim::runner::Actions::default();
            }
            let probes = self.walker_probes(spec, count, edge);
            return runner.tree.and_then(walker_trees::get).map(|t| t.horizontal_recoil(senses, probes)).unwrap_or_default();
        }
        runner.controller.horizontal_recoil(senses, |w, e| RunnerRuntime::choose(&mut runner.rng, w, e))
    }
    /// One tick of the Walker family's tree in place of the controller (dev builds, host/walker_families.json). Nothing
    /// happens while the room's action modules are not resident.
    #[cfg(feature = "dev-ram-8m")]
    #[inline(never)] // keeps the approved guarded module call in this caller (host/module_edges.json)
    fn step_walker_tree(
        &self,
        runner: &mut RunnerRuntime,
        senses: hk_sim::runner::Senses,
        spec: &ActorSpec,
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::runner::Actions {
        if !crate::modules::require_all(crate::modules::FSM3_WALKERS) {
            return hk_sim::runner::Actions::default();
        }
        let probes = self.walker_probes(spec, count, edge);
        // SAFETY: the simulation is single-threaded; nothing else writes the counter.
        unsafe {
            HK_WALKER_TREE_TICKS = HK_WALKER_TREE_TICKS.wrapping_add(1);
        }
        runner.tree.and_then(walker_trees::get).map(|t| t.step(senses, probes)).unwrap_or_default()
    }
    #[cfg(not(feature = "dev-ram-8m"))]
    fn step_walker_tree(
        &self,
        _: &mut RunnerRuntime,
        _: hk_sim::runner::Senses,
        _: &ActorSpec,
        _: usize,
        _: &impl Fn(usize) -> [i32; 4],
    ) -> hk_sim::runner::Actions {
        hk_sim::runner::Actions::default()
    }
    /// The Walker's two Sweep probes for each facing (left, right): an action can turn the Walker between these queries
    /// and its next check, so both are taken. The body box is the one the placement shows at that facing.
    #[cfg(feature = "dev-ram-8m")]
    fn walker_probes(&self, spec: &ActorSpec, count: usize, edge: &impl Fn(usize) -> [i32; 4]) -> hk_sim::walker_fsm::Probes {
        use hk_sim::runner_senses as q;
        let ActorController::Runner { alert, .. } = spec.controller else {
            panic!("Walker probes without Runner metadata")
        };
        let shape = q::Shape::from_placement(spec.bounds, alert, self.initial_direction as i32);
        let mut probes = hk_sim::walker_fsm::Probes::default();
        for (k, facing) in [-1, 1].into_iter().enumerate() {
            let found = q::walker_queries_near(shape, [self.x, self.y], facing, count, edge, edges_near)
                .expect("Runner Sweep outside validated coordinates");
            probes.wall[k] = found.wall;
            probes.floor_ahead[k] = found.floor_ahead;
        }
        probes
    }
    fn emit_runner(&self, kind: RunnerEventKind, emit: &mut impl FnMut(RunnerEvent)) {
        emit(RunnerEvent {
            scene: self.scene,
            source_id: self.source_id,
            position: [self.x, self.y],
            facing: self.walk.direction,
            kind,
        });
    }
    /// The walking husks' particles and the attack sounds the Runner bank does not carry: `Lunge` keeps its dust going until `Cooldown`, the Mossman's roll throws leaves for its
    /// system's 0.3 s, and the Leaper's landing throws dust once.
    #[inline(never)]
    fn runner_grains(&self, runner: &RunnerRuntime) {
        use hk_sim::runner::{Attack, Clip, Params};
        let at = [self.x, self.y];
        let Some(clip) = runner.animation().map(|a| a.clip) else { return };
        match runner.controller.attack_kind() {
            Attack::Leap { .. } if clip == Clip::Cooldown && runner.animation_tick == 0 => {
                crate::hit_fx::throw(&grains::LEAPER_LAND, at, -runner.facing(), 0)
            }
            Attack::SwipeCalm if clip == Clip::Lunge && runner.animation_tick < grains::MOSSMAN_ROLL_TICKS => {
                if runner.animation_tick == 0 {
                    crate::scene_sfx::play_at(crate::scene_sfx::MOSSMAN_ROLL_ATTACK, at);
                }
                crate::hit_fx::stream(&grains::MOSSMAN_ROLL, at, -runner.facing(), 0)
            }
            // `Attack Antic`'s and `Attack`'s.
            Attack::Gas { .. } if clip == Clip::Anticipate && runner.animation_tick == 0 => {
                crate::scene_sfx::play_at(crate::scene_sfx::MOSSMAN_SHAKER_EXPLODE_PREPARE, at)
            }
            Attack::Gas { .. } if runner.controller.gas_age() == Some(0) => {
                crate::scene_sfx::play_at(crate::scene_sfx::ZOMBIE_FUNGUS_A_EXPLODE, at)
            }
            Attack::Swipe if clip == Clip::Lunge => {
                let slow = runner.controller.lunge_speed() <= Params::RUNNER.lunge_speed;
                crate::hit_fx::stream(if slow { &grains::RUNNER_DUST } else { &grains::BARGER_DUST }, at, -runner.facing(), 0)
            }
            _ => {}
        }
    }
    fn apply_runner_actions(
        &mut self,
        runner: &mut RunnerRuntime,
        actions: hk_sim::runner::Actions,
        emit: &mut impl FnMut(RunnerEvent),
    ) {
        use hk_sim::runner::Action;
        self.walk.direction = runner.facing();
        for action in actions.iter() {
            let kind = match action {
                Action::Play(_) => {
                    runner.animation_tick = 0;
                    continue;
                }
                Action::Velocity { x, y } => {
                    if let Some(x) = x {
                        runner.vx = x;
                    }
                    if let Some(y) = y {
                        self.vy = y;
                    }
                    continue;
                }
                Action::AudioStop => RunnerEventKind::AudioStop,
                Action::AudioPlay => if runner.controller.attack_kind()==hk_sim::runner::Attack::SwipeCalm {RunnerEventKind::MossmanAudioPlay}else{RunnerEventKind::AudioPlay},
                Action::ChaseSound => {
                    // Preserve the first overwritten pitch draw, then the actual
                    // .85..1.15 pitch and equal-weight clip selection. This is a
                    // deterministic per-actor RNG, not Unity global RNG parity.
                    let _overwritten_pitch = RunnerRuntime::draw(&mut runner.rng);
                    if runner.controller.attack_kind()==hk_sim::runner::Attack::SwipeCalm {
                        let pitch_q16=72090+(RunnerRuntime::draw(&mut runner.rng)%6554) as i32;
                        let variant=(RunnerRuntime::draw(&mut runner.rng)%3) as u8;
                        RunnerEventKind::MossmanChaseSound{pitch_q16,variant}
                    }else {
                        let pitch_q16 = 55706 + (RunnerRuntime::draw(&mut runner.rng) % 19661) as i32;
                        let variant = (RunnerRuntime::draw(&mut runner.rng) >> 31) as u8;
                        RunnerEventKind::ChaseSound { pitch_q16, variant }
                    }
                }
                Action::DustStart => RunnerEventKind::DustStart,
                Action::DustStop => RunnerEventKind::DustStop,
                Action::Turn(_) => continue, // controller/clip/facing own the turn
            };
            self.emit_runner(kind, emit);
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Events {
    pub wall_break: Option<crate::world::SecretEvent>,
    pub hits: u16,
    pub kills: u16,
    pub hurt: Hurt,
    /// SOUL taken by a Dream Nail slash this tick, summed over the actors hit.
    pub dream_soul: u16,
    /// Of `hits`, the ones Thorns of Agony's strike made.
    pub thorn_hits: u16,
    /// Of `hits` and `kills`, the ones a Glowing Womb hatchling made (the shared path; a boss's own counts them as hits).
    pub womb_hits: u16,
    pub womb_kills: u16,
    /// How the last of `kills` died: the shake and the sound's pitch.
    pub death: crate::hit_fx::Death,
    /// Hits an enemy's `HealthManager.Invincible` turned with its effect on.
    pub blocked: u16,
}
// The pieces of an enemy's answer to the Knight that every family shares (shared/hk-sim
// components.rs holds the rest): each family tests its own boxes, then calls these.
impl Events {
    /// `DamageHero`: the Knight takes `damage` from an enemy standing at `actor_x`, knocked away from it.
    fn damage_hero(
        &mut self,
        vitals: &mut Vitals,
        cheats: crate::cheats::Settings,
        player: &Player,
        actor_x: i32,
        damage: u16,
    ) {
        let direction = if player.x < actor_x { -1 } else { 1 };
        let hurt = cheats.hurt(
            vitals,
            crate::VITAL_PARAMS,
            damage,
            direction,
            false,
            player.ignores_contact(),
        );
        if hurt != Hurt::Ignored {
            self.hurt = hurt;
        }
    }
    /// `EnemyDreamnailReaction`: a live Dream Nail slash over `hurt_box` pays the actor's SOUL once.
    fn dream_reaction(&mut self, taken: &mut bool, soul: u8, attacks: &HeroAttacks, hurt_box: [i32; 4]) {
        for slash in attacks.of(Class::Dream) {
            if soul != 0 && !*taken && slash.hits(hurt_box) {
                *taken = true;
                self.dream_soul = self.dream_soul.saturating_add(soul.into());
            }
        }
    }
}
/// NailSlash's answer to a strike that reached a target: the recoil and pogo the Knight takes.
/// `HealthManager.Invincible` where preventInvincibleEffect is off: `Block Hit` spawned on the side of the body the blow
/// met, opening back toward the Knight, and its `sword_hit_reject`.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn block_hit(actor: &Actor, spec: &ActorSpec, cardinal: u8, player: &Player) {
    let [left, bottom, right, top] = actor.bounds(spec);
    let at = match cardinal {
        0 => [left, player.y],
        1 => [player.x, bottom.max(player.y)],
        2 => [right, player.y],
        _ => [player.x, top.min(player.y)],
    };
    crate::scene_sfx::nail_reject([actor.x, actor.y]);
    crate::fx::raise(actor.scene, crate::fx::TINK | usize::from(cardinal), at);
}
/// Shared by the level45 Mawlek and the Greenpath knights. Spike Hit
/// Effect (resources.assets:20550) and DamageHero use the same blade.
#[inline(never)]
fn blade_contact(
    blade: &[[i32; 2]],
    body: [i32; 4],
    slash: Option<&hk_sim::HeroHit>,
    player: &mut Player,
    scale: i32,
    parried: &mut bool,
) -> (bool, bool) {
    let parry = !*parried && slash.is_some_and(|hit| crate::clash::overlaps(blade, hit, player, scale));
    if parry {
        *parried = true;
        crate::nail_parry(player);
    }
    (hk_sim::polygon_hits_box(blade, body), parry)
}

fn nail_answer(vitals: &Vitals, response: &mut hk_sim::NailResponse, attacks: &HeroAttacks, player: &mut Player) {
    if let (true, Some(hit)) = (vitals.can_control(), attacks.slash()) {
        response.contact(crate::hero_params::nail_response(), hit.kind, hit.facing, player);
    }
}
/// Waves started, members landed and members counted dead by a waves arena.
#[no_mangle]
pub static mut HK_ARENA_WAVES: u32 = 0;
#[no_mangle]
pub static mut HK_ARENA_LANDED: u32 = 0;
#[no_mangle]
pub static mut HK_ARENA_WAVE_DEATHS: u32 = 0;
/// Wave members that landed in the slot of a dead actor because every slot was taken
/// (`land_member`'s guard).
#[no_mangle]
pub static mut HK_ARENA_EVICTIONS: u32 = 0;
/// A wave member waiting to land, standing, or counted out.
#[derive(Clone, Copy)]
struct Seat {
    source_id: u32,
    /// Ticks until `summon`'s fly-in ends and the member stands at its place.
    wait: u16,
    state: SeatState,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum SeatState {
    Empty,
    Waiting,
    Alive,
    Done,
}
/// The `Battle Control` of a waves arena in the loaded scene: the order of the
/// fight (`hk_sim::waves`) and the wave in progress. Its members are not seated
/// with the scene; the pool could not hold every wave beside what stood there
/// first, so each lands in a slot the last moment freed.
#[derive(Clone, Copy)]
struct ArenaRuntime {
    scene: u8,
    arena: hk_sim::waves::WaveArena,
    seats: [Seat; hk_sim::waves::MAX_MEMBERS],
    /// Set by `BG CLOSE`: what `Remove on battle start` kills stays gone for
    /// the rest of the visit, whatever region the scene reseats.
    begun: bool,
    rng: u32,
}
pub struct EnemyWorld {
    actors: [Option<Actor>; MAX_ACTORS],
    shots: [Option<Shot>; SHOTS],
    /// Candidate Spike Ball slots. Stale bits from a recycled slot are
    /// validated on the next tick. Other rooms never scan the pool.
    spikes: u32,
    /// Live `Shockwave Wave`s. A slam makes one and the next slam cannot come
    /// before the wave has crossed the arena, so two is headroom, not a guess
    /// at load: a third evicts the oldest, the pool's own rule.
    waves: [Option<(u8, hk_sim::shockwave::Wave, u16)>; WAVES],
    /// `FK Barrel Summon`'s own `summon`, which is a second object in the room
    /// rather than part of the boss: `FalseyControl` writes `Spawns` and sends
    /// SUMMON, and this counts the burst out at its own pace. It lives here
    /// beside the pool it fills rather than on the boss runtime, where the
    /// `Runtime` enum would have paid for it in all thirty-two actor slots.
    summon: hk_sim::false_knight::Summon,
    /// The scene, drop height and cooked clip the live summoner uses, taken
    /// from the boss's `ActorSpec` when SUMMON arrives. `None` until a fight
    /// asks for a barrel, which is what keeps every other room's tick at one
    /// test of a `u8`.
    summon_site: Option<(u8, i32, u16)>,
    /// `world::actors_key` of the region `sync_region` last seated in full,
    /// and for each actor slot its placement there: the object index
    /// `world::region_actor` reads (NO_PLACEMENT if none) and its spec. A
    /// seated region stays seated until `reset_scene` empties slots, so the
    /// tick and the draw read these instead of searching the region's
    /// placements per actor.
    placed_key: Option<usize>,
    placement: [u8; MAX_ACTORS],
    placed_spec: [Option<&'static ActorSpec>; MAX_ACTORS],
    arena: Option<ArenaRuntime>,
}
const NO_PLACEMENT: u8 = u8::MAX;
#[no_mangle]
pub static mut HK_CRAWLER_X: i32 = 0;
#[no_mangle]
pub static mut HK_CRAWLER_Y: i32 = 0;
#[no_mangle]
pub static mut HK_CRAWLER_HP: i32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_X: i32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_Y: i32 = 0;
#[no_mangle]
pub static mut HK_CLIMBER_HP: i32 = 0;
/// `HK_FK_DX` when the scene has no live False Knight.
pub const FOE_NO_BOSS: i32 = i32::MAX;
/// Where the False Knight stands from the Knight (Q16, `i32::MAX` with no live boss) and what he is doing
/// (`fk_phase_code`: 1 winding up, 2 in the air, 3 armour rolling, 4 Head open, 0 otherwise).
#[no_mangle]
pub static mut HK_FK_DX: i32 = i32::MAX;
#[no_mangle]
pub static mut HK_FK_PHASE: u32 = 0;
/// The live bodied actors of the loaded scene, `{x, y}` a slot in `EnemyWorld::actors` order, Q16 world units; x is
/// `ACT_NONE` for a slot with none. Read-only, for walk expressions (`publish_walk_words`).
#[no_mangle]
pub static mut HK_ACT: [[i32; 2]; MAX_ACTORS] = [[ACT_NONE, 0]; MAX_ACTORS];
pub const ACT_NONE: i32 = i32::MAX;
/// The view lookup cache for Hornet's terrain (`resident`), as each actor keeps its own.
#[cfg(feature = "hornet")]
static mut HORNET_LOCATED: crate::disc::Located = crate::disc::Located::NONE;
/// The buried Moss Walkers of the loaded scene, `{x, y}` in the same slots and units as `HK_ACT` (x `ACT_NONE` for a
/// slot that holds none). `HK_ACT` leaves them out (a walk that swings at one never ends its fight), but one under a
/// hop's landing surfaces as the Knight flies to it and knocks him off (walk-fungus1-31 d31a-h008, 12-05): a walk
/// waits for it to come up and walk clear first.
#[no_mangle]
pub static mut HK_ACT_BURIED: [[i32; 2]; MAX_ACTORS] = [[ACT_NONE, 0]; MAX_ACTORS];
/// The dice an enemy starts from on this visit. Unity's one generator runs on through a load and a death, so a boss does not open
/// a retry with the moves of the try before.
static mut DICE: u32 = 0;
/// Leaving a scene, by a gate or a death, throws them again. Nothing else does, and no clock is in it: the same rooms and deaths
/// in the same order roll the same whatever a load took, so a tape or a walk repeats, and the first room rolls as its source id.
fn throw_dice(dice: u32, scene: usize) -> u32 {
    psx_fx::NrLcg::step(dice ^ scene as u32)
}
/// The seed of `source`'s own rolls. One step alone keeps the distance between two sources, and so between
/// all their later rolls: two of a kind in one room, a few ids apart, drew the same waits. The high half
/// folded into the low one breaks that.
fn seed(source: u32, dice: u32) -> u32 {
    let s = psx_fx::NrLcg::step(source ^ dice);
    s ^ (s >> 16)
}
#[inline(never)]
fn roll(source: u32) -> u32 {
    // SAFETY: single-threaded.
    seed(source, unsafe { DICE })
}
/// Ticks until the actor in that `HK_ACT` slot throws its next volley (an Obble's four diagonal shots),
/// saturating at 255; 0 for a slot with no thrower awake. Read-only, for walk expressions: a volley is not
/// a body, so `HK_ACT` alone cannot warn of it (`publish_walk_words`).
#[no_mangle]
pub static mut HK_ACT_VOLLEY: [u8; MAX_ACTORS] = [0; MAX_ACTORS];
/// 1 while the actor in that `HK_ACT` slot has a gas attack winding up or out (a Mossman Shaker: its cloud reaches
/// about 4.6 units either side), else 0. Read-only, for walk expressions (`publish_walk_words`).
#[no_mangle]
pub static mut HK_ACT_GAS: [u8; MAX_ACTORS] = [0; MAX_ACTORS];
/// What the melee foe in that `HK_ACT` slot is doing: 1 while it attacks (a Moss Knight's slashes from their antic,
/// its evade and its spit), 2 while it holds its shield up, 3 otherwise (open to the nail); 0 for a slot whose
/// foe reports none of this. Read-only, for walk expressions
/// (`publish_walk_words`): a player waits out a shield and an attack instead of swinging into them.
#[no_mangle]
pub static mut HK_ACT_GUARD: [u8; MAX_ACTORS] = [0; MAX_ACTORS];
/// How many of the loaded scene's volley shots `HK_VOLLEY_SHOT` lists (two volleys).
pub const WALK_SHOTS: usize = 8;
/// How far from the Knight, on each axis, a volley shot must be to be listed (12 units, Q16).
const WALK_SHOT_REACH: i32 = 12 * ONE;
/// The first `WALK_SHOTS` volley shots in flight within 12 units of the Knight (pool order; a shot flying on a volley's
/// diagonal, not one already bursting on a wall), `{x, y}` Q16 world units; x is `ACT_NONE` for a row with
/// none. Read-only, for walk expressions (`publish_walk_words`).
#[no_mangle]
pub static mut HK_VOLLEY_SHOT: [[i32; 2]; WALK_SHOTS] = [[ACT_NONE, 0]; WALK_SHOTS];
/// Which way each `HK_VOLLEY_SHOT` row flies: bit 0 set when its x speed is positive, bit 1 when its y speed is
/// (y up).
#[no_mangle]
pub static mut HK_VOLLEY_SHOT_DIR: [u8; WALK_SHOTS] = [0; WALK_SHOTS];
/// `HK_ACT_VOLLEY` and `HK_ACT_GAS` for one live actor, out of line so the frame's hot code does not grow.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn walk_ranged(actor: &Actor) -> [u8; 3] {
    match &actor.runtime {
        Runtime::FatFly(f) => [f.controller.ticks_to_volley().map_or(0, |t| t.min(255) as u8), 0, 0],
        Runtime::Runner(r) => [0, u8::from(r.gas_threat()), 0],
        Runtime::MossKnight(_) => {
            use hk_sim::moss_knight::Phase;
            let Some(k) = actor.moss_knight() else { return [0; 3] };
            let guard = match k.controller.phase() {
                Phase::Attack1 { .. } | Phase::Attack2 { .. } | Phase::Evade { .. } | Phase::Shoot { .. } => 1,
                Phase::Shield { .. } | Phase::Block { .. } => 2,
                _ => 3,
            };
            [0, 0, guard]
        }
        _ => [0; 3],
    }
}
/// The corpse of the loaded scene's last slot that holds one: `{x, y}` (Q16 world units, the corpse's origin)
/// and its phase (0 none, 1 in the air, 2 landing, 3 at rest, 4 removed). For walks that check where a body
/// comes to rest (`publish_walk_words`).
#[no_mangle]
pub static mut HK_CORPSE: [i32; 3] = [ACT_NONE, 0, 0];
/// Where the False Knight stands (Q16 world units), his body box from there, his Head box being `hk_sim::false_knight::HEAD_BOX`,
/// and bit 0: the armour refuses a nail, bit 1: he rages (a stagger won in a rage never ends it). Read-only, for walk expressions.
#[no_mangle]
pub static mut HK_FK_X: i32 = 0;
#[no_mangle]
pub static mut HK_FK_Y: i32 = 0;
#[no_mangle]
pub static mut HK_FK_BODY: [i32; 4] = [0; 4];
#[no_mangle]
pub static mut HK_FK_FLAGS: u32 = 0;
/// The slam waves, `{x, dir}` a slot: x in Q16 world units, dir +1 right and -1 left, 0 for a free slot or a stopped wave.
#[no_mangle]
pub static mut HK_WAVE: [i32; 2 * WAVES] = [0; 2 * WAVES];
fn fk_raging(phase: hk_sim::false_knight::Phase) -> bool {
    use hk_sim::false_knight::Phase::*;
    matches!(
        phase,
        RagePause | RageJumpAntic | RageAir | RageLand | RageAntic | RageSlam | RageTurn | RageEnd
    )
}
/// What the False Knight is doing, for a walker deciding whether to strike or to give ground:
/// 1 winding up an attack, 2 attacking or in the air, 3 armour rolling or opening, 4 head
/// exposed, 0 anything else (idle, landing, recovering: the armour can be struck).
fn fk_phase_code(phase: hk_sim::false_knight::Phase) -> u32 {
    use hk_sim::false_knight::Phase::*;
    match phase {
        JumpAntic | JumpAttackAntic | SlamAntic | SlamStrikeAntic | RunAntic | RageJumpAntic
        | RageAntic | DeathJumpAntic => 1,
        Airborne | JumpAttackAir | JumpAttackHit | JumpAttackSlam | SlamAir | SlamStrike | Run
        | RageAir | RageSlam | DeathAir | DeathHit | DeathFall => 2,
        StunRoll | StunRollEnd | StunPause | StunOpening => 3,
        Opened | StunHit | DeathOpening | DeathOpened | DeathHit2 => 4,
        _ => 0,
    }
}
impl EnemyWorld {
    #[cfg(test)]
    pub(crate) fn seed_spike(&mut self, position: [i32; 2]) {
        self.spawn_shot(0, position, [-12 * ONE, 0], ShotKind::SpikeBall, 0, SPIKE_BALL);
    }
    /// Source shots are pooled per Aspid (two each) and per Blocker (two goop
    /// and one roller); the oldest live shot yields when the shared pool is
    /// full.
    fn spawn_shot(
        &mut self,
        scene: usize,
        position: [i32; 2],
        velocity: [i32; 2],
        kind: ShotKind,
        shot_clip: u16,
        impact_clip: u16,
    ) {
        self.spawn_projectile(Shot {
            scene: scene as u8,
            scale_roll: 0,
            x: position[0],
            y: position[1],
            vx: velocity[0],
            vy: velocity[1],
            animation_tick: 0,
            impact: false,
            kind,
            shot_clip,
            impact_clip: if kind == ShotKind::SpikeBall { 0 } else { impact_clip },
        });
    }
    /// `summon`'s `Spawn`: one `Falling Barrel` at the chosen x and the
    /// summoner's own y, at rest, with the pool's own recycling rule.
    /// `spurt` is a Husk Guard wave's spurt clip in its room, or NO_SPURT for
    /// the False Knight's, whose art is its own bank (`crate::fk_art`).
    fn spawn_wave(&mut self, scene: usize, position: [i32; 2], dir: i32, spurt: u16) {
        let wave = hk_sim::shockwave::Wave::new(position, dir, wave_params(spurt));
        // A third wave evicts the oldest, the pool's own rule.
        let slot = self
            .waves
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                let mut oldest = 0;
                for (i, w) in self.waves.iter().enumerate() {
                    if w.map_or(0, |(_, w, _)| w.age())
                        >= self.waves[oldest].map_or(0, |(_, w, _)| w.age())
                    {
                        oldest = i;
                    }
                }
                oldest
            });
        self.waves[slot] = Some((scene as u8, wave, spurt));
        unsafe { HK_FK_WAVES = HK_FK_WAVES.saturating_add(1) }
    }
    /// `shockwave`'s `Move` and the spurts it leaves: see `hk_sim::shockwave`.
    fn tick_waves(
        &mut self,
        region: &Region,
        hero_body: [i32; 4],
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        mut hurt: impl FnMut(u16, i32) -> Hurt,
    ) -> Hurt {
        let mut result = Hurt::Ignored;
        for slot in self.waves.iter_mut() {
            let Some((scene, wave, spurt)) = slot else {
                continue;
            };
            let p = wave_params(*spurt);
            if *scene as usize != region.scene {
                continue;
            }
            let done = wave.step(p, |a, b| segment_hits_terrain(a, b, count, edge));
            if wave.hurts(p, hero_body) {
                let outcome = hurt(p.damage, wave.dir as i32);
                if outcome != Hurt::Ignored {
                    result = outcome;
                    unsafe { HK_FK_WAVE_HITS = HK_FK_WAVE_HITS.saturating_add(1) }
                }
            }
            if done {
                *slot = None;
            }
        }
        result
    }
    pub(crate) fn spawn_barrel(&mut self, scene: usize, position: [i32; 2], clip: u16) {
        self.spawn_projectile(Shot {
            scene: scene as u8,
            scale_roll: 0,
            x: position[0],
            y: position[1],
            vx: 0,
            vy: 0,
            animation_tick: 0,
            impact: false,
            kind: ShotKind::Barrel,
            shot_clip: clip,
            impact_clip: clip,
        });
    }
    // Compiled for size: once a shot.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn spawn_projectile(&mut self, mut shot: Shot) {
        let slot = self
            .shots
            .iter()
            .position(|s| s.is_none())
            .unwrap_or_else(|| {
                let mut oldest = 0;
                for (i, s) in self.shots.iter().enumerate() {
                    if s.map_or(0, |s| s.animation_tick)
                        >= self.shots[oldest].map_or(0, |s| s.animation_tick)
                    {
                        oldest = i;
                    }
                }
                oldest
            });
        if shot.kind == ShotKind::Barrel {
            // RandomScale.scaleOnEnable is false. Keep a slot's size on
            // reuse and leave the boss's random attack sequence untouched.
            let seed = (slot as u32 + 1).wrapping_mul(0x9e3779b9);
            let scale = 16384 - (((seed >> 16) * 3277) >> 16) as u16;
            shot.impact_clip = scale | ((shot.x as u16 & 1) << 15);
        }
        if matches!(shot.kind, ShotKind::Goop | ShotKind::Mawlek) {
            let seed = (shot.x ^ shot.y ^ shot.vx ^ shot.vy ^ slot as i32) as u32;
            shot.scale_roll = (seed.wrapping_mul(0x9e3779b9) >> 24) as u8;
        }
        if shot.kind == ShotKind::SpikeBall {
            const { assert!(SHOTS <= 32); }
            // Spin Choose has equal weights. Draw from the projectile's
            // launch velocity without disturbing the turret's random stream.
            shot.impact_clip = (((shot.vy ^ shot.vx) & 1) << 15) as u16;
            self.spikes |= 1 << slot;
        }
        self.shots[slot] = Some(shot);
    }
    /// EnemyBullet: gravity .05 flight, Collision on terrain or the HeroBox
    /// (DamageHero 1), Impact clip, then recycled. Off-scene shots are dropped.
    ///
    /// A barrel walks the same path with `Falling Barrel`'s own gravity and box.
    /// Its collider is a trigger, so terrain ends it rather than stopping it,
    /// which is what `Idle`'s `Trigger2dEventLayer` on layer 8 does; and it has
    /// no Impact clip, because `Break` turns the sprite off and everything else
    /// that state does is particles and a one-shot. So a broken barrel leaves
    /// at once rather than holding a slot through a frame it cannot draw.
    #[inline(never)]
    fn tick_shots(
        &mut self,
        region: &Region,
        hero_body: [i32; 4],
        count: usize,
        edge: &impl Fn(usize) -> [i32; 4],
        mut hurt: impl FnMut(u16, i32) -> Hurt,
    ) -> Hurt {
        let mut result = Hurt::Ignored;
        // Most ticks have none, and the edge copy below is cleared on entry to its scope.
        if self.shots.iter().all(Option::is_none) {
            return result;
        }
        // With more than one shot in flight, read the room's edges once and
        // index them, instead of every shot scanning every edge (the Mawlek's
        // spit volleys). Same edges, same answers (segment_hits_edges).
        let flying = self
            .shots
            .iter()
            .flatten()
            .filter(|s| s.scene as usize == region.scene && !s.impact)
            .count();
        let mut copy = [[0i32; 4]; EDGES];
        let index = if flying > 1 && count <= EDGES {
            for (i, e) in copy[..count].iter_mut().enumerate() {
                *e = edge(i);
            }
            Some(hk_sim::runner_senses::EdgeColumns::build(&copy[..count]))
        } else {
            None
        };
        for slot in self.shots.iter_mut() {
            let Some(shot) = slot else { continue };
            if shot.scene as usize != region.scene {
                continue;
            }
            shot.animation_tick = shot.animation_tick.saturating_add(1);
            if shot.impact {
                if shot.animation_tick >= IMPACT_TICKS {
                    *slot = None;
                }
                continue;
            }
            if shot.kind == ShotKind::SpikeBall && shot.impact_clip & 0x4000 != 0 { continue; }
            shot.vy -= shot.gravity() / 60;
            let (ox, oy) = (shot.x, shot.y);
            shot.x += shot.vx / 60;
            shot.y += shot.vy / 60;
            if !crate::world::contains(region.collision_bounds, shot.x, shot.y)
                && !crate::world::contains(region.bounds, shot.x, shot.y)
            {
                if shot.x.abs() > 512 * ONE || shot.y.abs() > 512 * ONE {
                    *slot = None;
                    continue;
                }
            }
            let half = shot.half();
            let bounds = [
                shot.x - half[0],
                shot.y - half[1],
                shot.x + half[0],
                shot.y + half[1],
            ];
            // Layer 8 triggers on the first edge touching the rotated box.
            // Keep the centre sweep too, for fast shots that cross a thin wall.
            let mut hit_edge = [0; 4];
            let hit_terrain = if shot.has_box() {
                let mask = index.as_ref().map_or_else(
                    || hk_sim::runner_senses::all_edges(bounds),
                    |grid| grid.near([
                        ox.min(bounds[0]), oy.min(bounds[1]), ox.max(bounds[2]), oy.max(bounds[3]),
                    ]),
                );
                hk_sim::runner_senses::selected(count, mask).any(|i| {
                    let e = if index.is_some() { copy[i] } else { edge(i) };
                    let [x, y, u, v] = e;
                    hit_edge = e;
                    segment_crosses([ox, oy], [shot.x, shot.y], e)
                        || ((x | y | u | v) != 0
                            && overlap(bounds, [x.min(u), y.min(v), x.max(u), y.max(v)])
                            && shot.box_contact(bounds, &[[x, y], [u, v]]))
                })
            } else if let Some(grid) = &index {
                segment_hits_edges(
                    [ox, oy], [shot.x, shot.y], &copy[..count],
                    grid.near([ox.min(shot.x), oy.min(shot.y), ox.max(shot.x), oy.max(shot.y)]),
                )
            } else {
                segment_hits_terrain([ox, oy], [shot.x, shot.y], count, edge)
            };
            let hit_hero = overlap(bounds, hero_body)
                && (!shot.has_box() || shot.box_contact(hero_body, &[]));
            if hit_hero {
                // A barrel uses the side
                // of the hero it landed on rather than the side it came from.
                let outcome = hurt(
                    shot.damage(),
                    if shot.is_barrel() {
                        if shot.x < (hero_body[0] + hero_body[2]) / 2 {
                            -1
                        } else {
                            1
                        }
                    } else if shot.vx < 0 {
                        -1
                    } else {
                        1
                    },
                );
                if outcome != Hurt::Ignored {
                    result = outcome;
                    if shot.kind == ShotKind::Mawlek {
                        unsafe { HK_MW_SHOT_HITS = HK_MW_SHOT_HITS.saturating_add(1) }
                    }
                }
            }
            if hit_terrain || (hit_hero && shot.kind != ShotKind::GrassBall) {
                if shot.kind == ShotKind::SpikeBall {
                    if shot.animation_tick >= 6 && shot.impact_clip & 0x7fff == 0 {
                        shot.impact_clip |= 0x4000;
                    }
                    continue;
                }
                if shot.is_barrel() || shot.kind == ShotKind::GrassBall {
                    if shot.is_barrel() {
                        shot.break_barrel();
                    }
                    *slot = None;
                    continue;
                }
                // EnemyBullet.Collision restores a uniform scale. A HeroBox
                // trigger keeps the flight angle. Terrain rotates an impact
                // onto a near-cardinal surface. Store that fixed angle in
                // the horizontal velocity word until the impact expires.
                let mut angle = shot.bullet_pose().angle;
                if hit_terrain {
                    let [x, y, u, v] = hit_edge;
                    let (ex, ey) = (u - x, v - y);
                    let (dx, dy) = (ex.abs() >> 8, ey.abs() >> 8);
                    // Orient the face toward the previous centre. On a slope a
                    // rising shot can still hit the upper side of a floor.
                    let below = Wide::mul(ex, oy - y).mul_sub(ey, ox - x).is_negative();
                    // The minor normal component must be strictly below 0.5.
                    if dx * 1000 > dy * 1732 {
                        angle = if below == (ex < 0) { 0 } else { 180 * ONE };
                    } else if dy * 1000 > dx * 1732 {
                        angle = if below != (ey < 0) { 270 * ONE } else { 90 * ONE };
                    }
                }
                shot.impact = true;
                shot.animation_tick = 0;
                shot.vx = angle;
                shot.vy = 0;
            }
        }
        result
    }
    /// The Hatcher's `Fire`, finished: `SetPosition` the cage child it drew,
    /// `SPAWN` it and `SetVelocity2d(y = -5)`. The pool is a cook-time
    /// reservation, so this only ever changes an actor already seated in the
    /// scene, and the controller only asks while `GetChildCount(Cage)` is
    /// positive, so a release cannot fail to find one.
    ///
    /// The source draws uniformly with `GetRandomChild`; the guest takes the
    /// first parked slot, which is a divergence in which baby answers and in
    /// nothing else, because every member of a cage is the same object.
    fn release_baby(&mut self, scene: usize, position: [i32; 2], velocity: [i32; 2]) {
        let Some(actor) = self
            .actors
            .iter_mut()
            .flatten()
            .find(|a| a.scene == scene && a.parked_baby())
        else {
            return;
        };
        actor.x = position[0];
        actor.y = position[1];
        actor.vy = velocity[1];
        actor.recoil_left = 0;
        actor.recoil = [0; 2];
        if let Runtime::HatcherBaby(baby) = &mut actor.runtime {
            baby.release(velocity);
            baby.animation_tick = 0;
        }
    }
    /// `Spawn Flies 2`: SetPosition `Fly Spawn` (world space) to the burster,
    /// so each parked reserve fly lands at the burster plus its own authored
    /// offset from `Fly Spawn`, still in `Initialise`: its camera test passes
    /// there, and it aims and flies as any Gruzzer.
    fn release_reserve(&mut self, scene: usize, at: [i32; 2]) {
        for (slot, actor) in self.actors.iter_mut().enumerate() {
            let Some(actor) = actor
                .as_mut()
                .filter(|a| a.scene == scene && a.parked_reserve())
            else {
                continue;
            };
            actor.located = crate::disc::Located::NONE;
            // A Vengefly King summon: one fly, released alert where its spawner's tween ends.
            if let Runtime::Vengefly(fly) = &mut actor.runtime {
                (actor.x, actor.y) = (at[0], at[1]);
                fly.parked = false;
                fly.descend = hk_sim::vengefly_king::DESCEND_TICKS as u8;
                return;
            }
            let Some(ActorController::GruzzerReserve { origin }) =
                self.placed_spec[slot].map(|s| s.controller)
            else {
                continue;
            };
            actor.x = at[0] + (actor.x - origin[0]);
            actor.y = at[1] + (actor.y - origin[1]);
            if let Runtime::Gruzzer(fly) = &mut actor.runtime {
                fly.parked = false;
            }
        }
    }
    pub fn clear_shots(&mut self, scene: usize) {
        // The next room need not carry the Greenpath shot module. Rebuild
        // the bitset even for a ball that left the map on the departure tick.
        self.spikes = 0;
        for (i, slot) in self.shots.iter_mut().enumerate() {
            if slot.is_some_and(|s| s.scene as usize == scene) {
                *slot = None;
            } else if slot.is_some_and(|s| s.kind == ShotKind::SpikeBall) {
                self.spikes |= 1 << i;
            }
        }
        for slot in self.waves.iter_mut() {
            if slot.is_some_and(|(id, _, _)| id as usize == scene) {
                *slot = None;
            }
        }
        // A scene load recreates `FK Barrel Summon` at its own start state, so
        // a burst the player left mid-count does not resume on the way back in.
        if self
            .summon_site
            .is_some_and(|(id, _, _)| id as usize == scene)
        {
            self.summon = hk_sim::false_knight::Summon::new(roll(scene as u32));
            self.summon_site = None;
        }
    }
    /// Drain each source actor's death event once, even across local views.
    pub fn take_geo_deaths(&mut self, scene: usize, mut emit: impl FnMut(u32, i32, i32) -> bool) {
        for actor in self
            .actors
            .iter_mut()
            .flatten()
            .filter(|a| a.scene == scene)
        {
            if actor.health.dead && !actor.geo_paid {
                actor.geo_paid = emit(actor.source_id, actor.x, actor.y);
            }
        }
    }
    /// Each source actor's death, once, for the Hunter's Journal (`EnemyDeathEffects.RecordKillForJournal`):
    /// `record` gets the journal name of every actor of `scene` that died since the last call.
    #[inline(never)]
    pub fn take_journal_deaths(&mut self, scene: usize, mut record: impl FnMut(u8)) {
        for actor in self.actors.iter_mut().flatten().filter(|a| a.scene == scene) {
            if actor.health.dead && actor.journal != hk_sim::NO_JOURNAL {
                record(actor.journal);
                actor.journal = hk_sim::NO_JOURNAL;
            }
        }
    }
    pub const fn new() -> Self {
        Self {
            actors: [None; MAX_ACTORS],
            shots: [None; SHOTS],
            spikes: 0,
            waves: [None; WAVES],
            summon: hk_sim::false_knight::Summon::new(1),
            summon_site: None,
            placed_key: None,
            placement: [NO_PLACEMENT; MAX_ACTORS],
            placed_spec: [None; MAX_ACTORS],
            arena: None,
        }
    }
    /// Also the reference lookup for the two route probes below.
    #[cfg(test)]
    pub fn actor_state(&self, scene: usize, source_id: u32) -> Option<(i32, i32, i16)> {
        self.actors
            .iter()
            .flatten()
            .find(|a| a.scene == scene && a.source_id == source_id)
            .map(|a| (a.x, a.y, a.health.hp))
    }
    /// The walker's raw words, read-only route telemetry, published once a tick: `HK_ACT`, the live bodied
    /// actors of `scene` as `{x, y}` (Q16 world units; x is `ACT_NONE` for a slot that holds none: empty, dead,
    /// a looping prop or one of Hornet's sightings), and the False Knight's own (`HK_FK_*`, `HK_WAVE`). A walk script derives what it
    /// reacts to (a foe in the swing's box, a gap to close, a Focus safe to start) as expressions the gate
    /// evaluates over these (docs/ROUTES.md, Walks), so none of that logic is code on the disc.
    #[cfg_attr(not(test), optimize(size))]
    pub fn publish_walk_words(&self, scene: usize, x: i32, y: i32) {
        let (mut boss_dx, mut boss_phase) = (FOE_NO_BOSS, 0);
        let mut corpse = [ACT_NONE, 0, 0];
        // Share the actor walk with both route probes. As in actor_state,
        // take the first matching slot even if dead or outside the current
        // scene. Absent probes retain the last published values.
        let (mut crawler, mut climber) = (None, None);
        for (slot, entry) in self.actors.iter().enumerate() {
            if let Some(a) = entry {
                match (a.scene, a.source_id) {
                    (0, 12546) if crawler.is_none() => crawler = Some(a),
                    (2, 5145) if climber.is_none() => climber = Some(a),
                    _ => {}
                }
            }
            if let Some(body) = entry.as_ref().filter(|a| a.scene == scene).and_then(|a| a.corpse) {
                let phase = match body.phase {
                    hk_sim::CorpsePhase::Air => 1,
                    hk_sim::CorpsePhase::Land => 2,
                    hk_sim::CorpsePhase::Rest => 3,
                    hk_sim::CorpsePhase::Removed => 4,
                };
                corpse = [body.x, body.y, phase];
            }
            let mut row = [ACT_NONE, 0];
            let mut ranged = [0; 3];
            // A parked reserve (Gruz Mother's flies, the Vengefly King's summons) waits off the map, out of play. Hornet's
            // Greenpath sightings are no foe: the nail passes through her, so a walk must not swing at her. Nor is a buried
            // Moss Walker or a Moss Charger in its tuft (invincible, harmless): a walk that swings at one never ends its fight.
            let here = entry.as_ref().filter(|a| a.scene == scene && !a.health.dead);
            let buried = here.filter(|a| a.walk_buried()).map_or([ACT_NONE, 0], |a| [a.x, a.y]);
            let live = here.filter(|a| {
                buried[0] == ACT_NONE
                    && !matches!(a.runtime, Runtime::Static { .. } | Runtime::HornetEncounter(_))
                    && !a.parked_reserve()
            });
            if let Some(a) = live {
                row = [a.x, a.y];
                ranged = walk_ranged(a);
                if let Runtime::FalseKnight(boss) = &a.runtime {
                    boss_dx = a.x - x;
                    boss_phase = fk_phase_code(boss.controller.phase());
                    // The raw values a walk's expressions derive the rest from (swing reach against his body or Head,
                    // when a nail is refused, when he rages): where he is, his body box from there, and two flags.
                    unsafe {
                        HK_FK_X = a.x;
                        HK_FK_Y = a.y;
                        if let Some(spec) = self.placed_spec[slot] {
                            HK_FK_BODY = a.local_bounds(spec);
                        }
                        HK_FK_FLAGS = u32::from(boss.controller.invincible())
                            | u32::from(fk_raging(boss.controller.phase())) << 1;
                    }
                }
            }
            unsafe {
                HK_ACT[slot] = row;
                HK_ACT_BURIED[slot] = buried;
                HK_ACT_VOLLEY[slot] = ranged[0];
                HK_ACT_GAS[slot] = ranged[1];
                HK_ACT_GUARD[slot] = ranged[2];
            }
        }
        self.publish_walk_shots(scene, [x, y]);
        unsafe {
            if let Some(a) = crawler {
                HK_CRAWLER_X = a.x;
                HK_CRAWLER_Y = a.y;
                HK_CRAWLER_HP = i32::from(a.health.hp);
            }
            if let Some(a) = climber {
                HK_CLIMBER_X = a.x;
                HK_CLIMBER_Y = a.y;
                HK_CLIMBER_HP = i32::from(a.health.hp);
            }
            HK_FK_DX = boss_dx;
            HK_FK_PHASE = boss_phase;
            HK_CORPSE = corpse;
        }
        // The slam waves: x and direction (0 when the slot is empty or the wave has stopped).
        for (i, wave) in self.waves.iter().enumerate() {
            let live = wave.filter(|(wave_scene, wave, _)| usize::from(*wave_scene) == scene && wave.moving);
            unsafe {
                HK_WAVE[2 * i] = live.map_or(0, |(_, wave, _)| wave.x);
                HK_WAVE[2 * i + 1] = live.map_or(0, |(_, wave, _)| i32::from(wave.dir));
            }
        }
    }
    /// `HK_VOLLEY_SHOT` and `HK_VOLLEY_SHOT_DIR` for `publish_walk_words`, out of line so the frame's hot code
    /// does not grow. A volley shot keeps the x speed it was thrown with (`fat_fly::SHOT_DIAGONAL`; gravity bends
    /// only y), which no other projectile has. Only shots within `WALK_SHOT_REACH` of the Knight on both axes are
    /// listed: a shot that left the room flies on with no wall to stop it and must not take a row.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn publish_walk_shots(&self, scene: usize, hero: [i32; 2]) {
        let mut flying = self.shots.iter().flatten().filter(|s| {
            usize::from(s.scene) == scene
                && !s.impact
                && s.vx.abs() == hk_sim::fat_fly::SHOT_DIAGONAL
                && (s.x - hero[0]).abs() < WALK_SHOT_REACH
                && (s.y - hero[1]).abs() < WALK_SHOT_REACH
        });
        for row in 0..WALK_SHOTS {
            let (at, dir) = flying
                .next()
                .map_or(([ACT_NONE, 0], 0), |s| ([s.x, s.y], u8::from(s.vx > 0) | u8::from(s.vy > 0) << 1));
            unsafe {
                HK_VOLLEY_SHOT[row] = at;
                HK_VOLLEY_SHOT_DIR[row] = dir;
            }
        }
    }
    /// The first `max` live actors for `HK_TRACE`, `trace::ENEMY_WORDS` words
    /// each: source id; scene, controller kind and flags (bit 0 grounded, 1
    /// dead, 2 hit flash) as `scene << 24 | kind << 16 | flags`; x; y; hit
    /// points (low half) and evasion ticks (high half); vertical velocity;
    /// walk direction; walk animation tick. Returns (live actors, slots written).
    #[cfg(all(not(test), feature = "trace"))]
    #[cfg_attr(not(test), optimize(size))]
    pub fn trace(&self, out: &mut [u32], max: usize) -> (u32, u32) {
        let (mut live, mut written) = (0u32, 0usize);
        for a in self.actors.iter().flatten() {
            live += 1;
            if written >= max {
                continue;
            }
            let w = &mut out[written * crate::trace::ENEMY_WORDS..][..crate::trace::ENEMY_WORDS];
            let kind = match a.runtime {
                Runtime::Crawler(_) => 0u32,
                Runtime::Runner(_) => 1,
                Runtime::Climber(_) => 2,
                Runtime::Vengefly(_) => 3,
                Runtime::Gruzzer(_) => 4,
                Runtime::AcidFlyer(_) => 5,
                Runtime::Mosquito(_) => 6,
                Runtime::MossWalker(_) => 7,
                Runtime::Baldur(_) => 8,
                Runtime::Aspid(_) => 9,
                Runtime::Hatcher(_) => 10,
                Runtime::HatcherBaby(_) => 11,
                Runtime::ZombieShield(_) => 12,
                Runtime::HuskGuard(_) => 13,
                Runtime::Blocker(_) => 14,
                Runtime::Pigeon(_) => 15,
                Runtime::Static { .. } => 16,
                Runtime::FalseKnight(_) => 17,
                Runtime::Mawlek(_) => 18,
                Runtime::GruzMother(_) => 19,
                Runtime::FsmActor(_) => 20,
                Runtime::MossCharger(_) => 21,
                Runtime::FatFly(_) => 22,
                Runtime::MossKnight(_) => 23,
                Runtime::VengeflyKing(_) => 24,
                Runtime::HornetEncounter(_) => 25,
                Runtime::MegaMossCharger(_) => 26,
            };
            let flags =
                a.grounded as u32 | (a.health.dead as u32) << 1 | ((a.health.flash > 0) as u32) << 2;
            w[0] = a.source_id;
            w[1] = (a.scene as u32) << 24 | kind << 16 | flags;
            w[2] = a.x as u32;
            w[3] = a.y as u32;
            w[4] = a.health.hp as u16 as u32 | (a.health.evasion_ticks as u32) << 16;
            w[5] = a.vy as u32;
            w[6] = a.walk.direction as u32;
            w[7] = a.walk.animation_tick;
            written += 1;
        }
        for w in
            out[written * crate::trace::ENEMY_WORDS..max * crate::trace::ENEMY_WORDS].iter_mut()
        {
            *w = 0;
        }
        (live, written as u32)
    }
    pub fn reset_scene(&mut self, scene: usize) {
        // Tests share the static between threads.
        #[cfg(not(test))]
        unsafe {
            DICE = throw_dice(DICE, scene);
        }
        // A Husk Guard dropped mid-`Run` takes the flag that would have stopped its footstep loop
        // with it: stop the scene voice's loop here, or it plays on through the death and the load.
        let guard_running = self.actors.iter().flatten().any(|a| {
            a.scene == scene && matches!(a.runtime, Runtime::HuskGuard(g) if g.run_loop)
        });
        if guard_running {
            crate::scene_sfx::loop_stop(crate::scene_sfx::ZOMBIE_GUARD_RUN_LOOP);
        }
        for slot in &mut self.actors {
            if slot.as_ref().is_some_and(|a| a.scene == scene) {
                *slot = None;
            }
        }
        self.placed_key = None;
        if self.arena.is_some_and(|a| a.scene as usize == scene) {
            self.arena = None;
        }
        crate::battle_gates::leave_scene(scene);
        self.clear_shots(scene);
        // A death or a gate leaves the arena: no roar or arena end outlives it.
        unsafe {
            ROAR_LOCK = false;
            MW_PIECE_WAIT = false;
        }
    }
    #[cfg_attr(not(test), optimize(size))]
    pub fn sync_region(&mut self, region: &Region) {
        let key = crate::world::actors_key(region);
        if key.is_some() && key == self.placed_key {
            return;
        }
        self.sync_arena(region.scene);
        for (placement, spec) in crate::world::region_actors(region) {
            if self
                .actors
                .iter()
                .flatten()
                .any(|a| a.scene == region.scene && a.source_id == placement.source_id)
                || self.arena_holds_back(region.scene, placement.source_id)
            {
                continue;
            }
            let slot = self
                .actors
                .iter_mut()
                .find(|a| a.is_none())
                .expect("enemy source pool exceeds 32");
            *slot = Some(Actor::new(region.scene, &placement, spec));
            // A Blocker whose `PersistentBoolItem` is set was destroyed with its
            // Terrain Block; seat it dead so it neither draws nor answers.
            if crate::blocker_terrain::dead(region.scene, placement.source_id) {
                let a = slot.as_mut().expect("the actor just seated");
                a.health.dead = true;
                a.geo_paid = true;
                a.journal = hk_sim::NO_JOURNAL;
                if let Runtime::Blocker(b) = &mut a.runtime {
                    b.controller.die();
                }
            }
            // A placement of a loader's alternative scene (merged under HK_POST_BOSS_SCENES) waits for its PlayerData bool:
            // until the bool is set the room loads the other scene, so the actor is seated as absent as a killed one.
            let waits = matches!(spec.controller, ActorController::FsmActor { family, .. }
                if hk_sim::fsm_actor::after_flag(family).is_some_and(|f| !crate::persist::player(f)));
            // The other way round, a placement of the scene merged for the fresh save is gone once its loader's bool
            // flips (Crossroads_10's pre-battle Zombies after the False Knight's win).
            if waits
                || crate::actor_persistence::unloaded(region.scene, placement.source_id)
                || crate::actor_persistence::dead(region.scene, placement.source_id)
            {
                let a = slot.as_mut().expect("the actor just seated");
                a.health.hp = 0;
                a.health.dead = true;
                a.geo_paid = true;
                a.journal = hk_sim::NO_JOURNAL;
            }
            // A boss reports its load-time state before anything advances it,
            // so a route that never crosses the trigger still reads 65 hp and a
            // dormant fight rather than the zeros a fresh session starts with.
            // A won Mawlek arena's `Activate` destroyed the body: seated dead,
            // it neither draws nor answers, and its arena stays open.
            let seated = slot.as_mut().expect("the actor just seated");
            if seated
                .mawlek()
                .is_some_and(|m| m.controller.phase() == hk_sim::mawlek::Phase::Gone)
                || seated
                    .gruz()
                    .is_some_and(|g| g.controller.phase() == hk_sim::gruz_mother::Phase::Gone)
                || seated.moss_knight().is_some_and(|k| k.gone())
                || seated.vengefly_king().is_some_and(|k| k.gone())
            {
                seated.health.dead = true;
                seated.geo_paid = true;
                seated.journal = hk_sim::NO_JOURNAL;
            }
            if let Some(boss) = seated.false_knight() {
                seated.publish_false_knight(boss);
            }
            if let Some(boss) = seated.mawlek() {
                seated.publish_mawlek(boss);
            }
            if let Some(boss) = seated.gruz() {
                seated.publish_gruz(boss);
            }
        }
        // Each slot's first placement in listing order with its source id,
        // which is what a search of the region's placements would find.
        self.placement = [NO_PLACEMENT; MAX_ACTORS];
        self.placed_spec = [None; MAX_ACTORS];
        for (index, placement, spec) in crate::world::region_actors_indexed(region) {
            for (slot, actor) in self.actors.iter().enumerate() {
                if actor
                    .as_ref()
                    .is_some_and(|a| a.scene == region.scene && a.source_id == placement.source_id)
                    && self.placed_spec[slot].is_none()
                {
                    assert!(
                        index < NO_PLACEMENT as usize,
                        "placement index past the table"
                    );
                    self.placement[slot] = index as u8;
                    self.placed_spec[slot] = Some(spec);
                }
            }
        }
        self.placed_key = key;
    }
    /// `Battle Control`'s `Pause` -> `Init` for a scene with a waves arena: the
    /// gates go back to their placement state and a won arena opens them.
    #[cfg_attr(not(test), optimize(size))]
    #[inline(never)]
    fn sync_arena(&mut self, scene: usize) {
        if self.arena.is_some_and(|a| a.scene as usize == scene) {
            return;
        }
        self.arena = None;
        let Some(data) = crate::battle_waves::arena(scene) else {
            return;
        };
        let activated = crate::persist::get(crate::persist::Kind::BattleScene, scene, 0).is_some();
        let arena = hk_sim::waves::WaveArena::new(activated, data.sizes);
        crate::battle_gates::arena_entry(
            scene,
            arena
                .enter()
                .contains(hk_sim::waves::Action::QuickOpenGates),
        );
        self.arena = Some(ArenaRuntime {
            scene: scene as u8,
            arena,
            seats: [Seat {
                source_id: 0,
                wait: 0,
                state: SeatState::Empty,
            }; hk_sim::waves::MAX_MEMBERS],
            begun: false,
            rng: roll(0x9E37_79B9 ^ scene as u32),
        });
    }
    /// Whether the arena keeps this placement out of the scene's own seating:
    /// a wave member lands when its wave is summoned, and what the battle
    /// removed stays removed.
    fn arena_holds_back(&self, scene: usize, source_id: u32) -> bool {
        let Some(rt) = &self.arena else {
            return false;
        };
        rt.scene as usize == scene
            && (crate::battle_waves::wave_of(scene, source_id) != 0
                || (rt.begun && crate::battle_waves::removed(scene, source_id)))
    }
    fn drop_slot(&mut self, slot: usize) {
        self.actors[slot] = None;
        self.placement[slot] = NO_PLACEMENT;
        self.placed_spec[slot] = None;
    }
    /// One tick of the arena's `Battle Control`: the hero crossing its trigger,
    /// the summons landing, the dead being counted, and the waits.
    #[cfg_attr(not(test), optimize(size))]
    #[inline(never)]
    fn arena_step(&mut self, region: &Region, hero: [i32; 4]) {
        use hk_sim::waves::Phase;
        let Some(mut rt) = self.arena else {
            return;
        };
        let scene = region.scene;
        if rt.scene as usize != scene {
            return;
        }
        let Some(data) = crate::battle_waves::arena(scene) else {
            return;
        };
        if rt.arena.phase() == Phase::Waiting && overlap(hero, data.trigger) {
            let started = rt.arena.hero_entered();
            self.apply_arena(&mut rt, region, started);
        }
        for i in 0..rt.seats.len() {
            let seat = rt.seats[i];
            match seat.state {
                SeatState::Waiting => {
                    let wait = seat.wait.saturating_sub(1);
                    rt.seats[i].wait = wait;
                    if wait == 0 && self.land_member(region, seat.source_id, &rt.seats) {
                        rt.seats[i].state = SeatState::Alive;
                        unsafe { HK_ARENA_LANDED = HK_ARENA_LANDED.wrapping_add(1) }
                    }
                }
                SeatState::Alive => {
                    let dead = self
                        .actors
                        .iter()
                        .flatten()
                        .find(|a| a.scene == scene && a.source_id == seat.source_id)
                        .is_some_and(|a| a.health.dead);
                    if dead {
                        rt.seats[i].state = SeatState::Done;
                        rt.arena.enemy_died();
                        unsafe { HK_ARENA_WAVE_DEATHS = HK_ARENA_WAVE_DEATHS.wrapping_add(1) }
                    }
                }
                SeatState::Empty | SeatState::Done => {}
            }
        }
        let actions = rt.arena.tick();
        self.apply_arena(&mut rt, region, actions);
        self.arena = Some(rt);
    }
    /// A summoned member standing at its place: `summon`'s `Summon` state, which
    /// moves it there, activates it and sends ALERT (the cooker seats it alert).
    /// False when the region does not list it; it tries again. With every slot taken the
    /// member takes the slot of a dead actor of the room that no seat still has to count (a
    /// spent corpse or a fallen hatchling): a wave that cannot land can never be counted out,
    /// and `BG OPEN` would never come, the gates staying shut for good.
    #[inline(never)]
    // Compiled for size: once a summoned member.
    #[cfg_attr(not(test), optimize(size))]
    fn land_member(&mut self, region: &Region, source_id: u32, seats: &[Seat]) -> bool {
        let mut found = None;
        for index in 0..crate::world::region_actor_count(region) {
            if let Some((placement, spec)) = crate::world::region_actor(region, index) {
                if placement.source_id == source_id { found = Some((index, placement, spec)); break; }
            }
        }
        let Some((index, placement, spec)) = found else { return false; };
        let free = self.actors.iter().position(Option::is_none);
        let Some(slot) = free.or_else(|| {
            self.actors.iter().position(|a| {
                a.as_ref().is_some_and(|a| {
                    a.scene == region.scene
                        && a.health.dead
                        && !seats.iter().any(|s| {
                            s.state == SeatState::Alive && s.source_id == a.source_id
                        })
                })
            })
        }) else {
            return false;
        };
        if free.is_none() {
            self.drop_slot(slot);
            unsafe { HK_ARENA_EVICTIONS = HK_ARENA_EVICTIONS.wrapping_add(1) }
        }
        assert!(
            index < NO_PLACEMENT as usize,
            "placement index past the table"
        );
        self.actors[slot] = Some(Actor::new(region.scene, &placement, spec));
        self.placement[slot] = index as u8;
        self.placed_spec[slot] = Some(spec);
        true
    }
    #[cfg_attr(not(test), optimize(size))]
    #[inline(never)]
    fn apply_arena(
        &mut self,
        rt: &mut ArenaRuntime,
        region: &Region,
        actions: hk_sim::waves::Actions,
    ) {
        use hk_sim::waves::Action;
        let scene = region.scene;
        for action in actions.iter() {
            match action {
                // The broadcast reaches every gate of the room, then
                // `Remove on battle start` answers it.
                Action::CloseGates => {
                    crate::battle_gates::close(scene);
                    rt.begun = true;
                    self.remove_for_battle(region);
                }
                Action::OpenGates => crate::battle_gates::open(scene),
                // `Init` took the `Activated` branch when the arena was built.
                Action::QuickOpenGates => {}
                Action::StartWave(wave) => {
                    unsafe { HK_ARENA_WAVES = HK_ARENA_WAVES.wrapping_add(1) }
                    // The last wave is over: its bodies leave the pool.
                    for seat in &mut rt.seats {
                        if seat.state != SeatState::Empty {
                            if let Some(slot) = self.actors.iter().position(|a| {
                                a.as_ref().is_some_and(|a| {
                                    a.scene == scene && a.source_id == seat.source_id
                                })
                            }) {
                                self.drop_slot(slot);
                            }
                            seat.state = SeatState::Empty;
                        }
                    }
                    let mut next = 0;
                    for &(_, source_id, word) in crate::battle_waves::members(scene) {
                        if word & 7 == wave && next < rt.seats.len() {
                            if rt.rng == 0 {
                                rt.rng = 1;
                            }
                            rt.seats[next] = Seat {
                                source_id,
                                wait: hk_sim::waves::summon_delay(&mut rt.rng),
                                state: SeatState::Waiting,
                            };
                            next += 1;
                        }
                    }
                }
                // `End Pause` writes `Activated` before its waits, so a save
                // taken during them already counts as cleared.
                Action::Persist => {
                    crate::persist::set(crate::persist::Kind::BattleScene, scene, 0, 1)
                }
                // `CameraLockArea B` is an authored lock area the world cooks;
                // `battle_gates::close` and `open` are what switch it.
                Action::CameraLock(_) => {}
            }
        }
    }
    /// `Remove on battle start`: `BG CLOSE` sends `CENTIPEDE DEATH` to everything
    /// that stood in the room, which takes the placed Hatcher and the Spitters
    /// out of play without a corpse and sends every released cage member back
    /// to the cage (a parked one has no transition for it and stays).
    fn remove_for_battle(&mut self, region: &Region) {
        let scene = region.scene;
        for slot in 0..MAX_ACTORS {
            let Some(actor) = &self.actors[slot] else {
                continue;
            };
            if actor.scene != scene {
                continue;
            }
            if crate::battle_waves::removed(scene, actor.source_id) {
                self.drop_slot(slot);
            } else if actor.baby().is_some() && !actor.parked_baby() {
                if let Some((placement, spec)) =
                    crate::world::region_actor(region, self.placement[slot] as usize)
                {
                    if let Some(actor) = self.actors[slot].as_mut() {
                        actor.park_baby(&placement, spec);
                    }
                }
            }
        }
    }
    /// The spec of the slot's placement in `region`, from the table when it
    /// was built for `region`, else by searching the region's placements.
    fn spec_in(&self, slot: usize, region: &Region, source_id: u32) -> Option<&'static ActorSpec> {
        if self.placed_key.is_some() && self.placed_key == crate::world::actors_key(region) {
            return self.placed_spec[slot];
        }
        crate::world::region_actors(region)
            .find(|(p, _)| p.source_id == source_id)
            .map(|(_, spec)| spec)
    }

    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn push_enemies(&mut self, pusher: &mut Pusher, scene: usize, x: i32, y: i32) {
        const _: () = assert!(MAX_ACTORS <= 32);
        pusher.ticks -= 1;
        for (slot, actor) in self.actors.iter_mut().enumerate() {
            let (Some(a), Some(spec)) = (actor.as_mut(), self.placed_spec[slot]) else { continue };
            if a.scene != scene || a.health.dead || a.parked_baby() || a.spawn_state == SpawnState::Blocked
                || matches!(a.runtime, Runtime::HornetEncounter(_)) {
                continue;
            }
            let [l, b, r, t] = a.hurt_bounds(spec);
            if let Some((kind, facing)) = pusher.entering(slot, [l - x, b - y, r - x, t - y]) {
                // RecoilByDirection ignores attempts to replace a running recoil.
                if a.recoil_left == 0 {
                    a.start_recoil(spec, kind, facing, 2 * ONE);
                }
            }
        }
    }

    /// Call only on a running 60 Hz simulation tick, after Knight movement/nail
    /// state and before applying transitions. The caller owns hit-stop timing.
    pub fn tick<'a>(
        &mut self,
        region: &Region,
        room: &Room,
        state: &mut State,
        player: &mut Player,
        vitals: &mut Vitals,
        // This tick's live hero attacks (`crate::hero_attacks`).
        attacks: &HeroAttacks,
        response: &mut hk_sim::NailResponse,
        cheats: crate::cheats::Settings,
        camera: [i32; 3],
        mut runner_event: impl FnMut(RunnerEvent),
        resident: impl Fn(usize, i32, i32, &mut crate::disc::Located) -> Option<(Region, Room<'a>)>,
    ) -> Events {
        self.sync_region(region);
        // Fungus1_28's `Check for Blockers` lock (camera.rs LOCK_UNTIL_BLOCKERS): how long this scene has had no
        // live Elder Baldur.
        let blockers_live = self
            .actors
            .iter()
            .flatten()
            .any(|a| a.scene == region.scene && matches!(a.runtime, Runtime::Blocker(_)) && !a.health.dead);
        // SAFETY: the guest is single-threaded; only this tick writes these and camera.rs reads them after it.
        unsafe {
            if blockers_live || BLOCKERS_SCENE != region.scene {
                BLOCKERS_GONE_TICKS = if blockers_live { 0 } else { u32::MAX };
                BLOCKERS_SCENE = region.scene;
            } else {
                BLOCKERS_GONE_TICKS = BLOCKERS_GONE_TICKS.saturating_add(1);
            }
        }
        let body = if vitals.dead || vitals.hazard_pending {
            hk_sim::runner_senses::NO_BODY
        } else {
            [
                player.x - crate::PARAMS.half_width,
                player.y + crate::PARAMS.bottom,
                player.x + crate::PARAMS.half_width,
                player.y + crate::PARAMS.top,
            ]
        };
        self.arena_step(region, body);
        let mut events = Events {
            wall_break: None,
            hits: 0,
            kills: 0,
            hurt: Hurt::Ignored,
            dream_soul: 0,
            thorn_hits: 0,
            womb_hits: 0,
            womb_kills: 0,
            death: crate::hit_fx::Death::Infected,
            blocked: 0,
        };
        let mut context = RunnerContext {
            camera,
            hero: [player.x, player.y],
            hero_body: body,
            cage_children: 0,
            spell_cast: unsafe { core::mem::replace(&mut *(&raw mut HERO_CAST_SPELL), false) },
        };
        // `GetChildCount(Cage)`: the scene's parked cage members. One pass over
        // the pool, because the cage is scene-wide and a Hatcher only fires
        // while something is still in it.
        let parked = core::cell::Cell::new(
            self.actors
                .iter()
                .flatten()
                .filter(|a| a.scene == region.scene && a.parked_baby())
                .count() as u16,
        );
        // Aspid and Blocker shots spawn after the actor pass (the pool is a
        // sibling field).
        let mut fires: [Option<(usize, [i32; 2], [i32; 2], ShotKind, u16, u16)>; 4] = [None; 4];
        // The same deferral for a release: the baby that answers one is another
        // actor in the pool this loop already holds.
        let mut releases: [Option<([i32; 2], [i32; 2])>; RELEASES] = [None; RELEASES];
        // At most one SUMMON a tick: one boss, and `Actions` carries one of
        // these per state change.
        let mut summoned: Option<(usize, u8, i32, u16)> = None;
        let mut waved: [Option<(usize, [i32; 2], i32, u16)>; 3] = [None; 3];
        let mut effects: [Option<(usize, [i32; 2], i32, u16)>; 2] = [None; 2];
        // The Mawlek's spit and its Head's shot can land on the same tick.
        let mut sprays: [Option<(usize, [i32; 2], u8, [i32; 2], [i32; 2], u32)>; 2] = [None; 2];
        // Gruz Mother's burster releasing its reserve, and reserve flies that
        // died this tick (each one decrements the arena's `Battle Enemies`).
        let mut reserve_release: Option<[i32; 2]> = None;
        let mut reserve_deaths: u8 = 0;
        let mut runner_event = |event: RunnerEvent| {
            if let RunnerEventKind::Fire {
                velocity,
                offset,
                goop,
                shot_clip,
                impact_clip,
            } = event.kind
            {
                if let Some(slot) = fires.iter_mut().find(|f| f.is_none()) {
                    let origin = [event.position[0] + offset[0], event.position[1] + offset[1]];
                    let kind = if goop {
                        ShotKind::Goop
                    } else if impact_clip == moss_knight::BALL_SHOT {
                        ShotKind::GrassBall
                    } else if impact_clip == SPIKE_BALL {
                        ShotKind::SpikeBall
                    } else {
                        ShotKind::Spit
                    };
                    *slot = Some((event.scene, origin, velocity, kind, shot_clip, impact_clip));
                }
            } else if let RunnerEventKind::Summon {
                spawns,
                spawn_y,
                barrel_clip,
            } = event.kind
            {
                summoned = Some((event.scene, spawns, spawn_y, barrel_clip));
            } else if let RunnerEventKind::ReleaseReserve = event.kind {
                reserve_release = Some(event.position);
            } else if let RunnerEventKind::MawlekShots {
                count,
                speed,
                angles,
                seed,
            } = event.kind
            {
                if let Some(slot) = sprays.iter_mut().find(|s| s.is_none()) {
                    *slot = Some((event.scene, event.position, count, speed, angles, seed));
                }
            } else if let RunnerEventKind::Shockwave = event.kind {
                if let Some(slot) = waved.iter_mut().find(|w| w.is_none()) {
                    *slot = Some((event.scene, event.position, event.facing, NO_SPURT));
                }
            } else if let RunnerEventKind::GuardWave { spurt_clip } = event.kind {
                if let Some(slot) = waved.iter_mut().find(|w| w.is_none()) {
                    *slot = Some((event.scene, event.position, event.facing, spurt_clip));
                }
            } else if let RunnerEventKind::Effect { clip } = event.kind {
                if let Some(slot) = effects.iter_mut().find(|w| w.is_none()) {
                    *slot = Some((event.scene, event.position, event.facing, clip));
                }
            } else if let RunnerEventKind::Release { velocity } = event.kind {
                // The controller only fires while it can see a parked baby, so
                // this take is the one the cage just lost. host/hatcher.py
                // refuses a scene with more than RELEASES Hatchers, which is
                // what makes the slot search below always find one.
                parked.set(parked.get().saturating_sub(1));
                let slot = releases.iter_mut().find(|r| r.is_none());
                debug_assert!(
                    slot.is_some(),
                    "more Hatchers fired on one frame than the cook admits"
                );
                if let Some(slot) = slot {
                    *slot = Some((event.position, velocity));
                }
            } else {
                runner_event(event);
            }
        };
        // sync_region above seated this region, so the table is its own.
        debug_assert!(
            self.placed_key.is_none() || self.placed_key == crate::world::actors_key(region)
        );
        let (placement_of, spec_of) = (self.placement, self.placed_spec);
        // SAFETY: single-threaded; only this pass reads and writes it.
        let far_tick = unsafe {
            FAR_TICK = FAR_TICK.wrapping_add(1);
            FAR_TICK
        };
        let far_on = !far_held_off();
        let mut far_lines = 0u32;
        let mut far_steps = 0u32;
        // All three Gulka rooms carry this module. The returned mask is
        // local to this tick and is the only way to reach spike_contact.
        let spikes = if self.spikes == 0 || !crate::modules::require(crate::modules::FSM3_AIM) { 0 } else {
            Shot::spike_triggers(&mut self.shots, &mut self.spikes, region.scene, attacks)
        };
        for (slot, actor) in self
            .actors
            .iter_mut()
            .enumerate()
            .filter_map(|(slot, a)| Some((slot, a.as_mut()?)))
            .filter(|(_, a)| a.scene == region.scene)
        {
            let Some(spec) = spec_of[slot] else {
                continue;
            };
            if actor.baby().is_some() {
                // `Death` recycles instead of removing, on the frame after the
                // one the kill was counted on: a dead baby has no corpse, so it
                // draws nothing and its contact damage is already zero there.
                if actor.health.dead {
                    let (placement, _) =
                        crate::world::region_actor(region, placement_of[slot] as usize)
                            .expect("a seated slot's placement");
                    actor.park_baby(&placement, spec);
                }
                // A parked baby is `Inert` inside a cage the source parks off
                // the map. It has no senses, no body and no draw, so it stops
                // here rather than paying the resident-view lookup below.
                if actor.parked_baby() {
                    continue;
                }
            }
            // A reserve fly waiting under the room is `Fly Spawn`'s, which the
            // source parks off the map: no senses, no body, no draw.
            if actor.parked_reserve() {
                // A Vengefly King summon on its spawner's way in: the tween, then the fly, alert.
                if let Runtime::Vengefly(fly) = &mut actor.runtime {
                    if fly.descend != 0 {
                        let (y, done) = summon_descend(fly.descend);
                        actor.y += y;
                        fly.descend -= 1;
                        fly.alert = done;
                    }
                }
                continue;
            }
            // `Destroy`'s `DestroySelf` removed the source object, so a bird
            // that has flown does not advance, draw or answer the nail. It is
            // taken here rather than in `advance` because the nail pass below
            // would otherwise keep hitting a body nothing can see.
            if actor
                .pigeon()
                .is_some_and(|b| b.phase() == hk_sim::pigeon::Phase::Gone)
            {
                continue;
            }
            // Sightings belong to the scene. GP1 can receive HERO CAST SPELL
            // even before her view is reached. Neither runner has a collider,
            // so skip the region lookup and edge copy for their entire lives.
            let gp3 = if let Some(h) = actor.hornet_encounter() {
                if h.controller.gone() {
                    continue;
                }
                if !h.controller.sighting().has_body() {
                    actor.advance_body(spec, room, 0, terrain(&[]), context, &mut runner_event);
                    continue;
                }
                Some(h.controller.phase())
            } else {
                None
            };
            // WalkLeftRight keeps running independently of the Knight/camera.
            // A cooked view boundary is not a source scene or FSM boundary.
            let (x, y) = actor.corpse.map_or((actor.x, actor.y), |c| (c.x, c.y));
            // ponytail: with a whole scene resident, only actors within one view of
            // the active view advance; farther ones hold their state (source Unity
            // keeps simulating them). Widen or drop when a scene needs it.
            let b = region.bounds;
            // The False Knight's last jump breaks the arena floor and it falls
            // two dozen units into the room below, out of range of a hero still
            // standing on what is left: it keeps falling there, as it does in
            // the source, rather than hanging where the range ends.
            // GP3 needs the terrain of her own view for the landing, even off camera.
            let near = crate::world::contains(
                [
                    b[0] - NEAR[0],
                    b[1] - NEAR[1],
                    b[2] + NEAR[0],
                    b[3] + NEAR[1],
                ],
                x,
                y,
            ) || actor.false_knight().is_some_and(|boss| {
                boss.controller.phase() == hk_sim::false_knight::Phase::DeathFall
            }) || gp3.is_some_and(|phase| phase != hk_sim::hornet_encounter::Phase::Idle);
            // A far actor never advances, so its view is looked up only if the
            // nail reaches it below; the lookup has no side effects to reorder.
            let in_view = crate::world::contains(region.bounds, x, y);
            let deferred = !in_view && !near;
            // After a view change every near off-view actor can miss its
            // cached region in the same tick, and each miss walks the bank:
            // service the pad before each lookup so the pass never spans a
            // VBlank without a poll.
            let mut other = if in_view || deferred {
                None
            } else {
                #[cfg(not(test))]
                crate::input::checkpoint();
                resident(region.scene, x, y, &mut actor.located)
            };
            let (terrain_region, terrain_room) =
                other.as_ref().map_or((region, room), |(r, room)| (r, room));
            let available = near
                && terrain_region.scene == region.scene
                && crate::world::contains(terrain_region.collision_bounds, x, y);
            // A flash still at its full length was set by a hit last tick: `InfectedEnemyEffects.RecieveHitEffect`'s
            // glow, puff and spatter, at the body, along the blow (from the Knight's side). The False Knight's flash is
            // the white one (`white`); his own hit is `boss_fx::HIT`.
            if actor.health.flash == FLASH_TICKS && spec.infected && actor.false_knight().is_none() {
                let b = actor.bounds(spec);
                let at = [b[0] / 2 + b[2] / 2, b[1] / 2 + b[3] / 2];
                crate::hit_fx::infected(at, if at[0] < player.x { -1 } else { 1 });
                if actor.health.dead {
                    let (kind, down) = actor.death_kind();
                    crate::hit_fx::died([actor.x, actor.y - down], kind);
                }
            }
            if !actor.health.dead {
                actor.health.tick();
            }
            actor.health.tick_flash();
            if available {
                context.cage_children = parked.get();
                actor.advance_in_view(
                    spec,
                    state,
                    region,
                    room,
                    terrain_region,
                    terrain_room,
                    context,
                    &mut runner_event,
                );
            } else if gp3 == Some(hk_sim::hornet_encounter::Phase::JumpOut)
                || actor.pigeon().is_some_and(|bird| {
                    // No terrain solve. The scene-wide spell and one-shot
                    // entry check can reach a perch outside the active view.
                    context.spell_cast
                        || bird.near_gone != 0
                        || bird.phase() == hk_sim::pigeon::Phase::Flying
                })
            {
                // Above the last collision view the two-second Jump Out
                // continues to Destroy. Never fabricate a floor in In Air.
                actor.advance_body(spec, room, 0, terrain(&[]), context, &mut runner_event);
            } else if deferred
                && far_on
                && (far_tick.wrapping_add(slot as u32)) % FAR_RATE == 0
                && actor.far_patroller()
            {
                let start = far_line();
                // A patroller on a fixed path needs no terrain: no view lookup, no edge copy (FSM_TERRAIN empty).
                unsafe { FSM_TERRAIN = (core::ptr::null(), 0) }
                context.cage_children = parked.get();
                for _ in 0..FAR_RATE {
                    // `terrain(&[])`: the same edge reader type as `advance_in_view`'s, so no second copy of the body step is linked.
                    actor.advance_body(spec, room, 0, terrain(&[]), context, &mut runner_event);
                }
                // SAFETY: single-threaded probes.
                unsafe {
                    HK_FAR_STEPS = HK_FAR_STEPS.wrapping_add(FAR_RATE);
                    HK_FAR_TICKS = HK_FAR_TICKS.wrapping_add(u32::from(far_steps == 0));
                }
                far_steps += FAR_RATE;
                let lines = u32::from(far_line().wrapping_sub(start));
                far_lines += lines;
                // SAFETY: single-threaded probes; `far_lines` is this tick's running total, so its last value is the tick's.
                unsafe {
                    HK_FAR_LINES = HK_FAR_LINES.wrapping_add(lines);
                    HK_FAR_LINES_MAX = HK_FAR_LINES_MAX.max(far_lines);
                }
            }
            // HealthManager.Die's `Battle Enemies` decrement, once per fly.
            if let Runtime::Gruzzer(fly) = &mut actor.runtime {
                if fly.reserve && actor.health.dead && !fly.reported {
                    fly.reported = true;
                    reserve_deaths = reserve_deaths.saturating_add(1);
                }
            }
            if actor.health.dead {
                continue;
            }
            // Hornet's sightings carry no HealthManager and no DamageHero: no nail, spell, Dream
            // Nail or contact pass reaches her.
            if matches!(actor.runtime, Runtime::HornetEncounter(_)) {
                continue;
            }
            if (actor.runner().is_some() || actor.zombie_shield().is_some())
                && (!available || actor.spawn_state == SpawnState::Blocked)
            {
                continue; // no attack/recoil sensing against an unavailable terrain owner
            }
            let bounds = actor.hurt_bounds(spec);
            // What a Glowing Womb hatchling's `Enemy Range` and `Damager` meet (game/src/womb.rs): every enemy that answers
            // a hit here, by the box the hits are tested against.
            crate::womb::note_target(slot, actor.source_id, [actor.x, actor.y], bounds);
            // Gruz Mother answers the nail through its own box and phases, and
            // hurts from `Hero Damager` rather than its body.
            if let Some(mut boss) = actor.gruz() {
                let mut reached = false;
                for attack in attacks.iter().filter(|a| a.class != Class::Dream) {
                    if actor.health.dead {
                        break;
                    }
                    let (hit_box, hit) =
                        actor.strike_gruz(&mut boss, spec, &|b| attack.hits(b), attack.damage);
                    let slash = attack.class == Class::Slash;
                    reached |= slash && hit_box;
                    if hit.landed() {
                        events.hits += 1;
                        events.thorn_hits += u16::from(attack.source == hk_sim::hero_attack::Source::Thorns);
                        if slash {
                            crate::hero_params::soul_gain(vitals, cheats);
                        }
                    }
                    if hit == Hit::Killed {
                        events.kills += 1;
                        events.death = actor.death_kind().0;
                    }
                }
                if reached {
                    nail_answer(vitals, response, attacks, player);
                }
                let (frame, _) = boss.frame_box(spec.bounds);
                let b = boss.body(frame);
                let hurt_box = [
                    actor.x + b[0],
                    actor.y + b[1],
                    actor.x + b[2],
                    actor.y + b[3],
                ];
                events.dream_reaction(&mut actor.dream_taken, spec.dream_soul, attacks, hurt_box);
                if !actor.health.dead && boss.controller.hurts() {
                    let d = boss.body(crate::gruz_art::GZ_DAMAGER_BOX);
                    if overlap(
                        body,
                        [
                            actor.x + d[0],
                            actor.y + d[1],
                            actor.x + d[2],
                            actor.y + d[3],
                        ],
                    ) {
                        events.damage_hero(
                            vitals,
                            cheats,
                            player,
                            actor.x,
                            hk_sim::gruz_mother::CONTACT_DAMAGE,
                        );
                    }
                }
                actor.seat_gruz(boss);
                continue;
            }
            // A dormant Moss Knight's collider is off: the nail meets only its Wake Box.
            if actor.moss_knight().is_some() && moss_knight::strike_asleep(actor, attacks, player.x) {
                continue;
            }
            // The Mawlek answers through one HealthManager reached by two boxes,
            // clashes with the nail on a live swipe, and hurts from its body
            // and from each swiping arm.
            if let Some(mut boss) = actor.mawlek() {
                let mut reached = false;
                // EnemyDeathEffects' corpse fling, away from the hero: 60
                // degrees for a side hit, straight for up and down.
                let away = if actor.x >= player.x { 1 } else { -1 };
                let speed = crate::mawlek_art::MW_CORPSE_FLING;
                let fling = |kind: u16| hk_sim::components::death_fling(kind, away, speed);
                for attack in attacks.iter().filter(|a| a.class != Class::Dream) {
                    if actor.health.dead {
                        continue;
                    }
                    let (hit_box, hit) = actor.strike_mawlek(
                        &mut boss,
                        spec,
                        &|b| attack.hits(b),
                        attack.damage,
                        fling(attack.kind),
                    );
                    let slash = attack.class == Class::Slash;
                    reached |= slash && hit_box;
                    if hit.landed() {
                        events.hits += 1;
                        events.thorn_hits += u16::from(attack.source == hk_sim::hero_attack::Source::Thorns);
                        if slash {
                            crate::hero_params::soul_gain(vitals, cheats);
                        }
                    }
                }
                let mut damage = if overlap(body, bounds) { spec.health.contact_damage } else { 0 };
                for arm in 0..2 {
                    if !boss.arm_hitbox[arm] {
                        continue;
                    }
                    let slash = attacks.slash();
                    let arm_box = MawlekRuntime::relative(crate::mawlek_art::MW_ARM_HITBOX[arm], actor.x, actor.y);
                    if slash.is_none() && !overlap(body, arm_box) {
                        continue;
                    }
                    let blade = MawlekRuntime::swipe(arm, actor.x, actor.y);
                    let (hurt, parry) = blade_contact(
                        &blade, body, slash, player, crate::hero_params::get(cheats).slash_scale, &mut boss.parried[arm],
                    );
                    if parry {
                        reached = true;
                        unsafe { HK_MW_PARRIES = HK_MW_PARRIES.saturating_add(1) }
                    }
                    if hurt {
                        damage = hk_sim::mawlek::CONTACT_DAMAGE;
                    }
                }
                if reached {
                    nail_answer(vitals, response, attacks, player);
                }
                events.dream_reaction(&mut actor.dream_taken, spec.dream_soul, attacks, bounds);
                if !actor.health.dead && damage != 0 {
                    events.damage_hero(vitals, cheats, player, actor.x, damage);
                }
                actor.seat_mawlek(boss);
                continue;
            }
            // The boss answers the nail through two HealthManagers rather than
            // one and hurts the hero from the Hitter as well as its own body,
            // so it does not take the shared Runner/flyer path below.
            if let Some(mut boss) = actor.false_knight() {
                // Fall Barrel Control arms damages_enemy for 10 only on a nail
                // hit. Reuse the boss's normal armour, exposed head and stun
                // rules without granting the hero SOUL or a second nail recoil.
                for slot in &mut self.shots {
                    let Some(shot) = slot else { continue };
                    if shot.scene as usize != region.scene { continue; }
                    let Some(b) = shot.bat_barrel(attacks.slash()) else { continue };
                    let (contact, hit) = actor.strike_false_knight(
                        &mut boss, spec, &|target| overlap(b, target) && shot.box_contact(target, &[]), 10,
                    );
                    if contact {
                        shot.break_barrel();
                        *slot = None;
                        events.hits += u16::from(hit.landed());
                    }
                }
                let mut reached = false;
                for attack in attacks.iter().filter(|a| a.class != Class::Dream) {
                    let (hit_box, hit) = actor.strike_false_knight(
                        &mut boss,
                        spec,
                        &|b| attack.hits(b),
                        attack.damage,
                    );
                    let slash = attack.class == Class::Slash;
                    reached |= slash && hit_box;
                    if hit.landed() {
                        events.hits += 1;
                        events.thorn_hits += u16::from(attack.source == hk_sim::hero_attack::Source::Thorns);
                        if slash {
                            crate::hero_params::soul_gain(vitals, cheats);
                            // The nail's centre is where hkref's streaks start (`boss_fx::HIT`).
                            let at = attack.centre();
                            crate::boss_fx::request(crate::boss_fx::HIT, at[0], at[1], actor.scene);
                        }
                    }
                }
                if reached {
                    nail_answer(vitals, response, attacks, player);
                }
                events.dream_reaction(&mut actor.dream_taken, spec.dream_soul, attacks, bounds);
                // The body's own DamageHero, which the stagger switches off, and
                // the `Hitter` trigger the attacks switch on, which reaches
                // nearly eight units ahead of the body the source never moves.
                let mut damage = 0;
                if boss.contact_damage != 0 && overlap(body, bounds) {
                    damage = boss.contact_damage;
                }
                if boss.hitter && overlap(body, boss.hitter_box(actor.x, actor.y)) {
                    damage = hk_sim::false_knight::CONTACT_DAMAGE;
                }
                if damage != 0 {
                    events.damage_hero(vitals, cheats, player, actor.x, damage);
                }
                actor.seat_false_knight(boss);
                continue;
            }
            events.dream_reaction(&mut actor.dream_taken, spec.dream_soul, attacks, bounds);
            let shell = actor.acid_flyer_shell(spec);
            // A compact-tier family's Shell (the Acid Walker's): its own HealthManager blocks every hit; no DamageHero.
            let fsm_shell = actor.fsm_shell();
            let bouncer = actor.big_bouncer(spec);
            let tile = actor.mosquito_tile(spec);
            let slash = attacks.slash();
            // Every attack meets the one `HealthManager.Hit` and `TakeDamage`, the spells first. A fireball passes through
            // what it hits (Fireball Control only listens for the terrain layer), so the enemy's own invulnerability window
            // is what stops it hitting twice.
            let (mut slashed, mut refused) = (false, false);
            let mut hits = attacks.iter().filter(|a| a.class != Class::Dream);
            loop {
                let hit = hits.next();
                let nail = hit.is_some_and(|h| h.class == Class::Slash);
                let spike = if let Some(h) = hit {
                    if !(h.hits(bounds) || nail && tile.is_some_and(|t| h.hits(t))) {
                        continue;
                    }
                    None
                } else if spikes != 0 {
                    let Some(direction) = Shot::spike_contact(&mut self.shots, spikes, bounds) else { break };
                    Some(direction)
                } else {
                    break;
                };
                if deferred && other.is_none() {
                    other = resident(region.scene, x, y, &mut actor.located);
                }
                let (terrain_region, terrain_room) =
                    other.as_ref().map_or((region, room), |(r, room)| (r, room));
                // `HealthManager::Hit` tests `IsBlockingByDirection` after the
                // evasion window and before `TakeDamage`, which is where
                // `ActorHealth::hit` already puts the invincible test. So the
                // Zombie Shield's live `SetInvincible` rides in as that flag,
                // with the cardinal `DirectionUtils::GetCardinalDirection`
                // would have produced: 0 right, 1 up, 2 left, 3 down. A raised
                // front shield leaves the down one open, which is the pogo.
                let source = hit.map(|h| h.source);
                let thorns = source == Some(hk_sim::hero_attack::Source::Thorns);
                let womb = source == Some(hk_sim::hero_attack::Source::Hatchling);
                let cardinal = if let Some(direction) = spike {
                    direction
                } else if thorns {
                    // The wedge (Hit R/U/L/D) that reaches the actor.
                    let at = hit.unwrap().centre();
                    hk_sim::thorns::cardinal(
                        bounds[0] / 2 + bounds[2] / 2 - at[0],
                        bounds[1] / 2 + bounds[3] / 2 - at[1],
                    )
                } else if womb {
                    // A hatchling's `Damager` has `direction` 0 and no `circleDirection`: its hit always comes from the
                    // right (`HitInstance.GetActualDirection`, cardinal 0).
                    0
                } else {
                    hit.unwrap().cardinal()
                };
                // The slash kind and side the recoil and the corpse are thrown by.
                let (kind, facing) = match cardinal {
                    0 => (0, 1),
                    1 => (2, hit.map_or(1, |h| h.facing)),
                    2 => (0, -1),
                    _ => (3, hit.map_or(1, |h| h.facing)),
                };
                // Thorns and a hatchling are attack type Generic, which no `Spell Vulnerable` tag lets past
                // `IsBlockingByDirection`: they are refused as the nail is. A spell passes every shield but a shut
                // Blocker's shell, which answers for every cardinal while `SetInvincible` is up.
                let health_params = if nail || thorns || womb || spike.is_some() || actor.blocker().is_some() {
                    actor.blocking_params(spec, cardinal)
                } else {
                    spec.health
                };
                // NailSlash finds `BigBouncer` on the Acid Flyer's body and
                // calls BounceHigh for a down-slash instead of Bounce.
                if nail {
                    let hit = hit.unwrap();
                    slashed = true;
                    if vitals.can_control() && !actor.buried() {
                        if bouncer && hit.pogo() {
                            response.bounce_high(crate::hero_params::nail_response(), player);
                        } else {
                            response.contact(crate::hero_params::nail_response(), hit.kind, hit.facing, player);
                        }
                    }
                }
                // Spike Ball Activate sets damages_enemy to 5 Generic damage.
                match actor.health.strike(health_params, hit.map_or(5, |h| h.damage)) {
                    Hit::Damaged | Hit::Killed => {
                        events.hits += 1;
                        events.thorn_hits += u16::from(thorns);
                        events.womb_hits += u16::from(womb);
                        crate::hit_fx::blow(cardinal);
                        if actor.health.dead {
                            events.kills += 1;
                            events.womb_kills += u16::from(womb);
                            events.death = actor.death_kind().0;
                            crate::actor_persistence::killed(actor.scene, actor.source_id);
                            if let Some(runner) = actor.runner_mut() {
                                runner.die();
                                actor.emit_runner(RunnerEventKind::Destroy, &mut runner_event);
                            }
                            // The Shield's walk loop rides a Runner voice too.
                            if actor.zombie_shield().is_some() {
                                actor.emit_runner(RunnerEventKind::Destroy, &mut runner_event);
                            }
                            match &mut actor.runtime {
                                Runtime::Climber(c) => c.controller.die(),
                                Runtime::Vengefly(f) => f.controller.die(),
                                Runtime::Gruzzer(f) => f.controller.die(),
                                Runtime::AcidFlyer(f) => f.die(),
                                Runtime::Mosquito(m) => m.die(),
                                Runtime::MossWalker(m) => m.die(),
                                Runtime::MossCharger(m) => m.die(),
                                Runtime::FatFly(f) => f.die(),
                                Runtime::Baldur(r) => r.die(),
                                Runtime::Aspid(a) => a.die(),
                                Runtime::Hatcher(h) => h.die(),
                                // A baby is not removed: `Death` puts it back in
                                // the cage, which the next tick does through
                                // `park_baby` so the kill is counted first.
                                Runtime::HatcherBaby(_) => {}
                                Runtime::ZombieShield(z) => z.controller.die(),
                                Runtime::MossKnight(k) => k.controller.die(),
                                Runtime::VengeflyKing(_) | Runtime::MegaMossCharger(_) => {}
                                Runtime::HuskGuard(g) => {
                                    g.controller.die();
                                    g.run_loop = false;
                                    // The corpse's `Sound` state, as it spawns.
                                    husk_guard_heard(HG_DEATH);
                                    crate::scene_sfx::play(crate::scene_sfx::ZOMBIE_GUARD_DEATH);
                                }
                                Runtime::Blocker(b) => {
                                    b.controller.die();
                                    crate::blocker_terrain::killed(actor.scene, actor.source_id);
                                }
                                Runtime::Pigeon(p) => p.die(),
                                // Never struck: the pass above skips her.
                                Runtime::HornetEncounter(_) => {}
                                // The False Knight answers the nail through its
                                // own branch above and never reaches this one.
                                Runtime::Crawler(_)
                                | Runtime::Runner(_)
                                | Runtime::Static { .. }
                                | Runtime::FsmActor(_)
                                | Runtime::FalseKnight(_)
                                | Runtime::Mawlek(_)
                                | Runtime::GruzMother(_) => {}
                            }
                            if actor.vengefly_king().is_some() {
                                vengefly_king::died(actor);
                            }
                            if actor.mega_moss_charger().is_some() {
                                mega_moss_charger::died(actor, (kind < 2).then_some(-facing));
                            }
                            state.enemy_death_particles(
                                region,
                                actor.source_id,
                                [actor.x, actor.y, 0],
                            );
                            if let Some(corpse_spec) = spec.corpse {
                                let mut corpse = hk_sim::Corpse::spawn(
                                    *corpse_spec,
                                    actor.x,
                                    actor.y,
                                    kind,
                                    facing,
                                    actor.source_id,
                                );
                                // EmitCorpse chooses world X sign from the hit cardinal,
                                // cancelling the parent actor sign for horizontal strikes.
                                corpse.facing = if kind < 2 {
                                    -facing
                                } else {
                                    actor.walk.direction
                                };
                                // `EmitCorpse` turns only a corpse with a body: a held one (the Husk Guard's,
                                // the Blocker's) faces as its enemy stood.
                                if actor.husk_guard().is_some() {
                                    corpse.facing = -actor.walk.direction;
                                } else if actor.blocker().is_some() {
                                    corpse.facing = actor.initial_direction as i32;
                                } else if actor.immobile().is_some() {
                                    corpse.facing = actor.walk.direction;
                                }
                                actor.corpse = Some(corpse);
                                if let Some(turn) = actor.corpse_turn() {
                                    turn.throw(corpse.vx);
                                }
                            }
                        }
                        // Through the live parameter stack, like the damage
                        // above it: SoulGain adds Soul Catcher and Soul Eater
                        // to the same 11 the cooked base carries.
                        if nail {
                            crate::hero_params::soul_gain(vitals, cheats);
                        }
                        // HealthManager TOOK DAMAGE precedes Recoil's global
                        // horizontal event. RecoilByDirection ignores a request
                        // while already recoiling; accepted damage still reacts.
                        let begin_recoil = actor.runner().is_none() || actor.recoil_left == 0;
                        if !actor.health.dead {
                            // `Hanging` waits for TAKE DAMAGE alone.
                            if actor.vengefly_king().is_some() {
                                vengefly_king::took_damage(actor);
                            }
                            // Recoil's HIT RIGHT / HIT LEFT (speed 0), which only `Charge` answers.
                            if actor.mega_moss_charger().is_some() {
                                mega_moss_charger::struck(actor, cardinal);
                            }
                            // `Fatty Fly Attack`'s global TAKE DAMAGE: the wind-up, from anywhere.
                            if let Runtime::FatFly(f) = &mut actor.runtime {
                                if crate::modules::require(crate::modules::FAT_FLY) {
                                    f.controller.took_damage();
                                    if let Some(t) = f.tree() {
                                        t.took_damage([actor.x, actor.y], [player.x, player.y]);
                                    }
                                }
                            }
                            // TAKE DAMAGE wakes a Dormant Husk Guard.
                            if let Runtime::HuskGuard(guard) = &mut actor.runtime {
                                for action in guard.controller.took_damage().iter() {
                                    if let hk_sim::husk_guard::Action::Play(_) = action {
                                        guard.animation_tick = 0;
                                    }
                                }
                            }
                            if let Some(mut runner) = actor.runner() {
                                let actions = runner.took_damage(player.x, actor.x);
                                actor.apply_runner_actions(&mut runner, actions, &mut runner_event);
                                if kind < 2 && begin_recoil {
                                    let senses = actor.runner_senses(
                                        &runner,
                                        spec,
                                        room,
                                        context,
                                        terrain_room.counts[5],
                                        &terrain(
                                            actor_edges(
                                                state,
                                                region,
                                                room,
                                                terrain_region,
                                                terrain_room,
                                            )
                                            .0,
                                        ),
                                    );
                                    #[cfg(feature = "dev-ram-8m")]
                                    let actions = actor.horizontal_recoil(
                                        &mut runner,
                                        senses,
                                        spec,
                                        terrain_room.counts[5],
                                        &terrain(actor_edges(state, region, room, terrain_region, terrain_room).0),
                                    );
                                    #[cfg(not(feature = "dev-ram-8m"))]
                                    let actions =
                                        runner.controller.horizontal_recoil(senses, |w, e| {
                                            RunnerRuntime::choose(&mut runner.rng, w, e)
                                        });
                                    actor.apply_runner_actions(
                                        &mut runner,
                                        actions,
                                        &mut runner_event,
                                    );
                                }
                                actor.runtime = Runtime::Runner(runner);
                            }
                        }
                        // `HealthManager::TakeDamage` sends TOOK DAMAGE, which
                        // `Blocker Control` answers with a global transition
                        // into `Hit Pause` from wherever it was. A blocked hit never
                        // reaches TakeDamage, so a shut Blocker is untouched.
                        if let Runtime::Blocker(blocker) = &mut actor.runtime {
                            if !actor.health.dead {
                                blocker.controller.took_damage();
                            }
                        }
                        if let Some(mut fly) = actor.vengefly() {
                            if !actor.health.dead {
                                let (edges, _) =
                                    actor_edges(state, region, room, terrain_region, terrain_room);
                                let senses = actor.vengefly_senses(
                                    context,
                                    terrain_room.counts[5],
                                    &terrain(edges),
                                );
                                let actions = fly.controller.took_damage(senses);
                                fly.apply(actions);
                            }
                            actor.runtime = Runtime::Vengefly(fly);
                        }
                        let dead = actor.health.dead;
                        if let Some(climber) = actor.climber_mut() {
                            // Recoil.OnHandleFreeze: freeze in place with the Stun
                            // clip; no displacement recoil for this kinematic body.
                            if !dead {
                                let actions = climber.controller.freeze();
                                for action in actions.iter() {
                                    match action {
                                        hk_sim::climber::Action::Velocity(v) => {
                                            climber.velocity = v
                                        }
                                        hk_sim::climber::Action::Play(clip) => {
                                            climber.clip = clip;
                                            climber.animation_tick = 0;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        } else if begin_recoil {
                            let (at, vy) = ([actor.x, actor.y], actor.vy);
                            if let (Some(roller), true) =
                                (actor.baldur_mut(), kind < 2 && !dead)
                            {
                                // Recoil's global RECOIL HORIZONTAL: Recoil Decel resets the roll speed.
                                let actions = baldur_tree_recoil(roller, at, vy)
                                    .unwrap_or_else(|| roller.controller.horizontal_recoil());
                                for action in actions.iter() {
                                    match action {
                                        hk_sim::baldur::Action::VelocityX(v) => roller.vx = v,
                                        hk_sim::baldur::Action::Play(clip) => {
                                            roller.clip = clip;
                                            roller.animation_tick = 0;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            // HealthManager remembers the direction only for actual hits.
                            if let Runtime::FsmActor(f) = &mut actor.runtime {
                                f.attack_direction = match kind {
                                    2 => 1,
                                    3 => 3,
                                    _ if facing > 0 => 0,
                                    _ => 2,
                                };
                            }
                            // `Recoil.RecoilByDirection` scales the speed by the hit's `magnitudeMult`: Heavy Blow's on the
                            // nail slashes (charm 15), else 1; 1.5 on the fireball and on Thorns, 0 on a hatchling.
                            let magnitude = match source {
                                Some(hk_sim::hero_attack::Source::Nail) => crate::hero_params::get(cheats).nail_magnitude,
                                Some(hk_sim::hero_attack::Source::Hatchling) => 0,
                                None => ONE,
                                _ => 3 * ONE / 2,
                            };
                            actor.start_recoil(spec, kind, facing, magnitude);
                        }
                    }
                    // `HealthManager::Invincible` sends BLOCKED HIT, which only
                    // the four Shield states answer: the bump, then the chain.
                    Hit::Blocked => {
                        // `BLOCKED HIT` -> `Line Loop`, which bursts it out of the grass (its
                        // preventInvincibleEffect keeps the block silent).
                        let at = [actor.x, actor.y];
                        if let Runtime::MossCharger(m) = &mut actor.runtime {
                            if crate::modules::require(crate::modules::MOSS_CHARGER) {
                                let step = moss_charger_tree_blocked(m, cardinal, at)
                                    .unwrap_or_else(|| m.controller.blocked_hit(cardinal));
                                if step.play.is_some() {
                                    m.animation_tick = 0;
                                }
                            }
                        }
                        // The Moss Knight's HealthManager leaves preventInvincibleEffect off while
                        // awake (its `Sleep` alone sets it), so its blocks spawn `Block Hit` too.
                        let at = [actor.x, actor.y];
                        if let Runtime::MossKnight(knight) = &mut actor.runtime {
                            knight.controller.blocked_hit();
                            block_hit(actor, spec, cardinal, player);
                            events.blocked += 1;
                        }
                        if let Runtime::ZombieShield(shield) = &mut actor.runtime {
                            let actions = shield.controller.blocked_hit();
                            if !actions.is_empty() {
                                shield.animation_tick = 0;
                            }
                            // Its HealthManager leaves preventInvincibleEffect off, so `Invincible`
                            // spawns `Block Hit` and its `sword_hit_reject`. (The Acid Flyer's and the
                            // bosses' set it: their blocks are silent. The Moss Knight's is set only
                            // while it sleeps.)
                            block_hit(actor, spec, cardinal, player);
                            events.blocked += 1;
                        }
                        // A shut Blocker's shell rings too.
                        if actor.blocker().is_some() {
                            block_hit(actor, spec, cardinal, player);
                            events.blocked += 1;
                        }
                        refused = true;
                        // ...and sends BLOCKED DOWN to the object for a down-slash (the Acid Walker's `Blocked Down`).
                        if cardinal == 3 {
                            actor.fsm_blocked_down();
                        }
                    }
                    _ => {}
                }
            }
            // `Invincible` sets evasionByHitRemaining 0.15 s. Two blows of one tick land as one, whichever is refused.
            if refused && actor.health.evasion_ticks == 0 {
                actor.health.evasion_ticks = hk_sim::acid_flyer::BLOCK_EVASION_TICKS;
            }
            if slashed {
                // The body answered the nail; its shell does not as well.
            } else if let (Some(hit), Some(b)) = (slash, fsm_shell) {
                // The Acid Walker's Shell: its HealthManager blocks every direction (`Invincible`: Block Hit and the
                // reject sound, as preventInvincibleEffect is off), Block Bounce forwards a down-slash's BLOCKED DOWN to
                // the object, and the nail answers it as any enemy (a bounce from above).
                if hit.hits(b) && vitals.can_control() {
                    block_hit(actor, spec, hit.cardinal(), player);
                    events.blocked += 1;
                    if hit.cardinal() == 3 {
                        actor.fsm_blocked_down();
                    }
                    response.contact(crate::hero_params::nail_response(), hit.kind, hit.facing, player);
                }
            } else if let (Some(hit), Some(shell)) = (slash, shell) {
                // The detached `Shell` holds no HealthManager: a slash there
                // only tinks (its recoils are NailSlash's own) or, from above,
                // takes an ordinary Bounce.
                if hit.hits(shell) && vitals.can_control() {
                    // The Shell's TinkEffect: `Block Hit v2`.
                    crate::scene_sfx::tink();
                    response.contact(crate::hero_params::nail_response(), hit.kind, hit.facing, player);
                }
            }
            // The Acid Flyer's Shell carries its own DamageHero.
            let touched = (overlap(body, bounds) || shell.is_some_and(|b| overlap(body, b)))
                && !actor.buried();
            let mut damage = if touched {
                actor.health.contact_damage(spec.health)
            } else {
                0
            };
            // `Swipe`, armed for its clip: a second DamageHero whose collider
            // follows the clip's frames (the raised club, then the slam).
            let mut swipe_tick = 0;
            if let Some(guard) = actor.husk_guard() {
                if guard.swipe_left != 0 {
                    let elapsed = hk_sim::husk_guard::SWIPE_TICKS - guard.swipe_left;
                    if let Some(e) = state.guard_swipe(region, guard.controller.facing(), [actor.x, actor.y], elapsed) {
                        events.wall_break = Some(e);
                    }
                    if hk_sim::husk_guard::swipe_hits(
                        guard.controller.facing(),
                        [actor.x, actor.y],
                        elapsed,
                        body,
                    ) {
                        damage = hk_sim::husk_guard::SWIPE_DAMAGE;
                        swipe_tick = u32::from(elapsed) + 1;
                    }
                }
            }
            // The Moss Knight's `Slash Hitbox` / `Slash2 Hitbox` (DamageHero 1) while switched on.
            if actor.moss_knight().is_some() {
                let (hurt, parry) = moss_knight::slash_hits(actor, body, slash, player, cheats);
                if parry && !slashed {
                    nail_answer(vitals, response, attacks, player);
                }
                if hurt {
                    damage = 1;
                }
            }
            // The Husk Warrior's sword: the nail meets it (`nail_clash_tink`) before it can hurt.
            let at = [actor.x, actor.y];
            if let Some(shield) = actor.zombie_shield_mut() {
                let mut points = [[0; 2]; 7];
                if let Some(blade) = shield.controller.sword_box(at, &mut points) {
                    let (hurt, parry) = blade_contact(
                        blade, body, slash, player, crate::hero_params::get(cheats).slash_scale, &mut shield.parried,
                    );
                    if parry && !slashed {
                        nail_answer(vitals, response, attacks, player);
                    }
                    if hurt {
                        damage = 1;
                    }
                } else {
                    shield.parried = false;
                }
            }
            // The Shaker's gas hurts through its hit box's polygon (DamageHero 1).
            if actor.gas_touch(body) {
                damage = 1;
            }
            if damage != 0 {
                let health = vitals.health;
                events.damage_hero(vitals, cheats, player, actor.x, damage);
                // Journey telemetry: the last actor whose contact took masks (its source id, and 1 for a Moss Walker).
                if vitals.health < health {
                    unsafe {
                        HK_HURT_BY = actor.source_id;
                        HK_HURT_BY_WALKER = u32::from(actor.moss_walker().is_some());
                    }
                }
                // Journey telemetry: a swipe that took masks, and its tick in the clip (1 based).
                if swipe_tick != 0 && vitals.health < health {
                    unsafe {
                        HK_HG_SWIPE_HITS = HK_HG_SWIPE_HITS.saturating_add(1);
                        if HK_HG_SWIPE_TICK == 0 {
                            HK_HG_SWIPE_TICK = swipe_tick;
                        }
                    }
                }
            }
        }
        for (scene, position, velocity, kind, shot_clip, impact_clip) in fires.into_iter().flatten()
        {
            self.spawn_shot(scene, position, velocity, kind, shot_clip, impact_clip);
        }
        for (scene, origin, count, speed, angles, mut rng) in sprays.into_iter().flatten() {
            for _ in 0..count {
                let velocity = hk_sim::mawlek::shot_velocity(&mut rng, speed, angles);
                self.spawn_shot(
                    scene,
                    origin,
                    velocity,
                    ShotKind::Mawlek,
                    crate::mawlek_art::SHOT as u16,
                    crate::mawlek_art::SHOT_IMPACT as u16,
                );
            }
        }
        for (position, velocity) in releases.into_iter().flatten() {
            self.release_baby(region.scene, position, velocity);
        }
        if let Some(at) = reserve_release {
            self.release_reserve(region.scene, at);
        }
        if reserve_deaths != 0 {
            unsafe { HK_GZ_FLY_DEATHS = HK_GZ_FLY_DEATHS.saturating_add(reserve_deaths as u32) }
            for actor in self
                .actors
                .iter_mut()
                .flatten()
                .filter(|a| a.scene == region.scene)
            {
                if let Runtime::GruzMother(boss) = &mut actor.runtime {
                    for _ in 0..reserve_deaths {
                        boss.arena.enemy_died();
                    }
                }
            }
        }
        for (scene, position, dir, spurt) in waved.into_iter().flatten() {
            self.spawn_wave(scene, position, dir, spurt);
        }
        // `Kill Zombies`: the Zombies of the arena's scene still standing go, one a tick, with no corpse and no Geo; each
        // leaves in the boss's own burst (boss_fx::BURST, the orange of its `BossLook`) where it stood, as the original's
        // orange burst leaves nothing of it. One the nail killed before has died its own death already.
        let ordered = unsafe { MINIONS_KILLED };
        if ordered != 0 {
            let scene = (ordered - 1) as usize;
            let mut standing = 0u8;
            let mut taken = false;
            for actor in self.actors.iter_mut().flatten() {
                if actor.scene != scene || actor.runner().is_none() || actor.health.dead {
                    continue;
                }
                if taken {
                    standing += 1;
                    continue;
                }
                taken = true;
                actor.health.hp = 0;
                actor.health.dead = true;
                actor.geo_paid = true;
                // Not a recorded kill either: `Kill Zombies` takes them out with no corpse and no Geo (unverified
                // against the original's journal; the walk-journal-* walks do not cover it).
                actor.journal = hk_sim::NO_JOURNAL;
                actor.corpse = None;
                // TakeDamage 9999 is a death like any other: it writes the Zombie's `PersistentBoolItem`
                // (semiPersistent in Crossroads_10_boss), so a return before a bench rest finds it gone.
                crate::actor_persistence::killed(actor.scene, actor.source_id);
                crate::boss_fx::request(crate::boss_fx::BURST, actor.x, actor.y, scene);
                unsafe { HK_MINIONS_KILLED = HK_MINIONS_KILLED.wrapping_add(1) };
            }
            if standing == 0 {
                unsafe { MINIONS_KILLED = 0 };
            }
        }
        if let Some((scene, spawns, spawn_y, barrel_clip)) = summoned {
            self.summon_site = Some((scene as u8, spawn_y, barrel_clip));
            self.summon.summon(spawns);
        }
        // `Determine Spawns` / `Spawn` / `Check Spawns`: one barrel a frame at
        // most, and one `u8` test a frame while the summoner is idle, which is
        // every frame of every other room in the game.
        if let Some((scene, spawn_y, clip)) = self.summon_site {
            if let Some(x) = self.summon.tick() {
                self.spawn_barrel(scene as usize, [x, spawn_y], clip);
                unsafe { HK_FK_BARRELS = HK_FK_BARRELS.saturating_add(1) }
            }
        }
        // The Shade Cloak's dash and the Dive both pass contact damage.
        let shadow = player.ignores_contact();
        let hurt = self.tick_shots(
            region,
            body,
            room.counts[5],
            &state.edge_reader(region, room),
            |damage, direction| {
                cheats.hurt(
                    vitals,
                    crate::VITAL_PARAMS,
                    damage,
                    direction,
                    false,
                    shadow,
                )
            },
        );
        if hurt != Hurt::Ignored {
            events.hurt = hurt;
        }
        if self.waves.iter().any(Option::is_some) {
            let hurt = self.tick_waves(
                region,
                body,
                room.counts[5],
                &state.edge_reader(region, room),
                |damage, direction| {
                    cheats.hurt(
                        vitals,
                        crate::VITAL_PARAMS,
                        damage,
                        direction,
                        false,
                        shadow,
                    )
                },
            );
            if hurt != Hurt::Ignored {
                events.hurt = hurt;
            }
        }
        // Greenpath's Hornet, while her arena's module is resident (game/src/enemies/hornet.rs).
        #[cfg(feature = "hornet")]
        if region.scene == hornet::HORNET_ART_SCENE && crate::modules::loaded(crate::modules::HORNET) {
            // Her terrain is the view she stands in, which is not always the Knight's (the actors' `resident` lookup).
            let view_at = |x: i32, y: i32| resident(region.scene, x, y, unsafe { &mut *core::ptr::addr_of_mut!(HORNET_LOCATED) });
            hornet::tick(&mut events, player, vitals, response, attacks, cheats, body, camera, state, region, room, view_at);
        }
        events
    }
    /// Create the immutable visible working set before preparing the GPU cache.
    pub fn prepare_draws(&self, region: &Region, room: &Room, camera: (i32, i32)) -> Draws {
        let mut draws = Draws {
            shade: 128,
            entries: [None; MAX_DRAWS],
            len: 0,
            keys: 0,
        };
        for (slot, actor) in self
            .actors
            .iter()
            .enumerate()
            .filter_map(|(slot, a)| Some((slot, a.as_ref()?)))
            .filter(|(_, a)| a.scene == region.scene)
        {
            let Some(spec) = self.spec_in(slot, region, actor.source_id) else {
                continue;
            };
            if let Some(boss) = actor.false_knight() {
                draw_false_knight(&mut draws, room, actor, &boss, camera);
                continue;
            }
            if let Some(boss) = actor.mawlek() {
                draw_mawlek(&mut draws, room, actor, &boss, camera);
                continue;
            }
            if let Some(boss) = actor.gruz() {
                draw_gruz(&mut draws, room, actor, &boss, camera);
                continue;
            }
            if let (Some(knight), false) = (actor.moss_knight(), actor.health.dead) {
                moss_knight::draw(&mut draws, room, actor, knight, spec, camera);
                continue;
            }
            if let Some(king) = actor.vengefly_king() {
                vengefly_king::draw(&mut draws, room, actor, king, spec, camera);
                continue;
            }
            if let Some(m) = actor.mega_moss_charger() {
                mega_moss_charger::draw(&mut draws, room, actor, m, spec, camera);
                continue;
            }
            // A summon's spawner draws as it descends, its colour from black (`shade`); a parked reserve does not.
            draws.shade = match actor.runtime {
                Runtime::FsmActor(ref f) if f.dying && f.fixed_acc > 30
                    && is_gulka(f.family) => gulka_sizzle(f.fixed_acc),
                Runtime::Vengefly(f) if f.descend != 0 => summon_shade(f.descend),
                _ if actor.parked_reserve() => continue,
                _ => 128,
            };
            let mut fsm_turn = 0;
            let (clip_id, animation_tick, position, facing) = if actor.fsm_ready() {
                // A killed object plays its death clip out and is gone; the art faces left (-1 native), turned below.
                let Some((clip, tick, turn, facing)) = actor.fsm_draw(spec) else { continue };
                fsm_turn = turn;
                (clip, tick, actor.corpse.map_or((actor.x, actor.y), |c| (c.x, c.y)), facing)
            } else if actor.health.dead {
                let (Some(corpse), Some(corpse_spec)) = (actor.corpse, spec.corpse) else {
                    continue;
                };
                if !corpse.visible() {
                    continue;
                }
                fsm_turn = actor.corpse_angle();
                (
                    corpse.clip(*corpse_spec),
                    corpse.animation_tick,
                    (corpse.x, corpse.y),
                    corpse.facing,
                )
            } else if let Some(runner) = actor.runner() {
                (
                    runner.clip(spec),
                    runner.animation_tick,
                    (actor.x, actor.y),
                    runner.facing(),
                )
            } else if let Some(climber) = actor.climber() {
                (
                    climber.clip(spec),
                    climber.animation_tick,
                    (actor.x, actor.y),
                    actor.walk.direction,
                )
            } else if let Some(fly) = actor.vengefly() {
                // The source sprite faces left (-1 native, +1 mirrored), as the Crawler.
                (
                    fly.clip(spec),
                    fly.animation_tick,
                    (actor.x, actor.y),
                    fly.controller.facing(),
                )
            } else if let Some(fly) = actor.gruzzer() {
                (
                    spec.walk_clip,
                    fly.animation_tick,
                    (actor.x, actor.y),
                    fly.controller.facing(),
                )
            } else if let Some(m) = actor.moss_walker() {
                (
                    m.clip(spec),
                    m.animation_tick,
                    (actor.x, actor.y),
                    m.draw_pose(spec, actor.spawn_quarter).0,
                )
            } else if let Some(f) = actor.fat_fly() {
                let clip = match f.clip() {
                    hk_sim::fat_fly::Clip::Fly => spec.walk_clip,
                    hk_sim::fat_fly::Clip::Attack => match spec.controller {
                        ActorController::FatFly { attack_clip, .. } => attack_clip,
                        _ => spec.walk_clip,
                    },
                };
                (clip, f.animation_tick, (actor.x, actor.y), f.facing())
            } else if let Some(m) = actor.moss_charger() {
                // `SetMeshRenderer` off in the tuft. The art faces right at scale +1, which this
                // draw path calls -1.
                if !m.visible() {
                    continue;
                }
                (
                    m.clip(spec),
                    m.animation_tick,
                    (actor.x, actor.y),
                    -m.dir(),
                )
            } else if let Some(m) = actor.mosquito() {
                (
                    m.clip(spec),
                    m.animation_tick,
                    (actor.x, actor.y),
                    m.facing(),
                )
            } else if let Some(fly) = actor.acid_flyer() {
                (
                    fly.clip(spec),
                    fly.animation_tick,
                    (actor.x, actor.y),
                    actor.walk.direction,
                )
            } else if let Some(roller) = actor.baldur() {
                (
                    roller.clip(spec),
                    roller.animation_tick,
                    (actor.x, actor.y),
                    roller.facing(),
                )
            } else if let Some(aspid) = actor.aspid() {
                (
                    aspid.clip(spec),
                    aspid.animation_tick,
                    (actor.x, actor.y),
                    aspid.facing(),
                )
            } else if let Some(hatcher) = actor.hatcher() {
                (
                    hatcher.clip(spec),
                    hatcher.animation_tick,
                    (actor.x, actor.y),
                    hatcher.facing(),
                )
            } else if let Some(baby) = actor.baby() {
                // A parked baby is inside the cage, which the source keeps off
                // the map. Nothing draws it there, and skipping it here is also
                // what keeps a full cage inside the per-frame animation budget.
                if actor.parked_baby() {
                    continue;
                }
                (
                    spec.walk_clip,
                    baby.animation_tick,
                    (actor.x, actor.y),
                    baby.facing(),
                )
            } else if let Some(shield) = actor.zombie_shield() {
                (
                    shield.clip(spec),
                    shield.animation_tick,
                    (actor.x, actor.y),
                    shield.controller.facing(),
                )
            } else if let Some(guard) = actor.husk_guard() {
                // The FSM's `Facing Right` is localScale +1, and the cooked art is
                // the sprite as authored at +1, which faces right in the original
                // (hkref frames, hero on each side). This draw path expresses +1
                // as -1, so the sprite takes minus the facing.
                (
                    guard.clip(spec),
                    guard.animation_tick,
                    (actor.x, actor.y),
                    -guard.controller.facing(),
                )
            } else if let Some(blocker) = actor.blocker() {
                // The Blocker never turns: the sprite keeps the mirror the cook
                // read off its transform for as long as it lives.
                let (dx, dy) = blocker.controller.hit_offset(blocker.animation_tick);
                (
                    blocker.clip(spec),
                    blocker.animation_tick,
                    (actor.x + dx, actor.y + dy),
                    actor.initial_direction as i32,
                )
            } else if let Some(bird) = actor.pigeon() {
                // `Destroy` removes the GameObject, so a flown bird draws
                // nothing rather than hanging wherever its last tick left it.
                if bird.phase() == hk_sim::pigeon::Phase::Gone {
                    continue;
                }
                (
                    bird.clip(spec),
                    bird.animation_tick,
                    (actor.x, actor.y),
                    bird.facing(),
                )
            } else if let Some(sighted) = actor.hornet_encounter() {
                if sighted.controller.gone() {
                    continue;
                }
                (
                    sighted.clip,
                    sighted.animation_tick,
                    (actor.x, actor.y),
                    sighted.controller.facing(),
                )
            } else if let Some(animation_tick) = actor.immobile() {
                // A family actor whose room came without its state block (`spawn_fsm_actor`).
                let ActorController::Static { idle_clip } = spec.controller else {
                    continue;
                };
                (
                    idle_clip,
                    animation_tick,
                    (actor.x, actor.y),
                    actor.walk.direction,
                )
            } else {
                (
                    if actor.walk.turn_remaining != 0 {
                        spec.turn_clip
                    } else {
                        spec.walk_clip
                    },
                    actor.walk.animation_tick,
                    (actor.x, actor.y),
                    actor.walk.direction,
                )
            };
            assert!((clip_id as usize) < room.counts[4]);
            let clip = room.clip(clip_id as usize);
            let elapsed = hk_sim::fixed::mul_div_floor(animation_tick, clip[2], 60 * 65536);
            let mode = clip[3] & 65535;
            let start = clip[3] >> 16;
            let frame = if mode == 0 {
                elapsed % clip[1]
            } else if mode == 1 && elapsed >= clip[1] {
                start + (elapsed - start) % (clip[1] - start)
            } else {
                elapsed.min(clip[1] - 1)
            };
            let frame_index = (clip[0] + frame) as usize;
            let f = room.frame(frame_index);
            let base = u32_at(f, 0) as usize;
            // A live Climber's sprite turns with its transform (Q16 degrees).
            // The corners below are placed as M * R(angle) * F * local, with M
            // the screen mirror (`position.0 - x`) and F the facing mirror. A
            // Climber faces -1 (F = M), so R(-angle) makes that R(angle): the
            // source's unmirrored rotation. Passing +angle drew the mirror image
            // of the source pose on every surface.
            let rotation = actor
                .climber()
                .filter(|_| !actor.health.dead)
                .map(|c| -c.controller.rotation())
                // A compact-tier object keeps its placement's quarter turn, or turns as its tree turns it.
                // `fsm_turn` is a spinning corpse's too.
                .or_else(|| (actor.fsm_ready() || fsm_turn != 0).then(|| -fsm_turn))
                // A wall or roof Moss Walker is drawn under its transform.
                .or_else(|| {
                    actor
                        .moss_walker()
                        .map(|m| m.draw_pose(spec, actor.spawn_quarter).1)
                        .filter(|r| *r != 0)
                })
                // The lunge's FaceAngle, by the same M * R * F reading: the
                // transform's z angle, negated (Q12 turns to Q16 degrees).
                .or_else(|| {
                    actor.mosquito().filter(|_| !actor.health.dead).map(|m| {
                        let [c, s] = m.rotation();
                        -(psx_math::sincos::atan2_q12(s, c) as i32 * 5760)
                    })
                })
                .or_else(|| actor.pigeon().map(|b| hk_sim::pigeon::draw_turn(b.phase(), b.velocity())))
                .unwrap_or(0);
            let turn = (rotation != 0).then(|| crate::world::debris::Rotation::new(rotation));
            let project = |b: [i32; 4]| {
                let corners = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
                let mut verts = [(0i16, 0i16); 4];
                for (v, &(x, y)) in verts.iter_mut().zip(corners.iter()) {
                    let [x, y] = match turn {
                        Some(t) => t.apply([x * facing, y]),
                        None => [x * facing, y],
                    };
                    let x = position.0 - x - camera.0;
                    let y = position.1 + y - camera.1;
                    *v = (
                        (160 + psx_math::int32::mul_shr_i32(x >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
                        (120 - psx_math::int32::mul_shr_i32(y >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
                    );
                }
                verts
            };
            // `EmitInfectedEffects` flashes the corpse as a hit does (`SpriteFlash.flashInfected`); the large deaths' do not.
            let flash = if actor.health.dead && actor.death_kind().0 == crate::hit_fx::Death::Large {
                0
            } else {
                actor.health.flash
            };
            // A frame of the room's actor bank (game/src/actor_bank.rs) draws the parts of its sprite from the bank's bytes.
            if base as u16 == crate::actor_bank::marker() {
                let (sprite, _) =
                    crate::actor_bank::frame_sprite(core::array::from_fn::<_, 4, _>(|i| i32_at(f, 4 + i * 4)));
                crate::actor_bank::pieces(sprite, |piece| {
                    let verts = project(piece.bounds);
                    if verts.iter().all(|v| v.0 < 0)
                        || verts.iter().all(|v| v.0 >= 320)
                        || verts.iter().all(|v| v.1 < 0)
                        || verts.iter().all(|v| v.1 >= 240)
                    {
                        return;
                    }
                    if !draws.can_push(piece.key) {
                        return draw_left_out();
                    }
                    draws.push_part(piece.key, verts, flash, piece.clut, (piece.width, piece.height));
                });
                continue;
            }
            // An actor frame past one 64x64 animation slot binds a rectangle of
            // them, the way NPC art already does, and each tile is its own quad
            // over its own share of the frame's world box. The grid rides in the
            // frame's first texture, so an actor whose art fits one slot pays
            // one texture read and never enters the tile arithmetic.
            let (cols, rows) = room.texture(base).tile_grid();
            for tile in 0..cols * rows {
                let (texture, b) = if cols * rows == 1 {
                    (
                        base,
                        core::array::from_fn::<_, 4, _>(|i| i32_at(f, 4 + i * 4)),
                    )
                } else {
                    room.frame_tile(frame_index, tile)
                };
                let verts = project(b);
                // Culled per tile, so an actor leaning out of the view spends
                // neither a quad nor an animation slot on the part off screen.
                if verts.iter().all(|v| v.0 < 0)
                    || verts.iter().all(|v| v.0 >= 320)
                    || verts.iter().all(|v| v.1 < 0)
                    || verts.iter().all(|v| v.1 >= 240)
                {
                    continue;
                }
                if !draws.can_push(texture as u16) {
                    draw_left_out();
                    continue;
                }
                draws.push(
                    texture as u16,
                    verts,
                    flash,
                );
            }
        }
        #[cfg(feature = "hornet")]
        if region.scene == hornet::HORNET_ART_SCENE && crate::modules::loaded(crate::modules::HORNET_ART) {
            hornet::draw(&mut draws, room, camera);
        }
        for shot in self
            .shots
            .iter()
            .flatten()
            .filter(|s| s.scene as usize == region.scene)
        {
            if shot.kind == ShotKind::GrassBall {
                if crate::modules::require(crate::modules::MOSS_KNIGHT) {
                    moss_knight::draw_ball(&mut draws, room, shot.shot_clip, (shot.x, shot.y), camera);
                }
                continue;
            }
            if shot.kind == ShotKind::Mawlek {
                let clip = if shot.impact {
                    shot.impact_clip
                } else {
                    shot.shot_clip
                } as usize;
                if let Some(sprite) = crate::mawlek_art::BANK.frame(clip, shot.animation_tick) {
                    push_sprite_if_room(
                        &mut draws,
                        room,
                        &crate::mawlek_art::BANK,
                        sprite,
                        (shot.x, shot.y),
                        -1,
                        camera,
                        Some(shot),
                    );
                }
                continue;
            }
            let clip_id = if shot.impact {
                shot.impact_clip
            } else {
                shot.shot_clip
            } as usize;
            assert!(clip_id < room.counts[4]);
            let clip = room.clip(clip_id);
            let elapsed = hk_sim::fixed::mul_div_floor(shot.animation_tick, clip[2], 60 * 65536);
            let frame = if clip[3] & 65535 == 0 {
                elapsed % clip[1]
            } else {
                elapsed.min(clip[1] - 1)
            };
            let f = room.frame((clip[0] + frame) as usize);
            let b = core::array::from_fn::<_, 4, _>(|i| i32_at(f, 4 + i * 4));
            let verts = if shot.kind == ShotKind::SpikeBall {
                project_box_turned(
                    b.map(|d| shot.spike_scale(d)), (shot.x, shot.y), -1, camera, 0,
                    Some(crate::world::debris::Rotation::new(-shot.spike_angle())),
                )
            } else if shot.is_barrel() {
                // The shared projection reflects X after the turn. Reflect
                // the input and reverse the angle to preserve sprite facing.
                project_box_turned(
                    b.map(|d| shot.barrel_scale(d)), (shot.x, shot.y), -1, camera, 0,
                    Some(crate::world::debris::Rotation::new(-shot.barrel_angle())),
                )
            } else {
                shot.bullet_verts(b, camera)
            };
            if verts.iter().all(|v| v.0 < 0)
                || verts.iter().all(|v| v.0 >= 320)
                || verts.iter().all(|v| v.1 < 0)
                || verts.iter().all(|v| v.1 >= 240)
            {
                continue;
            }
            let texture = u32_at(f, 0) as u16;
            if !draws.can_push(texture) {
                draw_left_out();
                continue;
            }
            draws.push(texture, verts, 0);
        }
        // The False Knight's wave shows every spurt, as the original's dense wave is; a Husk Guard's,
        // in a room with little art, every third (which shows each of the clip's 3-tick frames once
        // along the trail rather than paying a quad for all eighteen).
        for (_, wave, spurt) in self
            .waves
            .iter()
            .flatten()
            .filter(|(id, _, _)| *id as usize == region.scene)
        {
            if *spurt == NO_SPURT {
                for (x, age) in wave.spurts(wave_params(*spurt), 1) {
                    let sprite = crate::fk_art::sprite(crate::fk_art::SPURT, age as u32);
                    push_sprite_if_room(
                        &mut draws,
                        room,
                        &crate::fk_art::BANK,
                        sprite,
                        (x, wave.y),
                        -(wave.dir as i32),
                        camera,
                        None,
                    );
                }
            } else {
                for (x, age) in wave.spurts(wave_params(*spurt), 3) {
                    push_frame_if_room(
                        &mut draws,
                        room,
                        clip_frame_index(room, *spurt, age as u32),
                        (x, wave.y),
                        -(wave.dir as i32),
                        camera,
                    );
                }
            }
        }
        draws
    }
}
/// The False Knight's landing or slam of this tick, for the frame to raise the dust of
/// (host/hk-cook/src/break_effects/fx.rs `collect_boss`): the kind (`fk_dust_kind`; 0 none), his x
/// and his scene. Kept here, as three words, so that the long actor loop makes no call for it.
static mut FK_DUST: [i32; 3] = [0; 3];
/// 1 dust (a landing, a rage slam), 3 dust and mist (a slam), 7 dust, mist and sparks (the entrance).
const fn fk_dust_kind(effect: hk_sim::false_knight::Effect) -> i32 {
    use hk_sim::false_knight::Effect;
    match effect {
        Effect::LandingShake | Effect::RageSlam => 1,
        Effect::Slam => 3,
        Effect::EntranceLanding => 7,
        _ => 0,
    }
}
/// The dust to raise this tick, if any: (scene, x, kind).
#[inline(never)]
pub fn take_fk_dust() -> Option<(usize, i32, i32)> {
    let [kind, x, scene] = unsafe { core::mem::replace(&mut *(&raw mut FK_DUST), [0; 3]) };
    (kind != 0).then_some((scene as usize, x, kind))
}
/// A wave's cooked numbers: the False Knight's, or the Husk Guard's stomp.
const NO_SPURT: u16 = u16::MAX;
fn wave_params(spurt: u16) -> &'static hk_sim::shockwave::Params {
    if spurt == NO_SPURT {
        &crate::fk_art::WAVE
    } else {
        &hk_sim::husk_guard::WAVE
    }
}
/// The frame a room clip shows `tick` 60 Hz ticks in, played once.
fn clip_frame_index(room: &Room, clip: u16, tick: u32) -> usize {
    let clip = room.clip(clip as usize);
    let elapsed = hk_sim::fixed::mul_div_floor(tick, clip[2], 60 * 65536);
    (clip[0] + elapsed.min(clip[1] - 1)) as usize
}
/// One actor-space box drawn at `position`, mirrored when `facing` is 1, the
/// way every actor frame here is.
fn project_box(
    b: [i32; 4],
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
) -> [(i16, i16); 4] {
    let corners = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
    let mut verts = [(0i16, 0i16); 4];
    for (v, &(x, y)) in verts.iter_mut().zip(corners.iter()) {
        let x = position.0 - x * facing - camera.0;
        let y = position.1 + y - camera.1;
        *v = (
            (160 + psx_math::int32::mul_shr_i32(x >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
            (120 - psx_math::int32::mul_shr_i32(y >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
        );
    }
    verts
}
/// Draws one sprite of a boss art bank (`boss_art::Bank`) part by part at `at`, facing `facing`, on the
/// play plane. Shared and resident: the Moss Knight (`moss_walker` module) and the Vengefly King
/// (`gruz_mother` module) both draw through it, and a module may not call into another module.
fn draw_bank_parts(
    draws: &mut Draws,
    room: &Room,
    bank: &crate::boss_art::Bank,
    sprite: usize,
    at: (i32, i32),
    facing: i32,
    camera: (i32, i32),
    flash: u8,
) {
    for i in 0..bank.parts(sprite) {
        let (texture, b) = bank.part(room, sprite, i);
        let verts = project_box_at_depth(b, at, facing, camera, 0);
        if offscreen(&verts) || !draws.can_push(texture) {
            continue;
        }
        draws.push(texture, verts, flash);
    }
}
fn offscreen(verts: &[(i16, i16); 4]) -> bool {
    verts.iter().all(|v| v.0 < 0)
        || verts.iter().all(|v| v.0 >= 320)
        || verts.iter().all(|v| v.1 < 0)
        || verts.iter().all(|v| v.1 >= 240)
}
/// `project_box` for an object `depth` (Q16 units) behind the play plane:
/// everything it draws shrinks towards the camera's centre by the camera's
/// distance over its own.
fn project_box_at_depth(
    b: [i32; 4],
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
    depth: i32,
) -> [(i16, i16); 4] {
    if depth == 0 {
        return project_box(b, position, facing, camera);
    }
    project_box_turned(b, position, facing, camera, depth, None)
}
/// `project_box_at_depth` for an object that is also turned about its own origin (Q16 degrees, as the actor draw's rotation
/// reads it: the mirror, then the turn).
// Out of line: inlined, its loop is unrolled into the Hornet art module, whose room has no sector to spare.
#[inline(never)]
fn project_box_turned(
    b: [i32; 4],
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
    depth: i32,
    turn: Option<crate::world::debris::Rotation>,
) -> [(i16, i16); 4] {
    #[inline(never)]
    fn toward_centre(v: i32, nearest: i32) -> i32 {
        hk_sim::fixed::mul_div_i32(v, CAMERA_DISTANCE, nearest)
    }
    let nearest = CAMERA_DISTANCE + depth;
    let corners = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
    let mut verts = [(0i16, 0i16); 4];
    for (v, &(x, y)) in verts.iter_mut().zip(corners.iter()) {
        let [x, y] = match turn {
            Some(t) => t.apply([x * facing, y]),
            None => [x * facing, y],
        };
        let (mut x, mut y) = (position.0 - x - camera.0, position.1 + y - camera.1);
        if depth != 0 {
            x = toward_centre(x, nearest);
            y = toward_centre(y, nearest);
        }
        *v = (
            (160 + psx_math::int32::mul_shr_i32(x >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
            (120 - psx_math::int32::mul_shr_i32(y >> 8, crate::KNIGHT_SCALE as i32, 20)) as i16,
        );
    }
    verts
}
/// Enemy pictures left out because the frame's list was full: a missing piece, never a stop.
#[unsafe(no_mangle)]
pub static mut HK_ENEMY_DRAWS_LEFT_OUT: u32 = 0;
#[cold]
#[inline(never)]
fn draw_left_out() {
    // SAFETY: single-threaded; a probe the walks read.
    unsafe { HK_ENEMY_DRAWS_LEFT_OUT = HK_ENEMY_DRAWS_LEFT_OUT.wrapping_add(1) }
}
/// Every part of one cooked boss sprite, culled part by part.
fn push_sprite(
    draws: &mut Draws,
    room: &Room,
    bank: &crate::boss_art::Bank,
    sprite: usize,
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
    flash: u8,
    depth: i32,
) {
    for i in 0..bank.parts(sprite) {
        let (texture, b) = bank.part(room, sprite, i);
        let verts = project_box_at_depth(b, position, facing, camera, depth);
        if offscreen(&verts) {
            continue;
        }
        if draws.len >= MAX_DRAWS
            || (draws.keys >= MAX_VISIBLE && crate::render::streamed(texture as usize))
        {
            draw_left_out();
            continue;
        }
        draws.push(texture, verts, flash);
    }
}
/// A sprite that yields to the budget instead of asserting: the wave's spurts
/// One room frame (every tile of it), yielding to the budget like the above:
/// the Husk Guard's spurts, which are ordinary actor-bank frames.
fn push_frame_if_room(
    draws: &mut Draws,
    room: &Room,
    frame: usize,
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
) {
    let (_, cols, rows) = room.frame_grid(frame);
    for tile in 0..cols * rows {
        let (texture, b) = room.frame_tile(frame, tile);
        let verts = project_box(b, position, facing, camera);
        if offscreen(&verts) {
            continue;
        }
        if draws.len >= MAX_DRAWS || draws.keys >= MAX_VISIBLE {
            return;
        }
        draws.push(texture as u16, verts, 0);
    }
}
/// A sprite that yields to the budget instead of asserting (see below).
fn push_sprite_if_room(
    draws: &mut Draws,
    room: &Room,
    bank: &crate::boss_art::Bank,
    sprite: usize,
    position: (i32, i32),
    facing: i32,
    camera: (i32, i32),
    bullet: Option<&Shot>,
) {
    for i in 0..bank.parts(sprite) {
        let (texture, b) = bank.part(room, sprite, i);
        let verts = match bullet {
            Some(shot) => shot.bullet_verts(b, camera),
            None => project_box(b, position, facing, camera),
        };
        if offscreen(&verts) {
            continue;
        }
        let streamed = crate::render::streamed(texture as usize);
        if draws.len >= MAX_DRAWS || (streamed && draws.keys >= MAX_VISIBLE) {
            return;
        }
        draws.push(texture, verts, 0);
    }
}
/// The False Knight and everything that hangs off it: `Floor Control`'s floor
/// sprites behind, then the body, the `Head` in the open armour and the
/// `Death Head` once it has dropped out.
fn draw_false_knight(
    draws: &mut Draws,
    room: &Room,
    actor: &Actor,
    boss: &FalseKnightRuntime,
    camera: (i32, i32),
) {
    let floor = crate::battle_gates::floor();
    let floor_art: &[u16] = match floor {
        crate::battle_gates::FLOOR_CRACKED => &crate::fk_art::FK_FLOOR_CRACKED,
        crate::battle_gates::FLOOR_BROKEN => &crate::fk_art::FK_FLOOR_BROKEN,
        _ => &[],
    };
    let [ax, ay] = crate::fk_art::FK_FLOOR_ANCHOR;
    for &sprite in floor_art {
        push_sprite(
            draws,
            room,
            &crate::fk_art::BANK,
            sprite as usize,
            (ax, ay),
            -1,
            camera,
            0,
            0,
        );
    }
    // `Dormant` hangs the body inside the ceiling slab above the arena, where
    // the room's own scenery covers it in the source. Actor draws here are
    // not depth sorted against scenery, so the closer answer is to draw
    // nothing until it drops. A won arena never leaves `Dormant`.
    if boss.controller.phase() == hk_sim::false_knight::Phase::Dormant {
        return;
    }
    let facing = boss.facing();
    let position = (actor.x, actor.y);
    let bank = &crate::fk_art::BANK;
    push_sprite(
        draws,
        room,
        bank,
        boss.body_sprite(),
        position,
        facing,
        camera,
        white(actor.health.flash),
        0,
    );
    if let Some(sprite) = boss.head_sprite() {
        push_sprite(
            draws,
            room,
            bank,
            sprite,
            position,
            facing,
            camera,
            white(actor.health.flash),
            0,
        );
    }
    if let Some(sprite) = boss.death_head_sprite() {
        let [x, y] = boss.death_head_at(actor.x, actor.y);
        push_sprite(draws, room, bank, sprite, (x, y), facing, camera, 0, 0);
    }
}
/// Brooding Mawlek, back to front as the children's z orders them: the arms
/// (z +0.01), the `Spit Effect` (+0.002), the Head (+0.001), the body (0) and
/// the Dummy (-0.001) in front. The body never mirrors (its Walker's
/// `preventScaleChange`), so every part but the Dummy and `Mawlek Arm L` is
/// drawn as authored; the corpse replaces all of it once the body dies.
fn draw_mawlek(
    draws: &mut Draws,
    room: &Room,
    actor: &Actor,
    boss: &MawlekRuntime,
    camera: (i32, i32),
) {
    use crate::mawlek_art as art;
    let bank = &art::BANK;
    let at = |offset: [i32; 2]| (actor.x + offset[0], actor.y + offset[1]);
    if actor.health.dead {
        if !boss.blown {
            let sprite = bank.sprite(art::CORPSE, boss.ticks[1] as u32);
            push_sprite(
                draws,
                room,
                bank,
                sprite,
                (actor.x, actor.y),
                -1,
                camera,
                0,
                0,
            );
        }
        return;
    }
    let depth = boss.controller.depth();
    let flash = actor.health.flash;
    for arm in 0..2 {
        if let Some(sprite) = boss.sprite(2 + arm) {
            push_sprite(
                draws,
                room,
                bank,
                sprite,
                at(art::MW_ARM_OFFSET[arm]),
                if arm == 0 { -1 } else { 1 },
                camera,
                flash,
                depth,
            );
        }
    }
    if boss.spit != 0 {
        if let Some(sprite) = bank.frame(art::SPIT, boss.spit as u32 - 1) {
            push_sprite_if_room(
                draws,
                room,
                bank,
                sprite,
                at(art::MW_SPIT_OFFSET),
                -1,
                camera,
                None,
            );
        }
    }
    if let Some(sprite) = boss.sprite(4) {
        push_sprite(
            draws,
            room,
            bank,
            sprite,
            at(art::MW_HEAD_OFFSET),
            -1,
            camera,
            flash,
            depth,
        );
    }
    if boss.mesh {
        if let Some(sprite) = boss.sprite(0) {
            push_sprite(
                draws,
                room,
                bank,
                sprite,
                (actor.x, actor.y),
                -1,
                camera,
                flash,
                depth,
            );
        }
    }
    if let Some(sprite) = boss.sprite(1) {
        let facing = -(boss.controller.dummy_scale() as i32);
        push_sprite(
            draws,
            room,
            bank,
            sprite,
            at(art::MW_DUMMY_OFFSET),
            facing,
            camera,
            flash,
            depth,
        );
    }
}
/// Gruz Mother, its corpse or its burster: one sprite of its bank at the
/// actor's transform, mirrored by its scale sign (art authored facing left).
fn draw_gruz(
    draws: &mut Draws,
    room: &Room,
    actor: &Actor,
    boss: &GruzRuntime,
    camera: (i32, i32),
) {
    if boss.controller.phase() == hk_sim::gruz_mother::Phase::Gone {
        return;
    }
    let bank = &crate::gruz_art::BANK;
    let Some(sprite) = bank.frame(boss.controller.clip() as usize, boss.tick as u32) else {
        return;
    };
    let flash = if actor.health.dead {
        0
    } else {
        actor.health.flash
    };
    let sink = if boss.controller.sunk() {
        hk_sim::gruz_mother::SLAM_SINK
    } else {
        0
    };
    push_sprite(
        draws,
        room,
        bank,
        sprite,
        (actor.x, actor.y - sink),
        boss.facing(),
        camera,
        flash,
        0,
    );
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
#[derive(Clone, Copy)]
struct Draw {
    texture: u16,
    verts: [(i16, i16); 4],
    /// `health.flash` of the actor this frame belongs to; 0 draws no flash.
    flash: u8,
    /// A bank part (`texture` is its animation-cache key, at or above `actor_bank::KEY_BASE`): its palette's CLUT word and size.
    clut: u16,
    size: (u8, u8),
    /// The modulation of its texels, 128 as authored (a summon's spawner fades in from 0).
    shade: u8,
}
/// One tick of a `Buzzer Summon`'s tween with `left` ticks to go: the y step of MoveBy (0, -8) over 1 s,
/// easeOutSine, and whether it is the last.
fn summon_descend(left: u8) -> (i32, bool) {
    use hk_sim::vengefly_king::{DESCEND, DESCEND_TICKS};
    let n = DESCEND_TICKS as i32;
    // sin(t / n * 90 degrees) times the drop, by the debris rotation table (Q16 degrees).
    let at = |t: i32| crate::world::debris::rotate([DESCEND, 0], t * 90 * ONE / n)[1];
    let t = n - left as i32;
    (at(t) - at(t + 1), left == 1)
}
/// The spawner's colour, a linear lerp from black to white over its second.
fn summon_shade(left: u8) -> u8 {
    let n = hk_sim::vengefly_king::DESCEND_TICKS as u32;
    (128 * (n - left as u32) / n) as u8
}
/// Whether `texture` is an actor bank part's key rather than a texture id of the room.
#[inline(always)]
fn is_part(texture: u16) -> bool {
    texture >= crate::actor_bank::KEY_BASE
}
pub struct Draws {
    entries: [Option<Draw>; MAX_DRAWS],
    len: usize,
    /// Of `len`, the draws that stream through an animation slot.
    keys: usize,
    /// The shade the next pushes take.
    shade: u8,
}
impl Draws {
    /// Poses are baked at 60 Hz, a local box per frame and its world position
    /// in `CROSSING_PATH` (both layers in clip order), so neither layer needs a
    /// separate actor or a runtime animation curve evaluator.
    pub fn crossing(&mut self, room: &Room, camera: (i32, i32), first: u8, tick: u8) {
        self.shade = 128;
        let mut path = 0;
        for (layer, start) in [(0, 6), (1, 62)] {
            let clip = room.clip(first as usize + layer);
            let index = tick.wrapping_sub(start) as u32;
            if tick >= start && index < clip[1] {
                if let Some(&[x, y]) = crate::scene_triggers::CROSSING_PATH.get(path + index as usize) {
                    let at = ((x as i32) << 8, (y as i32) << 8);
                    push_frame_if_room(self, room, (clip[0] + index) as usize, at, -1, camera);
                }
            }
            path += clip[1] as usize;
        }
    }

    #[inline(never)]
    fn can_push(&self, texture: u16) -> bool {
        self.len < MAX_DRAWS && (self.keys < MAX_VISIBLE
            || !(is_part(texture) || crate::render::streamed(texture as usize))
            || self.entries[..self.len].iter().flatten().any(|d| d.texture == texture))
    }
    fn push(&mut self, texture: u16, verts: [(i16, i16); 4], flash: u8) {
        self.push_part(texture, verts, flash, 0, (0, 0));
    }
    /// A draw of a room texture (`clut` and `size` unused) or of an actor bank part.
    fn push_part(&mut self, texture: u16, verts: [(i16, i16); 4], flash: u8, clut: u16, size: (u8, u8)) {
        let new_key = (is_part(texture) || crate::render::streamed(texture as usize))
            && !self.entries[..self.len].iter().flatten().any(|d| d.texture == texture);
        self.entries[self.len] = Some(Draw {
            texture,
            verts,
            flash,
            clut,
            size,
            shade: self.shade,
        });
        self.len += 1;
        if new_key {
            self.keys += 1;
        }
    }
    /// Asked after the Knight and the people of the room: a piece whose picture finds no slot left
    /// is taken out of the frame.
    pub fn append_needed(&mut self, needed: &mut [u16], len: &mut usize) {
        for slot in &mut self.entries {
            let Some(entry) = slot else { continue };
            // A texture in the scene's pages is already in VRAM.
            if !is_part(entry.texture) && !crate::render::streamed(entry.texture as usize) {
                continue;
            }
            if hk_sim::ascii::has(&needed[..*len], entry.texture) {
                continue;
            }
            if *len == needed.len() {
                draw_left_out();
                *slot = None;
                continue;
            }
            needed[*len] = entry.texture;
            *len += 1;
        }
    }
    pub fn draw(&self) -> u32 {
        for entry in self.entries.iter().flatten() {
            if is_part(entry.texture) {
                crate::actor_bank::draw_piece(entry.texture, entry.clut, entry.size.0, entry.size.1, entry.verts, entry.flash, entry.shade);
                continue;
            }
            let shade = entry.shade;
            crate::render::texture(entry.texture as usize, entry.verts, (shade, shade, shade));
            if entry.flash != 0 {
                crate::render::texture_flash(
                    entry.texture as usize,
                    entry.verts,
                    flash_tint(entry.flash),
                );
            }
        }
        self.len as u32
    }
}

#[cfg(test)]
mod fsm_body_tests {
    use super::*;

    #[test]
    fn slug_uses_its_own_box_as_it_turns() {
        let second = [-59860, -131807, 56243, 48975];
        assert_eq!(fsm_body_bounds(None, second, -65536, 0), [-56243, -131807, 59860, 48975]);
        assert_eq!(fsm_body_bounds(None, second, 65536, 0), second);
    }

    #[test]
    fn frame_takes_precedence_and_empty_specs_stay_empty() {
        let frame = [-2, -1, 4, 3];
        assert_eq!(fsm_body_bounds(Some(frame), [-4, -4, 4, 4], 65536, 1), [-3, -2, 1, 4]);
        assert_eq!(fsm_body_bounds(None, [0; 4], -65536, 0), NO_FRAME_BOX);
    }
}

#[cfg(test)]
mod shared_frame_tests {
    use super::*;
    #[test]
    fn shared_frames_draw_every_actor_without_spending_duplicate_cache_slots() {
        let mut draws = Draws { entries: [None; MAX_DRAWS], len: 0, keys: 0, shade: 128 };
        for i in 0..28 {
            let texture = (i % 5) as u16;
            assert!(draws.can_push(texture));
            draws.push(texture, [(0, 0); 4], 0);
        }
        assert_eq!((draws.len, draws.keys), (28, 5));
        let mut needed = [0; MAX_VISIBLE];
        let mut count = 0;
        draws.append_needed(&mut needed, &mut count);
        assert_eq!(count, 5);
    }
    #[test]
    fn true_unique_cache_overflow_is_refused_but_shared_frames_remain_drawable() {
        let mut draws = Draws { entries: [None; MAX_DRAWS], len: 0, keys: 0, shade: 128 };
        for texture in 0..MAX_VISIBLE {
            assert!(draws.can_push(texture as u16));
            draws.push(texture as u16, [(0, 0); 4], 0);
        }
        assert!(!draws.can_push(MAX_VISIBLE as u16));
        assert!(draws.can_push(0));
    }

    #[test]
    fn arena_peak_and_every_projectile_remain_visible_with_shared_textures() {
        let mut draws = Draws { entries: [None; MAX_DRAWS], len: 0, keys: 0, shade: 128 };
        for i in 0..28 {
            let texture = (i % 11) as u16;
            assert!(draws.can_push(texture));
            draws.push(texture, [(0, 0); 4], 0);
        }
        for i in 0..32 {
            let texture = (11 + i % 9) as u16;
            assert!(draws.can_push(texture));
            draws.push(texture, [(0, 0); 4], 0);
        }
        assert_eq!((draws.len, draws.keys), (60, 20));
    }
}

/// Call before world::State::strike so a prop's first destruction hit can still
/// bounce. Already-destroyed colliders are rejected by their stable source state.
pub fn pogo_contact(
    region: &Region,
    state: &State,
    player: &mut Player,
    attacks: &HeroAttacks,
    response: &mut hk_sim::NailResponse,
) -> bool {
    let Some(hit) = attacks.slash() else {
        return false;
    };
    for target in crate::world::pogo_targets(region) {
        if !hit.pogo() && !target.horizontal_and_up() {
            continue;
        }
        if target.breakable().is_some_and(|id| state.broken(id)) {
            continue;
        }
        let tinger = crate::battle_gates::armour_tinger(target.bounds());
        if tinger == Some(false) {
            continue;
        }
        if overlap(hit.bounds, target.bounds()) && target.hit_by(hit.points()) {
            // `FK Armour`'s `Tinger` is a TinkEffect as well as a bounce.
            if tinger.is_some() {
                crate::scene_sfx::tink();
            }
            response.contact(crate::hero_params::nail_response(), hit.kind, hit.facing, player);
            return true;
        }
    }
    false
}

/// The spawning contract, which is a reservation rather than an allocation:
/// the cage is seated with the scene and a release only changes state.
#[cfg(test)]
mod hatcher_pool_tests {
    use super::*;
    const CAGE: [i32; 2] = [100 * ONE, 100 * ONE];
    /// Where the fixture's placements stand; only the Hatcher wakes alert.
    const AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 0,
        x: 0,
        y: 0,
        initial_direction: -1,
        random_start_direction: false,
        start_alert: false,
        start_right: false,
        rotation_q16: 0,
        state: 0,
        journal: hk_sim::NO_JOURNAL,
    };
    const HATCHER_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5007,
        x: 20 * ONE,
        y: 20 * ONE,
        start_alert: true,
        ..AT
    };
    const BABY_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5010,
        x: CAGE[0],
        y: CAGE[1],
        ..AT
    };
    const BABY_1_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5011,
        ..BABY_AT
    };
    const BABY_2_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5012,
        ..BABY_AT
    };
    const HATCHER: ActorSpec = ActorSpec {
        controller: ActorController::Hatcher {
            fire_clip: 1,
            max_hatched: 0,
        },
        bounds: [-51200, -71680, 34816, 49152],
        health: hk_sim::EnemyParams {
            health: 20,
            contact_damage: 1,
            evasion_ticks: 12,
            invincible: false,
            damage_override: false,
        },
        walk: hk_sim::WalkParams {
            speed: 0,
            turn_ticks: 0,
            turn_cooldown_ticks: 0,
        },
        walk_clip: 0,
        turn_clip: 0,
        corpse: None,
        recoil_speed: 20 * ONE,
        recoil_ticks: 9,
        dream_soul: 33,
        infected: true,
    };
    const BABY: ActorSpec = ActorSpec {
        controller: ActorController::HatcherBaby,
        bounds: [-13312, -14336, 10240, 10240],
        health: hk_sim::EnemyParams {
            health: 5,
            contact_damage: 1,
            evasion_ticks: 12,
            invincible: false,
            damage_override: false,
        },
        walk: hk_sim::WalkParams {
            speed: 0,
            turn_ticks: 0,
            turn_cooldown_ticks: 0,
        },
        walk_clip: 0,
        turn_clip: 0,
        corpse: None,
        recoil_speed: 0,
        recoil_ticks: 0,
        dream_soul: 33,
        infected: true,
    };
    // Three cage members of one type: one spec, three placements.
    static SPECS: [(hk_sim::ActorPlacement, &ActorSpec); 4] = [
        (HATCHER_AT, &HATCHER),
        (BABY_AT, &BABY),
        (BABY_1_AT, &BABY),
        (BABY_2_AT, &BABY),
    ];
    /// Two clips over two textures: Fly (six frames, 12 fps, loop from 2) and
    /// Fire (one frame, once), which is all the draw path reads.
    fn bytes() -> Vec<u8> {
        let lengths = [6u32, 1];
        let mut b = Vec::from(*b"HKROOM02");
        for n in [1u32, 2, 0, 7, 2, 1, 0, 0] {
            b.extend(n.to_le_bytes());
        }
        for _ in 0..2 {
            for n in [0u16, 0, 0, 4, 4, 0] {
                b.extend(n.to_le_bytes());
            }
            b.extend(0u32.to_le_bytes());
        }
        for (clip, len) in lengths.iter().enumerate() {
            for _ in 0..*len {
                for n in [clip as i32, -ONE / 2, -ONE, ONE / 2, 0] {
                    b.extend(n.to_le_bytes());
                }
            }
        }
        let mut first = 0;
        for (i, len) in lengths.iter().enumerate() {
            let wrap = if i == 0 { (2 << 16) | 1 } else { 2 };
            for n in [first, *len, 12 * 65536, wrap] {
                b.extend(n.to_le_bytes());
            }
            first += len;
        }
        for n in [0, 0, 0, 0] {
            b.extend((n as i32).to_le_bytes());
        }
        b.resize(b.len() + 2 * 32 + 32768, 0);
        b
    }
    fn region() -> Region {
        Region {
            scene: 0,
            bounds: [-100 * ONE, -10 * ONE, 100 * ONE, 60 * ONE],
            collision_bounds: [-100 * ONE, -10 * ONE, 100 * ONE, 60 * ONE],
            actors: &SPECS,
        }
    }
    fn context(cage_children: u16) -> RunnerContext {
        let hero = [20 * ONE, 18 * ONE];
        RunnerContext {
            camera: [0, 0, -2496922],
            hero,
            hero_body: [
                hero[0] - ONE / 2,
                hero[1] - ONE,
                hero[0] + ONE / 2,
                hero[1] + ONE,
            ],
            cage_children,
            spell_cast: false,
        }
    }
    fn world() -> EnemyWorld {
        let mut world = EnemyWorld::new();
        world.sync_region(&region());
        world
    }
    #[test]
    fn shell_recoils_the_enemy_without_a_hit_on_enter_only() {
        let mut p = Pusher::OFF;
        let mut w = world();
        let speed = 2 * HATCHER.recoil_speed / 15 * 16;
        p.arm();
        w.push_enemies(&mut p, 0, 19 * ONE, 20 * ONE);
        let a = w.actors[0].as_mut().unwrap();
        assert_eq!((a.recoil, a.recoil_left, a.health.hp), ([speed, 0], 9, 20));
        a.recoil_left = 0;
        w.push_enemies(&mut p, 0, 19 * ONE, 20 * ONE);
        assert_eq!(w.actors[0].unwrap().recoil_left, 0);
        w.push_enemies(&mut p, 0, 21 * ONE, 20 * ONE);
        assert_eq!(w.actors[0].unwrap().recoil, [-speed, 0]);
        w.push_enemies(&mut p, 0, 19 * ONE, 20 * ONE);
        assert_eq!(w.actors[0].unwrap().recoil, [-speed, 0]);
        w.actors[0].as_mut().unwrap().recoil_left = 0;
        w.push_enemies(&mut p, 0, 3 * ONE, 3 * ONE);
        w.push_enemies(&mut p, 0, 20 * ONE, 18 * ONE);
        assert_eq!(w.actors[0].unwrap().recoil, [0, speed]);
        for _ in 6..12 {
            w.push_enemies(&mut p, 0, 3 * ONE, 3 * ONE);
        }
        assert_eq!(p.ticks, 0);
    }
    fn parked(world: &EnemyWorld) -> usize {
        world
            .actors
            .iter()
            .flatten()
            .filter(|a| a.parked_baby())
            .count()
    }
    /// Drive the Hatcher until it asks for a release, then answer it the way
    /// `tick` does. Returns the release position and where the Hatcher was.
    fn fire(world: &mut EnemyWorld, room: &Room) -> ([i32; 2], [i32; 2]) {
        for _ in 0..600 {
            let mut asked = None;
            let free = parked(world) as u16;
            let actor = world
                .actors
                .iter_mut()
                .flatten()
                .find(|a| a.source_id == HATCHER_AT.source_id)
                .expect("the Hatcher is seated");
            actor.advance(&HATCHER, room, 1, |_| [0; 4], context(free), &mut |event| {
                if let RunnerEventKind::Release { velocity } = event.kind {
                    asked = Some((event.position, velocity));
                }
            });
            let at = [actor.x, actor.y];
            if let Some((position, velocity)) = asked {
                world.release_baby(0, position, velocity);
                return (position, at);
            }
        }
        panic!("the Hatcher never released with a full cage");
    }
    #[test]
    fn the_cage_is_seated_with_the_scene_and_starts_parked() {
        let world = world();
        assert_eq!(world.actors.iter().flatten().count(), 4);
        assert_eq!(parked(&world), 3);
        // A parked member sits where the cooker found the cage, off the map.
        for actor in world.actors.iter().flatten().filter(|a| a.parked_baby()) {
            assert_eq!((actor.x, actor.y), (CAGE[0], CAGE[1]));
            assert_eq!(actor.health.hp, 5);
        }
    }
    #[test]
    fn crossroads19_hatcher_waits_for_camera_but_retains_recoil_and_scene_reset() {
        let bytes = bytes();
        let room = Room::parse(&bytes).unwrap();
        let placement = hk_sim::ActorPlacement { start_alert: false, ..HATCHER_AT };
        let mut actor = Actor::new(17, &placement, &HATCHER);
        let mut c = context(3);
        c.camera = [60 * ONE, 20 * ONE, -2496922];
        let start = (actor.x, actor.y);
        for _ in 0..90 {
            let Runtime::Hatcher(mut runtime) = actor.runtime else { panic!("Hatcher"); };
            actor.advance_hatcher(&mut runtime, &HATCHER, room.counts[5], &|i| room.edge(i), c, &mut |_| {});
            assert_eq!(runtime.activation, 255);
            assert_eq!(runtime.animation_tick, hk_sim::hatcher::FLY_START_TICKS);
            actor.runtime = Runtime::Hatcher(runtime);
        }
        assert_eq!((actor.x, actor.y), start);
        let mut recoiling = actor;
        recoiling.recoil_left = 2;
        recoiling.recoil = [6 * ONE, 0];
        let Runtime::Hatcher(mut runtime) = recoiling.runtime else { panic!("Hatcher"); };
        recoiling.advance_hatcher(&mut runtime, &HATCHER, room.counts[5], &|i| room.edge(i), c, &mut |_| {});
        assert_eq!(runtime.activation, 255);
        assert_ne!(recoiling.x, start.0);
        c.camera[0] = 20 * ONE;
        for tick in 0..60 {
            let Runtime::Hatcher(mut runtime) = actor.runtime else { panic!("Hatcher"); };
            actor.advance_hatcher(&mut runtime, &HATCHER, room.counts[5], &|i| room.edge(i), c, &mut |_| {});
            assert_eq!(runtime.activation, 2u8.saturating_sub(tick));
            actor.runtime = Runtime::Hatcher(runtime);
        }
        assert_ne!((actor.x, actor.y), start);
        let mut world = EnemyWorld::new();
        world.actors[0] = Some(actor);
        world.reset_scene(17);
        assert!(world.actors[0].is_none());
        let Runtime::Hatcher(runtime) = Actor::new(17, &placement, &HATCHER).runtime else { panic!("Hatcher"); };
        assert_eq!(runtime.activation, 255);
        let Runtime::Hatcher(runtime) = Actor::new(0, &placement, &HATCHER).runtime else { panic!("Hatcher"); };
        assert_eq!(runtime.activation, 0);
    }
    #[test]
    fn a_release_wakes_one_reserved_member_below_the_hatcher() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut world = world();
        let (position, at) = fire(&mut world, &room);
        // `Fire` reads the Hatcher's own transform, which Distance Fly has
        // been moving, and drops the baby one unit under it.
        assert_ne!(at, [HATCHER_AT.x, HATCHER_AT.y]);
        assert_eq!(position, [at[0], at[1] - ONE]);
        assert_eq!(parked(&world), 2);
        let live: Vec<_> = world
            .actors
            .iter()
            .flatten()
            .filter(|a| a.baby().is_some() && !a.parked_baby())
            .collect();
        assert_eq!(live.len(), 1);
        assert_eq!((live[0].x, live[0].y), (position[0], position[1]));
        assert_eq!(live[0].vy, -5 * ONE);
        // No slot was created: the pool is the same four actors it started as.
        assert_eq!(world.actors.iter().flatten().count(), 4);
    }
    #[test]
    fn an_empty_cage_releases_nothing_and_creates_nothing() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut world = world();
        for _ in 0..3 {
            fire(&mut world, &room);
        }
        assert_eq!(parked(&world), 0);
        // With the cage empty the controller never asks, so 600 frames of
        // Distance Fly pass without a release and the pool does not move.
        for _ in 0..600 {
            let actor = world
                .actors
                .iter_mut()
                .flatten()
                .find(|a| a.source_id == HATCHER_AT.source_id)
                .expect("the Hatcher is seated");
            actor.advance(&HATCHER, &room, 1, |_| [0; 4], context(0), &mut |event| {
                assert!(
                    !matches!(event.kind, RunnerEventKind::Release { .. }),
                    "released from an empty cage"
                );
            });
        }
        assert_eq!(world.actors.iter().flatten().count(), 4);
        // And a release the runtime is asked for anyway finds nothing to wake.
        world.release_baby(0, [0, 0], [0, -5 * ONE]);
        assert_eq!(parked(&world), 0);
        assert_eq!(
            world
                .actors
                .iter()
                .flatten()
                .filter(|a| a.baby().is_some())
                .count(),
            3
        );
    }
    #[test]
    fn death_returns_a_baby_to_the_cage_rather_than_removing_it() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut world = world();
        fire(&mut world, &room);
        let actor = world
            .actors
            .iter_mut()
            .flatten()
            .find(|a| a.baby().is_some() && !a.parked_baby())
            .expect("one baby is out");
        assert_eq!(actor.health.hit(BABY.health, 5), Hit::Killed);
        assert!(actor.health.dead);
        actor.park_baby(&BABY_AT, &BABY);
        assert!(!actor.health.dead);
        assert_eq!(actor.health.hp, 5);
        assert_eq!((actor.x, actor.y, actor.vy), (CAGE[0], CAGE[1], 0));
        assert_eq!(parked(&world), 3);
    }
    #[test]
    fn a_parked_member_never_draws_and_a_released_one_does() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut world = world();
        let camera = (HATCHER_AT.x, HATCHER_AT.y);
        // Only the Hatcher is anywhere the camera can see it.
        assert_eq!(world.prepare_draws(&region(), &room, camera).len, 1);
        fire(&mut world, &room);
        assert_eq!(world.prepare_draws(&region(), &room, camera).len, 2);
    }
}

#[inline(always)]
fn gulka_spurt_ticks(seed: u32) -> u32 {
    // Quantize the existing placement seed to the 31 possible 60 Hz waits.
    90 + ((seed >> 16) * 31 >> 16)
}

fn gulka_bounce(body: &hk_sim::Corpse) {
    use crate::scene_sfx as sfx;
    let event = if body.bounce_stamp() >> 31 == 0 { sfx::MUSHROOM_WALK_THROUGH_1 } else { sfx::MUSHROOM_WALK_THROUGH_2 };
    sfx::play_at_pitch(event, [body.x, body.y], 3277, 4096);
}

/// Splash cancels the Death Spurt and disables the collider. The original
/// DecelerateV2 multiplies each velocity component by 0.65 on entry and
/// every fixed step. Gravity scale is 0.05. Acid lasts half a second,
/// Sizzle a further second. A removed body must never restart the pop.
#[inline(never)]
// Compiled for size: one body, a second and a half at most.
#[cfg_attr(not(test), optimize(size))]
fn gulka_acid(scene: usize, body: &mut hk_sim::Corpse, tick: &mut u8, player: [i32; 2], angle: i32) -> bool {
    use crate::scene_sfx as sfx;
    if *tick == 0 {
        // sharedassets140:98 is a 0.83 x 0.64 box with a local offset.
        // Physics uses its rotated bounds. Splash reads the unrotated
        // offset.y and half of the world bounds height separately.
        let turn = crate::world::debris::Rotation::new(angle);
        let [dx, dy] = turn.apply([2_048 * body.facing, 1_536]);
        let [ux, uy] = turn.apply([27_197, 0]);
        let [vx, vy] = turn.apply([0, 20_972]);
        let w = ux.abs() + vx.abs();
        let h = uy.abs() + vy.abs();
        if !body.visible() || !sfx::GULKA_ACID_BOXES.iter().any(|&(id, [l, b, r, t])| {
            id as usize == scene && body.x + dx + w >= l && body.x + dx - w <= r
                && body.y + dy + h >= b && body.y + dy - h <= t
        }) {
            return false;
        }
        sfx::stop_spurt(player);
        sfx::play_at(sfx::ACID_SPLASH, [body.x, body.y]);
        crate::fx::gulka_splash(scene, [body.x, body.y + 1_536 + h], angle);
    }
    if *tick >= 90 {
        body.phase = hk_sim::CorpsePhase::Removed;
        return true;
    }
    crate::fx::gulka_clouds(scene, [body.x, body.y], angle, *tick);
    if *tick % 6 != 5 {
        let damp = |v| psx_math::int32::mul_shr_trunc_i32(v, 42_598, 16);
        body.vx = damp(body.vx);
        body.vy = damp(body.vy) - 3 * ONE / 50;
        body.x += body.vx / 50;
        body.y += body.vy / 50;
    }
    *tick += 1;
    true
}

// Use the same resident shade ramp as a descending summon. The source
// interpolates alpha rather than RGB, which this sprite bank cannot do.
fn gulka_sizzle(tick: u8) -> u8 {
    (u32::from(90u8.saturating_sub(tick)) * 128 / 60).min(128) as u8
}

/// Death Spurt's one AddTorque2d(400) step at 50 Hz. The unit-mass
/// box and six-point polygon together have a polar moment of 0.1283445
/// about their common centroid. No angular damping. Integrate on the
/// 60 Hz guest clock and keep the landing angle on floor contact.
/// The axis-based body solver does not model angular contact impulses.
#[inline]
fn gulka_air_turn(mut angle: i32, tick: u32, phase: hk_sim::CorpsePhase) -> i32 {
    if tick == 0 {
        angle = 0;
    }
    if phase == hk_sim::CorpsePhase::Air {
        angle += 3_900_893;
        if angle >= 360 * ONE {
            angle -= 360 * ONE;
        }
    }
    angle
}

/// Both the sound and particles follow the corpse on simulation ticks.
/// The source emits 80 motes/s until Done triggers the last burst.
#[inline(always)]
fn fsm_corpse_spurt(scene: usize, angle: i32, seed: u32, age: u32, body: &hk_sim::Corpse, player: &mut [i32; 2]) {
    let end = gulka_spurt_ticks(seed);
    if age == 0 || age > end {
        return;
    }
    use crate::{fx, scene_sfx as sfx};
    let at = [body.x, body.y];
    // Offsets are already in the cooked emitter. Supply only the delta
    // from the unmirrored, unrotated prefab to the moving child.
    let origin = if age == end { 43_253 } else { 43_254 };
    let [x, y] = crate::world::debris::rotate([6_554 * body.facing, origin], angle);
    let nozzle = [body.x + x + 6_554, body.y + y - origin];
    if age == 1 {
        *player = if body.visible() { sfx::start_spurt(at) } else { [-1, 0] };
    }
    if age == end {
        if body.visible() {
            fx::raise(scene, fx::GULKA_POP, nozzle);
            sfx::play_at(sfx::FUNGUS_BALLOON_DEATH_FINAL_POP, at);
        }
        sfx::stop_spurt(*player);
    } else if body.visible() {
        fx::raise(scene, fx::GULKA_STEAM, nozzle);
        if age % 3 == 0 {
            fx::raise(scene, fx::GULKA_STEAM, nozzle);
        }
    }
}

/// Corpse Plant Turret (sharedassets140:143) starts Death Spurt on spawn.
/// WaitRandom(1.5, 2.0) ends it independently of first ground contact.
/// Preserve the collision phase, including bounces and removal below the room.
#[inline(always)]
fn fsm_corpse_pose(
    family: u8,
    seed: u32,
    age: u32,
    body: &hk_sim::Corpse,
    profile: &hk_sim::CorpseSpec,
) -> (u16, u32) {
    if hk_sim::fsm_actor::shot_slot(family) == 255 {
        return (body.clip(*profile), body.animation_tick);
    }
    match age.checked_sub(gulka_spurt_ticks(seed)) {
        Some(tick) => (profile.land_clip, tick),
        None => (profile.air_clip, age),
    }
}

#[cfg(test)]
mod runner_runtime_tests {
    use super::*;
    use hk_sim::runner::{Swipe, Walker};
    use hk_sim::{AttackParams, Nail};
    /// The tick's attack list with only the nail in it, at the base damage, as
    /// `crate::hero_attacks` gathers it.
    fn slash(nail: &Nail, attack: AttackParams, poly: &[[i32; 2]], player: &Player) -> HeroAttacks {
        let mut attacks = HeroAttacks::new();
        if let Some(hit) =
            hk_sim::HeroHit::nail(nail, attack, [poly; 4], player, crate::VITAL_PARAMS.nail_damage)
        {
            attacks.push(hit);
        }
        attacks
    }
    pub(super) const SPEC: ActorSpec = ActorSpec {
        controller: ActorController::Runner {
            idle_clip: 2,
            anticipate_clip: 3,
            lunge_clip: 4,
            cooldown_clip: 5,
            params: hk_sim::runner::Params::RUNNER,
            alert: hk_sim::runner_senses::ALERT_LOCAL,
        },
        bounds: [-51200, -94208, 28672, 12288],
        health: hk_sim::EnemyParams {
            health: 15,
            contact_damage: 1,
            evasion_ticks: 12,
            invincible: false,
            damage_override: false,
        },
        walk: hk_sim::WalkParams {
            speed: ONE + ONE / 2,
            turn_ticks: 10,
            turn_cooldown_ticks: 60,
        },
        walk_clip: 0,
        turn_clip: 1,
        corpse: Some(&hk_sim::CorpseSpec {
            air_clip: 2,
            land_clip: 2,
            bounds: [-ONE / 2, -ONE, ONE / 2, 0],
            spawn_offset: [0, ONE / 2],
            bounce_factor: 13107,
            fling_speed: 15 * hk_sim::ONE,
            gravity: 48 * hk_sim::ONE,
            breaker: false,
            smash_bounces: 0,
            remove_after_land: 0,
            hold_ticks: 0,
        }),
        recoil_speed: 10 * ONE,
        recoil_ticks: 9,
        dream_soul: 0,
        infected: true,
    };
    pub(super) const AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5196,
        x: 0,
        y: 94208,
        initial_direction: -1,
        random_start_direction: false,
        start_alert: false,
        start_right: false,
        rotation_q16: 0,
        state: 0,
        journal: hk_sim::NO_JOURNAL,
    };
    // Source-free six-clip bank with the real Runner rates/lengths. Each clip's
    // frames reference a distinct texture so draw selection is independently visible.
    fn bytes() -> Vec<u8> {
        let lengths = [7u32, 2, 6, 5, 8, 1];
        let mut b = Vec::from(*b"HKROOM02");
        for n in [1, 6, 0, 29, 6, 1, 0, 0] {
            b.extend((n as u32).to_le_bytes());
        }
        for _ in 0..6 {
            for n in [0u16, 0, 0, 4, 4, 0] {
                b.extend(n.to_le_bytes());
            }
            b.extend(0u32.to_le_bytes());
        }
        for (clip, len) in lengths.iter().enumerate() {
            for _ in 0..*len {
                for n in [clip as i32, -ONE / 2, -ONE, ONE / 2, 0] {
                    b.extend(n.to_le_bytes());
                }
            }
        }
        let mut first = 0;
        for (i, len) in lengths.iter().enumerate() {
            let rate = if i == 0 || i == 2 { 10 } else { 12 };
            let wrap = if i == 0 || i == 2 { 0 } else { 2 };
            for n in [first, *len, rate * 65536, wrap] {
                b.extend(n.to_le_bytes());
            }
            first += len;
        }
        for n in [-100 * ONE, 0, 100 * ONE, 0] {
            b.extend(n.to_le_bytes());
        }
        b.resize(b.len() + 6 * 32 + 32768, 0);
        b
    }
    fn context(hero_x: i32) -> RunnerContext {
        let y = AT.y;
        RunnerContext {
            camera: [0, 2 * ONE, -2496922],
            hero: [hero_x, y],
            hero_body: [
                hero_x - crate::PARAMS.half_width,
                y + crate::PARAMS.bottom,
                hero_x + crate::PARAMS.half_width,
                y + crate::PARAMS.top,
            ],
            cage_children: 0,
            spell_cast: false,
        }
    }
    fn advance(actor: &mut Actor, room: &Room, c: RunnerContext, events: &mut Vec<RunnerEvent>) {
        actor.advance(&SPEC, room, room.counts[5], |i| room.edge(i), c, &mut |e| {
            events.push(e)
        });
    }
    fn phase(actor: &Actor) -> Swipe {
        actor.runner().unwrap().controller.swipe()
    }
    fn region() -> Region {
        Region {
            scene: 0,
            bounds: [-100 * ONE, -10 * ONE, 100 * ONE, 30 * ONE],
            collision_bounds: [-100 * ONE, -10 * ONE, 100 * ONE, 30 * ONE],
            actors: &[(AT, &SPEC)],
        }
    }
    #[test]
    fn mossman_runtime_dispatches_three_authored_chase_samples() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut seen = [false; 3];
        for seed in 0..64 {
            let mut actor = Actor::new(0, &AT, &SPEC);
            let runner = actor.runner_mut().unwrap();
            runner.controller = hk_sim::runner::Runner::with_params(hk_sim::runner::Params {
                attack: hk_sim::runner::Attack::SwipeCalm,
                ..hk_sim::runner::Params::RUNNER
            });
            runner.rng = seed;
            let mut events = Vec::new();
            advance(&mut actor, &room, context(3 * ONE), &mut events);
            assert!(events.iter().any(|e| e.kind == RunnerEventKind::MossmanAudioPlay));
            assert!(!events.iter().any(|e| matches!(e.kind, RunnerEventKind::AudioPlay | RunnerEventKind::ChaseSound { .. })));
            let (pitch, variant) = events.iter().find_map(|e| match e.kind {
                RunnerEventKind::MossmanChaseSound { pitch_q16, variant } => Some((pitch_q16, variant)),
                _ => None,
            }).expect("authored Anticipate emits its Mossman chase call");
            assert!((72090..=78643).contains(&pitch));
            assert!(variant < 3);
            seen[variant as usize] = true;
        }
        assert_eq!(seen, [true; 3]);
    }
    #[test]
    fn temple_runner_seats_stopped_and_reentry_restores_that_authored_start() {
        const TEMPLE: hk_sim::ActorPlacement = hk_sim::ActorPlacement { source_id: 14796, ..AT };
        let mut r = region(); r.scene = 44; r.actors = &[(TEMPLE, &SPEC)];
        let mut w = EnemyWorld::new();
        w.sync_region(&r);
        assert_eq!(w.actors[0].unwrap().runner().unwrap().controller.walker(), Walker::StoppedForAttack);
        let runner = w.actors[0].as_mut().unwrap().runner_mut().unwrap();
        runner.controller.took_damage(ONE, 0);
        runner.controller.horizontal_recoil(hk_sim::runner::Senses::default(), |_, [_, lo]| lo);
        assert_eq!(runner.controller.walker(), Walker::Walking);
        let mut other_view = region(); other_view.scene = 44; other_view.actors = &[];
        w.sync_region(&other_view);
        w.sync_region(&r);
        assert_eq!(w.actors[0].unwrap().runner().unwrap().controller.walker(), Walker::Walking, "a view swap does not restart its Walker");
        w.reset_scene(44);
        w.sync_region(&r);
        assert_eq!(w.actors[0].unwrap().runner().unwrap().controller.walker(), Walker::StoppedForAttack);
        let mut ordinary = EnemyWorld::new();
        ordinary.sync_region(&other_view);
        let mut other = region(); other.scene = 44;
        ordinary.sync_region(&other);
        assert_eq!(ordinary.actors[0].unwrap().runner().unwrap().controller.walker(), Walker::Waiting, "ordinary Runner startup is unchanged");
        let mut other_scene = region(); other_scene.actors = &[(TEMPLE, &SPEC)];
        let mut alias = EnemyWorld::new(); alias.sync_region(&other_scene);
        assert_eq!(alias.actors[0].unwrap().runner().unwrap().controller.walker(), Walker::Waiting, "same source id in another scene is not the Temple placement");
    }
    #[test]
    fn actual_runner_clock_motion_clips_and_ordered_effects() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut actor = Actor::new(0, &AT, &SPEC);
        let mut events = Vec::new();
        let c = context(3 * ONE);
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(phase(&actor), Swipe::Anticipate);
        assert_eq!(actor.walk.direction, 1);
        assert_eq!(actor.runner().unwrap().clip(&SPEC), 3);
        assert_eq!(
            events.iter().map(|e| e.kind).take(3).collect::<Vec<_>>(),
            [
                RunnerEventKind::AudioStop,
                RunnerEventKind::AudioPlay,
                RunnerEventKind::AudioStop
            ]
        );
        assert!(matches!(
            events[3].kind,
            RunnerEventKind::ChaseSound {
                pitch_q16: 55706..=75366,
                variant: 0..=1
            }
        ));
        for _ in 0..24 {
            advance(&mut actor, &room, c, &mut events);
        }
        assert_eq!(phase(&actor), Swipe::Anticipate);
        let before = actor.x;
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(phase(&actor), Swipe::Lunge);
        assert_eq!(actor.runner().unwrap().clip(&SPEC), 4);
        for _ in 0..39 {
            advance(&mut actor, &room, c, &mut events);
        }
        assert_eq!(phase(&actor), Swipe::Lunge);
        assert_eq!(actor.x - before, 40 * (6 * ONE / 60));
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(phase(&actor), Swipe::Cooldown);
        let stopped = actor.x;
        for _ in 0..5 {
            advance(&mut actor, &room, c, &mut events);
        }
        assert_eq!(phase(&actor), Swipe::Idle);
        assert_eq!(actor.x, stopped);
        let mut far = context(30 * ONE);
        far.camera = [0, 2 * ONE, -2496922];
        for _ in 0..15 {
            advance(&mut actor, &room, far, &mut events);
        }
        assert_eq!(phase(&actor), Swipe::Ready);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.kind == RunnerEventKind::DustStart)
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| e.kind == RunnerEventKind::DustStop)
                .count(),
            1
        );
        let mut world = EnemyWorld::new();
        world.actors[0] = Some(actor);
        let draws = world.prepare_draws(&region(), &room, (actor.x, actor.y));
        assert_eq!(draws.entries[0].unwrap().texture, 0); // actual Walk clip
        assert!(core::mem::size_of::<RunnerRuntime>() <= 80);
        // One runtime enum per actor: the pool costs the largest controller.
        assert!(core::mem::size_of::<Actor>() <= 256);
        println!(
            "RunnerRuntime={} Actor={} EnemyWorld={}",
            core::mem::size_of::<RunnerRuntime>(),
            core::mem::size_of::<Actor>(),
            core::mem::size_of::<EnemyWorld>()
        );
    }
    #[test]
    fn true_camera_depth_gates_start_and_live_terrain_blocks_los() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut actor = Actor::new(0, &AT, &SPEC);
        let mut events = Vec::new();
        let mut c = context(30 * ONE);
        c.camera = [50 * ONE, AT.y, -40 * ONE];
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(actor.runner().unwrap().controller.walker(), Walker::Waiting);
        assert_eq!(actor.x, AT.x);
        assert!(events.is_empty());
        c.camera = [0, AT.y, -40 * ONE];
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(actor.runner().unwrap().controller.walker(), Walker::Walking);
        assert_eq!(actor.y, -SPEC.bounds[1] + 983);
        let before = actor.x;
        for _ in 0..40 {
            advance(&mut actor, &room, c, &mut events);
        }
        assert_eq!(actor.runner().unwrap().controller.walker(), Walker::Walking);
        assert!(actor.x < before);
        assert_eq!(actor.y, -SPEC.bounds[1] + 983);
        c.camera = [200 * ONE, 200 * ONE, -40 * ONE];
        advance(&mut actor, &room, c, &mut events);
        assert_eq!(actor.runner().unwrap().controller.walker(), Walker::Walking);
        let actor = Actor::new(0, &AT, &SPEC);
        let runner = actor.runner().unwrap();
        let floor = room.edge(0);
        let wall = [ONE, 0, ONE, 5 * ONE];
        let blocked = actor.runner_senses(&runner, &SPEC, &room, context(3 * ONE), 2, &|i| {
            if i == 0 {
                floor
            } else {
                wall
            }
        });
        assert!(blocked.in_alert_range);
        assert!(!blocked.can_see_hero);
        let clear = actor.runner_senses(&runner, &SPEC, &room, context(3 * ONE), 2, &|i| {
            if i == 0 {
                floor
            } else {
                [0; 4]
            }
        });
        assert!(clear.can_see_hero); // destroyed/disabled live terrain sentinel
    }
    #[test]
    fn accepted_hits_reset_in_order_and_death_owns_single_corpse_geo_event() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let r = region();
        let mut world = EnemyWorld::new();
        let mut player = Player::spawn(0, AT.y);
        let mut vitals = Vitals::new(crate::VITAL_PARAMS);
        let mut nail = Nail::new();
        let attack = AttackParams {
            duration: 20,
            cooldown: 24,
            alternate_reset: 30,
            hit_start: 1,
            hit_end: 8,
            ..AttackParams::ZERO
        };
        let poly = &[
            [-3 * ONE, -3 * ONE],
            [3 * ONE, -3 * ONE],
            [3 * ONE, 3 * ONE],
            [-3 * ONE, 3 * ONE],
        ][..];
        let mut events = Vec::new();
        let mut state = State;
        let mut response = hk_sim::NailResponse::new();
        let cheats = crate::cheats::Settings {
            invincible: true,
            ..crate::cheats::Settings::new()
        };
        // Coincident origin has conservatively unknown LOS. Accepted damage must
        // nevertheless enter anticipation BEFORE its horizontal reset restarts Walk.
        world.sync_region(&r);
        nail.active = true;
        nail.age = 1;
        let attacks = slash(&nail, attack, poly, &player);
        let hit = world.tick(
            &r,
            &room,
            &mut state,
            &mut player,
            &mut vitals,
            &attacks,
            &mut response,
            cheats,
            [0, AT.y, -2496922],
            |e| events.push(e),
            |_, _, _, _| None,
        );
        assert_eq!((hit.hits, hit.kills), (1, 0));
        assert_eq!(world.actors[0].unwrap().health.hp, 10);
        let chase = events
            .iter()
            .position(|e| matches!(e.kind, RunnerEventKind::ChaseSound { .. }))
            .unwrap();
        assert!(events[chase + 1..]
            .iter()
            .any(|e| e.kind == RunnerEventKind::AudioPlay));
        assert_eq!(world.actors[0].unwrap().recoil_left, 9);
        let after_first = events.len();
        let attacks = slash(&nail, attack, poly, &player);
        world.tick(
            &r,
            &room,
            &mut state,
            &mut player,
            &mut vitals,
            &attacks,
            &mut response,
            cheats,
            [0, AT.y, -2496922],
            |e| events.push(e),
            |_, _, _, _| None,
        );
        assert_eq!(world.actors[0].unwrap().health.hp, 10); // evaded overlap
        assert!(!events[after_first..]
            .iter()
            .any(|e| matches!(e.kind, RunnerEventKind::ChaseSound { .. })));
        // Isolate two further accepted health events from traversal/recoil timing.
        for expected in [5, 0] {
            let actor = world.actors[0].as_mut().unwrap();
            actor.health.evasion_ticks = 0;
            actor.recoil_left = 0;
            player.x = actor.x;
            player.y = actor.y;
            let attacks = slash(&nail, attack, poly, &player);
            let result = world.tick(
                &r,
                &room,
                &mut state,
                &mut player,
                &mut vitals,
                &attacks,
                &mut response,
                cheats,
                [0, AT.y, -2496922],
                |e| events.push(e),
                |_, _, _, _| None,
            );
            assert_eq!(world.actors[0].unwrap().health.hp, expected);
            assert_eq!(result.kills, u16::from(expected == 0));
        }
        let actor = world.actors[0].unwrap();
        assert!(actor.corpse.is_some());
        assert_eq!(phase(&actor), Swipe::Dead);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.kind == RunnerEventKind::Destroy)
                .count(),
            1
        );
        let mut paid = Vec::new();
        world.take_geo_deaths(0, |id, _, _| {
            paid.push(id);
            true
        });
        world.take_geo_deaths(0, |id, _, _| {
            paid.push(id);
            true
        });
        assert_eq!(paid, [AT.source_id]);
        assert_eq!(vitals.soul, 33);
    }
    #[test]
    fn source_seed_and_effect_pitch_sequence_are_deterministic() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let mut a = Actor::new(0, &AT, &SPEC);
        let mut b = Actor::new(0, &AT, &SPEC);
        let mut ea = Vec::new();
        let mut eb = Vec::new();
        for _ in 0..180 {
            advance(&mut a, &room, context(3 * ONE), &mut ea);
            advance(&mut b, &room, context(3 * ONE), &mut eb);
            assert_eq!((a.x, a.y, a.walk.direction), (b.x, b.y, b.walk.direction));
        }
        assert_eq!(ea, eb);
        assert_eq!(a.runner().unwrap().rng, b.runner().unwrap().rng);
        assert!(ea
            .iter()
            .any(|e| matches!(e.kind, RunnerEventKind::ChaseSound { .. })));
    }
    #[test]
    fn original_crossroads_spitter_waits_for_camera_and_scene_load_recreates_it() {
        let bytes = bytes();
        let room = Room::parse(&bytes).unwrap();
        let spec = ActorSpec { controller: ActorController::Aspid { fire_clip: 1, shot_clip: 1, impact_clip: 1 }, ..SPEC };
        for (scene, source_id) in [(5, 5314), (9, 4166), (17, 4931)] {
            let placement = hk_sim::ActorPlacement { source_id, ..AT };
            let mut actor = Actor::new(scene, &placement, &spec);
            let mut context = context(30 * ONE);
            context.camera[0] = 40 * ONE;
            let start = (actor.x, actor.y);
            for _ in 0..90 {
                let Runtime::Aspid(mut runtime) = actor.runtime else { panic!("Aspid"); };
                actor.advance_aspid(&mut runtime, &spec, room.counts[5], &|i| room.edge(i), context, &mut |_| {});
                assert_eq!(runtime.activation, 255);
                assert_eq!(runtime.animation_tick, 10);
                actor.runtime = Runtime::Aspid(runtime);
            }
            assert_eq!((actor.x, actor.y), start);
            context.camera[0] = 0;
            for tick in 0..30 {
                let Runtime::Aspid(mut runtime) = actor.runtime else { panic!("Aspid"); };
                actor.advance_aspid(&mut runtime, &spec, room.counts[5], &|i| room.edge(i), context, &mut |_| {});
                let fsms = if scene == 9 { 1u8 } else { 2 };
                assert_eq!(runtime.activation, fsms.saturating_sub(tick));
                actor.runtime = Runtime::Aspid(runtime);
            }
            assert_ne!((actor.x, actor.y), start);
            let Runtime::Aspid(runtime) = actor.runtime else { panic!("Aspid"); };
            assert_eq!(runtime.activation, 0);
            let mut world = EnemyWorld::new();
            world.actors[0] = Some(actor);
            world.reset_scene(scene);
            assert!(world.actors[0].is_none());
            let recreated = Actor::new(scene, &placement, &spec);
            let Runtime::Aspid(runtime) = recreated.runtime else { panic!("Aspid"); };
            assert_eq!(runtime.activation, 255);
            let ordinary = Actor::new(0, &placement, &spec);
            let Runtime::Aspid(runtime) = ordinary.runtime else { panic!("Aspid"); };
            assert_eq!(runtime.activation, 0);
        }
    }
    #[test]
    fn all_nine_crossroads_gruzzers_wait_for_trigger_then_keep_their_original_distance_check() {
        let bytes = bytes();
        let room = Room::parse(&bytes).unwrap();
        let spec = ActorSpec { controller: ActorController::Gruzzer, ..SPEC };
        for source_id in 7038..=7046 {
            let placement = hk_sim::ActorPlacement { source_id, ..AT };
            let mut actor = Actor::new(4, &placement, &spec);
            let mut context = context(30 * ONE);
            context.camera[1] = 22 * ONE;
            let start = (actor.x, actor.y);
            // The original 44-unit 3D camera sphere already includes this
            // point, but the ActiveRegion box has not reached its collider.
            let mut control = hk_sim::gruzzer::Gruzzer::new(1);
            control.tick(context.camera, [actor.x, actor.y, 0]);
            assert_eq!(control.phase(), hk_sim::gruzzer::Phase::Flying);
            for _ in 0..90 {
                let Runtime::Gruzzer(mut runtime) = actor.runtime else { panic!("Gruzzer"); };
                actor.advance_gruzzer(&mut runtime, &spec, room.counts[5], &|i| room.edge(i), context);
                assert_eq!(runtime.activation, 255);
                assert_eq!(runtime.animation_tick, 0);
                assert_eq!(runtime.controller.phase(), hk_sim::gruzzer::Phase::Waiting);
                actor.runtime = Runtime::Gruzzer(runtime);
            }
            assert_eq!((actor.x, actor.y), start);
            context.camera[1] = 2 * ONE;
            for _ in 0..30 {
                let Runtime::Gruzzer(mut runtime) = actor.runtime else { panic!("Gruzzer"); };
                actor.advance_gruzzer(&mut runtime, &spec, room.counts[5], &|i| room.edge(i), context);
                actor.runtime = Runtime::Gruzzer(runtime);
            }
            assert_ne!((actor.x, actor.y), start);
            let Runtime::Gruzzer(runtime) = actor.runtime else { panic!("Gruzzer"); };
            assert_eq!(runtime.activation, 0);
            assert_eq!(runtime.controller.phase(), hk_sim::gruzzer::Phase::Flying);
            let mut world = EnemyWorld::new();
            world.actors[0] = Some(actor);
            world.reset_scene(4);
            assert!(world.actors[0].is_none());
            let recreated = Actor::new(4, &placement, &spec);
            let Runtime::Gruzzer(runtime) = recreated.runtime else { panic!("Gruzzer"); };
            assert_eq!(runtime.activation, 255);
            let ordinary = Actor::new(0, &placement, &spec);
            let Runtime::Gruzzer(runtime) = ordinary.runtime else { panic!("Gruzzer"); };
            assert_eq!(runtime.activation, 0);
        }
    }
    #[test]
    fn a_thrown_fly_spins_away_from_its_flight_and_a_fat_fly_rolls_to_rest() {
        use hk_sim::CorpsePhase::{Air, Land};
        fn turn(state: &mut u32, rolls: bool) -> CorpseTurn<'_> {
            CorpseTurn { state, kick: if rolls { 290 } else { 402 }, rolls }
        }
        let mut state = 77;
        let spin = |state: u32| state as i32 >> 16;
        // Thrown right at 10 units a second: clockwise, 1,325 degrees a second, 22 a tick.
        turn(&mut state, false).throw(10 * ONE);
        for _ in 0..30 {
            turn(&mut state, false).step(Air, 7 * ONE);
        }
        assert_eq!(spin(state) * 360 * 60 / 65536, -1324);
        assert_eq!(state & 0xFFFF, (-4020i32 * 30) as u32 & 0xFFFF);
        // Straight down: none.
        turn(&mut state, false).throw(0);
        assert_eq!(state, 0);
        // The circle slows in the air by its damping, then rolls with the ground and stops with it.
        turn(&mut state, true).throw(-10 * ONE);
        for _ in 0..60 {
            turn(&mut state, true).step(Air, -10 * ONE);
        }
        assert!((1000..1130).contains(&spin(state)), "{}", spin(state));
        turn(&mut state, true).step(Land, -ONE);
        assert_eq!(spin(state), 290);
        turn(&mut state, true).step(Land, 0);
        let rest = state;
        turn(&mut state, true).step(Land, 0);
        assert_eq!(state, rest);
    }
    #[test]
    fn runner_vertical_hit_does_not_emit_horizontal_restart() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let r = region();
        let mut world = EnemyWorld::new();
        let mut player = Player::spawn(0, AT.y);
        let mut vitals = Vitals::new(crate::VITAL_PARAMS);
        let mut nail = Nail::new();
        nail.active = true;
        nail.age = 1;
        nail.kind = 2;
        let attack = AttackParams {
            duration: 20,
            cooldown: 24,
            alternate_reset: 30,
            hit_start: 1,
            hit_end: 8,
            ..AttackParams::ZERO
        };
        let poly = &[
            [-3 * ONE, -3 * ONE],
            [3 * ONE, -3 * ONE],
            [3 * ONE, 3 * ONE],
            [-3 * ONE, 3 * ONE],
        ][..];
        let mut events = Vec::new();
        let attacks = slash(&nail, attack, poly, &player);
        let hit = world.tick(
            &r,
            &room,
            &mut State,
            &mut player,
            &mut vitals,
            &attacks,
            &mut hk_sim::NailResponse::new(),
            crate::cheats::Settings {
                invincible: true,
                ..crate::cheats::Settings::new()
            },
            [0, AT.y, -2496922],
            |e| events.push(e),
            |_, _, _, _| None,
        );
        assert_eq!(hit.hits, 1);
        let actor = world.actors[0].unwrap();
        assert_eq!(phase(&actor), Swipe::Anticipate);
        // Ten units a second over eight 20 ms steps, carried in the nine ticks: 16/15 of the speed.
        assert_eq!(actor.recoil, [0, 10 * ONE / 15 * 16]);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.kind == RunnerEventKind::AudioPlay)
                .count(),
            1
        );
    }
    #[test]
    fn unavailable_runner_terrain_suspends_clock_and_resumes_same_actor() {
        let b = bytes();
        let room = Room::parse(&b).unwrap();
        let r = region();
        let missing = Region {
            bounds: [110 * ONE, 0, 120 * ONE, 5 * ONE],
            collision_bounds: [110 * ONE, 0, 120 * ONE, 5 * ONE],
            ..region()
        };
        let mut world = EnemyWorld::new();
        let mut events = Vec::new();
        let tick = |world: &mut EnemyWorld, r: &Region, events: &mut Vec<RunnerEvent>| {
            world.tick(
                r,
                &room,
                &mut State,
                &mut Player::spawn(30 * ONE, AT.y),
                &mut Vitals::new(crate::VITAL_PARAMS),
                &HeroAttacks::new(),
                &mut hk_sim::NailResponse::new(),
                crate::cheats::Settings::new(),
                [0, AT.y, -2496922],
                |e| events.push(e),
                |_, _, _, _| None,
            );
        };
        tick(&mut world, &r, &mut events);
        let before = world.actors[0].unwrap();
        events.clear();
        for _ in 0..120 {
            tick(&mut world, &missing, &mut events);
        }
        let suspended = world.actors[0].unwrap();
        assert_eq!((before.x, before.y), (suspended.x, suspended.y));
        assert_eq!(
            before.runner().unwrap().animation_tick,
            suspended.runner().unwrap().animation_tick
        );
        assert_eq!(
            before.runner().unwrap().rng,
            suspended.runner().unwrap().rng
        );
        assert!(events.is_empty());
        tick(&mut world, &r, &mut events);
        let resumed = world.actors[0].unwrap();
        assert_eq!(resumed.source_id, before.source_id);
        assert_eq!(
            resumed.runner().unwrap().animation_tick,
            before.runner().unwrap().animation_tick + 1
        );
    }
}

#[cfg(test)]
mod blocker_shot_tests {
    #[test]
    fn gulka_floor_impacts_use_both_clips_and_settle_silently() {
        use crate::scene_sfx::{GULKA_CUES, MUSHROOM_WALK_THROUGH_1, MUSHROOM_WALK_THROUGH_2};
        use super::ONE;
        let mut spec = *super::runner_runtime_tests::SPEC.corpse.unwrap();
        spec.bounds = [-29_245, -19_436, 25_149, 22_508];
        spec.spawn_offset = [0, 0];
        spec.gravity = 42 * ONE;
        spec.fling_speed = 10 * ONE;
        spec.bounce_factor = 52_429;
        let mut heard = [false; 2];
        for seed in [0, 3, 19, 1000] {
            let mut body = hk_sim::Corpse::spawn(spec, 2 * ONE, 4 * ONE, 3, 1, seed);
            let mut impacts = 0;
            for tick in 0..600 {
                let before = body.bounce_stamp();
                body.tick(spec, 1, |_| [-20 * ONE, 0, 20 * ONE, 0]);
                if before != body.bounce_stamp() {
                    assert!(tick < 500, "resting contact emitted another bounce");
                    impacts += 1;
                    super::gulka_bounce(&body);
                    GULKA_CUES.with_borrow_mut(|cues| {
                        let (clip, at) = cues.pop().unwrap();
                        assert_eq!(at, [body.x, body.y]);
                        assert!(cues.is_empty());
                        match clip {
                            MUSHROOM_WALK_THROUGH_1 => heard[0] = true,
                            MUSHROOM_WALK_THROUGH_2 => heard[1] = true,
                            _ => panic!("wrong bounce clip"),
                        }
                    });
                }
            }
            assert!(impacts > 0);
        }
        assert_eq!(heard, [true, true]);
    }
    #[test]
    fn gulka_turn_changes_waterline_and_world_bounds_height() {
        use super::{gulka_acid, ONE};
        let spec = *super::runner_runtime_tests::SPEC.corpse.unwrap();
        let mut body = hk_sim::Corpse::spawn(spec, 16 * ONE, 3 * ONE, 3, -1, 0);
        // 23,000 above the surface. An upright box clears, a quarter turn touches.
        body.y = 167_287 + 23_000;
        let entry = body.y;
        let mut age = 0;
        assert!(!gulka_acid(73, &mut body, &mut age, [0; 2], 0));
        assert!(gulka_acid(73, &mut body, &mut age, [0; 2], 90 * ONE));
        crate::fx::SPURT.with_borrow_mut(|events| {
            assert_eq!(events.as_slice(), &[(crate::fx::GULKA_SPLASH, [16 * ONE, entry + 1_536 + 27_197])]);
            events.clear();
        });
        crate::scene_sfx::GULKA_CUES.with_borrow_mut(Vec::clear);
    }

    #[test]
    fn gulka_acid_only_consumes_the_intersecting_body_once() {
        use crate::scene_sfx::{ACID_SPLASH, GULKA_CUES};
        use super::{gulka_acid, gulka_sizzle, ONE};
        let spec = *super::runner_runtime_tests::SPEC.corpse.unwrap();
        let mut body = hk_sim::Corpse::spawn(spec, 16 * ONE, 3 * ONE, 3, 1, 0);
        let mut age = 0;
        let key = [11, 51];
        assert!(!gulka_acid(73, &mut body, &mut age, key, 0));
        body.y = 2 * ONE;
        assert!(!gulka_acid(80, &mut body, &mut age, key, 0));
        assert_eq!(age, 0);
        let impact = [body.x, body.y];
        for t in 1..=90 {
            assert!(gulka_acid(73, &mut body, &mut age, key, 0));
            assert_eq!(age, t);
            assert!(body.visible());
            assert!(body.vy < 0 && body.vy > -10 * ONE);
        }
        assert!(gulka_acid(73, &mut body, &mut age, key, 0));
        assert!(!body.visible());
        assert_eq!([0, 30, 60, 90].map(gulka_sizzle), [128, 128, 64, 0]);
        crate::fx::SPURT.with_borrow_mut(|events| {
            assert_eq!(events.as_slice(), &[(crate::fx::GULKA_SPLASH, [impact[0], impact[1] + 22_508])]);
            events.clear();
        });
        GULKA_CUES.with_borrow_mut(|cues| {
            assert_eq!(&cues[..], &[(u16::MAX, key), (ACID_SPLASH, impact)]);
            cues.clear();
        });
    }

    #[test]
    fn gulka_air_turn_wraps_and_stops_at_the_floor() {
        use hk_sim::CorpsePhase::*;
        let mut angle = 135 * super::ONE;
        for tick in 0..180 {
            angle = super::gulka_air_turn(angle, tick, Air);
            assert_eq!(angle, ((tick + 1) as i32 * 3_900_893) % (360 * super::ONE));
        }
        assert_eq!(super::gulka_air_turn(angle, 180, Land), angle);
        assert_eq!(super::gulka_air_turn(angle, 181, Rest), angle);
        assert_eq!(super::gulka_air_turn(angle, 0, Land), 0);
    }

    #[test]
    fn gulka_spurt_clock_outlives_a_fast_landing_and_can_end_in_midair() {
        use super::fsm_corpse_pose;
        let spec = hk_sim::CorpseSpec {
            air_clip: 6, land_clip: 7,
            ..*super::runner_runtime_tests::SPEC.corpse.unwrap()
        };
        let mut body = hk_sim::Corpse::spawn(spec, 0, 0, 0, 1, 0);
        let mut confirmed = 0;
        for (i, family) in hk_sim::fsm_actor::FAMILIES.iter().enumerate() {
            let gulka = matches!(family.name, "plant_turret" | "plant_turret_right");
            assert_eq!(super::is_gulka(i as u8), gulka);
            assert_eq!(family.shot_slot != 255, gulka);
            if !gulka {
                continue;
            }
            assert_ne!(family.death_slot, 255);
            confirmed += 1;
            for (seed, end) in [(0, 90), (u32::MAX, 120)] {
                use crate::scene_sfx::{FUNGUS_BALLOON_DEATH_3, FUNGUS_BALLOON_DEATH_FINAL_POP, GULKA_CUES};
                assert!(!hk_sim::fsm_actor::moves(i as u8));
                let mut player = [-1, 0];
                body.facing = -1;
                for age in 0..=122 {
                    body.x = age as i32;
                    body.y = -body.x;
                    super::fsm_corpse_spurt(69, 0, seed, age, &body, &mut player);
                }
                crate::fx::SPURT.with_borrow_mut(|rows| {
                    assert_eq!(rows.pop(), Some((crate::fx::GULKA_POP, [end as i32, -(end as i32)])));
                    assert_eq!(rows.len(), (end as usize - 1) * 4 / 3);
                    for &(owner, [x, y]) in rows.iter() {
                        assert_eq!(owner, crate::fx::GULKA_STEAM);
                        assert_eq!(x, -y);
                        assert!((1..end as i32).contains(&x));
                    }
                    rows.clear();
                });
                GULKA_CUES.with_borrow_mut(|cues| {
                    let last = end as i32;
                    assert_eq!(&cues[..], &[
                        (FUNGUS_BALLOON_DEATH_3, [1, -1]),
                        (FUNGUS_BALLOON_DEATH_FINAL_POP, [last, -last]),
                        (u16::MAX, [11, -427]),
                    ]);
                    cues.clear();
                });
                for phase in [hk_sim::CorpsePhase::Air, hk_sim::CorpsePhase::Land, hk_sim::CorpsePhase::Rest] {
                    body.phase = phase;
                    body.animation_tick = 1;
                    let pose = |age| fsm_corpse_pose(i as u8, seed, age, &body, &spec);
                    assert_eq!(pose(0), (6, 0));
                    assert_eq!(pose(end - 1), (6, end - 1));
                    assert_eq!(pose(end), (7, 0));
                    assert_eq!(pose(end + 4), (7, 4));
                }
            }
        }
        assert_eq!(confirmed, 2);
    }

    #[test]
    fn barrel_projection_preserves_facing_through_both_spin_directions() {
        use crate::world::debris::Rotation;
        let b = [-ONE, -ONE / 2, 2 * ONE, ONE];
        for tick in -29..30 {
            let angle = tick * 12 * ONE;
            let got = project_box_turned(b, (ONE, ONE), -1, (0, 0), 0, Some(Rotation::new(-angle)));
            let want = [[b[0], b[3]], [b[2], b[3]], [b[0], b[1]], [b[2], b[1]]].map(|p| {
                let [x, y] = Rotation::new(angle).apply(p);
                project_box([x, y, x, y], (ONE, ONE), -1, (0, 0))[0]
            });
            assert_eq!(got, want);
        }
    }

    #[test]
    fn barrel_scale_is_stable_per_slot_and_spin_reverses_between_spawns() {
        let mut w = EnemyWorld::new();
        let mut sizes = Vec::new();
        for _ in 0..hk_sim::false_knight::BARREL_POOL {
            w.spawn_barrel(0, [0, 0], 6);
        }
        for shot in w.shots.iter_mut().flatten() {
            let scale = shot.barrel_scale(ONE);
            assert!((52428..=ONE).contains(&scale));
            sizes.push(scale);
            shot.animation_tick = 1;
            assert_eq!(shot.barrel_angle(), 12 * ONE);
            shot.animation_tick = 30;
            assert_eq!(shot.barrel_angle(), 0);
        }
        assert!(sizes.windows(2).any(|p| p[0] != p[1]));
        w.shots[0] = None;
        w.spawn_barrel(0, [1, 0], 6);
        let shot = w.shots[0].as_mut().unwrap();
        shot.animation_tick = 1;
        assert_eq!(shot.barrel_angle(), -12 * ONE);
        assert_eq!(shot.barrel_scale(ONE), sizes[0]);
    }

    #[test]
    fn barrel_lands_on_its_rim_before_the_centre_crosses_the_floor() {
        let region = crate::world::Region {
            scene: 0, bounds: [-4 * ONE, -4 * ONE, 4 * ONE, 4 * ONE], collision_bounds: [-4 * ONE, -4 * ONE, 4 * ONE, 4 * ONE], actors: &[],
        };
        for indexed in [false, true] {
            let mut w = EnemyWorld::new();
            w.spawn_barrel(0, [0, ONE / 3], 6);
            if indexed { w.spawn_barrel(0, [2 * ONE, 3 * ONE], 6); }
            let floor = [-ONE, 0, ONE, 0];
            w.tick_shots(&region, [9 * ONE; 4], 2, &|i| if i==0 { [0;4] } else { floor }, |_, _| Hurt::Ignored);
            assert!(w.shots[0].is_none());
            assert_eq!(w.shots[1].is_some(), indexed);
        }
    }

    #[test]
    fn spinning_barrel_rejects_empty_corners_for_nail_hero_and_boss() {
        use hk_sim::hero_attack::{HeroHit, Source};
        let mut w = EnemyWorld::new();
        w.spawn_barrel(0, [3 * ONE, 5 * ONE], 6);
        let s = w.shots[0].as_mut().unwrap();
        for t in [4, 26] {
            s.animation_tick = t;
            let [dx, dy] = s.half();
            let (x, y) = (s.x + dx - 512, s.y + dy - 512);
            let corner = [x, y, x + 256, y + 256];
            assert!(!s.box_contact(corner, &[]));
            let slash = HeroHit::polygon(Source::Nail, Class::Slash,
                &[[0, 0], [256, 0], [0, 256]], [x, y], 1);
            assert_eq!(s.bat_barrel(Some(&slash)), None);
            assert!(s.box_contact([s.x - 1, s.y - 1, s.x + 1, s.y + 1], &[]));
        }
    }

    #[test]
    fn spike_ball_growth_and_turn_match_the_collider_and_hold_through_redirection() {
        for spin in [0u16, 0x8000] {
            let mut w = EnemyWorld::new();
            w.spawn_shot(0, [0, 0], [i32::from(spin >> 15), 0], ShotKind::SpikeBall, 0, SPIKE_BALL);
            let b = w.shots[0].as_mut().unwrap();
            for t in 0..=66 {
                b.animation_tick = t;
                assert_eq!(b.half(), [26214 * (6 + t.min(6) as i32) / 12; 2]);
                let sign = if spin == 0 { 1 } else { -1 };
                assert_eq!(b.spike_angle(), sign * 6 * ONE * (t.saturating_sub(6) % 60) as i32);
            }
        }
    }
    #[test]
    fn missing_aim_module_does_not_enter_gulka_code_until_admitted() {
        let bytes = crate::room();
        let floor = hk_format::Room::parse(&bytes).unwrap();
        let mut r = crate::region();
        r.actors = &[];
        let mut w = EnemyWorld::new();
        let mut p = crate::Player::spawn(10 * ONE, ONE);
        let mut v = crate::Vitals::new(crate::VITAL_PARAMS);
        w.spawn_shot(0, [0, 6 * ONE], [0, 0], ShotKind::SpikeBall, 0, SPIKE_BALL);
        w.shots[0].as_mut().unwrap().impact_clip |= 0x4000;
        crate::modules::AIM_MISSING.with(|missing| {
            missing.set(true);
            crate::tick(&mut w, &r, &floor, &mut p, &mut v, &crate::Nail::new());
            assert!(w.shots[0].is_some());
            missing.set(false);
            crate::tick(&mut w, &r, &floor, &mut p, &mut v, &crate::Nail::new());
            assert!(w.shots[0].is_none());
        });
    }

    #[test]
    fn gulka_module_mask_cannot_survive_departure_on_an_empty_shot_slot() {
        let mut w = EnemyWorld::new();
        for scene in [69, 69, 73] {
            w.spawn_shot(scene, [0, 0], [-12 * ONE, 0], ShotKind::SpikeBall, 0, SPIKE_BALL);
        }
        assert_eq!(w.spikes, 7);
        w.shots[0] = None;
        w.clear_shots(69);
        assert_eq!(w.spikes, 4);
        w.clear_shots(73);
        assert_eq!(w.spikes, 0);
    }

    #[test]
    fn spike_ball_arms_after_six_ticks_and_locks_direction_for_nine() {
        use hk_sim::hero_attack::{HeroHit, Source};
        let mut w = EnemyWorld::new();
        w.spawn_shot(0, [0, 0], [-12 * ONE, 0], ShotKind::SpikeBall, 0, SPIKE_BALL);
        for (kind, facing, vx, vy) in [(0,1,22,0), (1,-1,-22,0), (2,1,0,22), (3,1,0,-22)] {
            let mut attacks = HeroAttacks::new();
            let mut slash = HeroHit::polygon(Source::Nail, Class::Slash,
                &[[-ONE,-ONE],[ONE,-ONE],[ONE,ONE],[-ONE,ONE]], [0,0], facing);
            slash.kind = kind;
            attacks.push(slash);
            let slot = &mut w.shots[0];
            slot.as_mut().unwrap().animation_tick = 5;
            assert_eq!(Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks),0);
            w.shots[0].as_mut().unwrap().animation_tick = 6;
            assert_eq!(Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks),1);
            let ball = w.shots[0].as_mut().unwrap();
            assert_eq!((ball.vx,ball.vy), (vx * ONE,vy * ONE));
            ball.vy -= 1;
            for _ in 0..8 {
                Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks);
                assert_eq!(w.shots[0].unwrap().vy, vy * ONE - 1);
            }
        }
        let mut attacks = HeroAttacks::new();
        attacks.push(HeroHit::spell_box(Source::Fireball,[-ONE; 4], 15, 1));
        Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks);
        assert!(w.shots[0].is_some());
        let mut attacks = HeroAttacks::new();
        attacks.push(HeroHit::spell_box(Source::Fireball,[-ONE,-ONE,ONE,ONE], 15, 1));
        Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks);
        assert!(w.shots[0].is_some());
        Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks);
        assert!(w.shots[0].is_none());
        Shot::spike_triggers(&mut w.shots,&mut w.spikes,0,&attacks);
        assert_eq!(w.spikes,0);
    }
    #[test]
    fn barrel_nail_entry_replaces_velocity_once_and_rearms_after_separation() {
        use hk_sim::hero_attack::{HeroHit, Source};
        let mut w = EnemyWorld::new();
        w.spawn_barrel(0, [0, 0], 6);
        let s = w.shots[0].as_mut().unwrap();
        assert_eq!(s.bat_barrel(None), None);
        let mut slash = HeroHit::polygon(Source::Nail, Class::Slash,
            &[[-ONE,-ONE],[ONE,-ONE],[ONE,ONE],[-ONE,ONE]], [0,0], 1);
        for (kind, facing, vx, vy) in [(0,1,45,0),(1,-1,-45,0),(2,1,0,45),(3,1,0,-45)] {
            slash.kind = kind;
            slash.facing = facing;
            assert!(s.bat_barrel(Some(&slash)).is_some());
            assert_eq!((s.vx,s.vy), (vx * ONE,vy * ONE));
            assert_eq!(s.gravity(),18 * ONE);
            s.vy -= s.gravity()/60;
            s.bat_barrel(Some(&slash));
            assert_eq!(s.vy, vy * ONE - 18 * ONE/60);
            assert!(s.bat_barrel(None).is_some());
        }
        s.kind = ShotKind::Spit;
        assert!(s.bat_barrel(Some(&slash)).is_none());
        assert!(s.kind == ShotKind::Spit);
    }

    use super::*;
    #[test]
    fn enemy_bullet_uses_velocity_for_box_and_source_scale_for_impact() {
        let mut world = EnemyWorld::new();
        world.spawn_shot(0, [0, 0], [20 * ONE, 0], ShotKind::Spit, 0, 0);
        let mut shot = world.shots[0].unwrap();
        let pose = shot.bullet_pose();
        assert_eq!(pose.angle, 0);
        assert!((pose.scale[0] - 67109).abs() <= 2);
        assert!((pose.scale[1] - 37749).abs() <= 2);
        let tip = [19000, -100, 19100, 100];
        assert!(shot.box_contact(tip, &[]));
        (shot.vx, shot.vy) = (0, 20 * ONE);
        assert_eq!(shot.bullet_pose().angle, 90 * ONE);
        assert!(!shot.box_contact(tip, &[]));
        assert!(shot.box_contact([-100, 19000, 100, 19100], &[]));
        for kind in [ShotKind::Goop, ShotKind::Mawlek] {
            shot.kind = kind;
            for (roll, base) in [(0, 75366), (255, 95027)] {
                shot.scale_roll = roll;
                shot.impact = false;
                (shot.vx, shot.vy) = (0, 20 * ONE);
                let [x, y] = shot.bullet_pose().scale;
                assert_eq!(x + y, base * 2);
                assert!((x - base * 124 / 100).abs() <= 2);
                shot.impact = true;
                shot.vx = 270 * ONE;
                assert_eq!(shot.bullet_pose().angle, 270 * ONE);
                assert_eq!(shot.bullet_pose().scale, [base; 2]);
            }
        }
    }

    #[test]
    fn enemy_bullet_hits_with_its_leading_edge_and_turns_to_surface() {
        let region = crate::world::Region {
            scene: 0,
            bounds: [-400 * ONE, -400 * ONE, 400 * ONE, 400 * ONE],
            collision_bounds: [-400 * ONE, -400 * ONE, 400 * ONE, 400 * ONE],
            actors: &[],
        };
        for (velocity, edge, angle) in [
            ([20 * ONE, 0], [40000, -ONE, 40000, ONE], 90),
            ([-20 * ONE, 0], [-40000, -ONE, -40000, ONE], 270),
            ([0, 20 * ONE], [-ONE, 40000, ONE, 40000], 180),
            ([0, -20 * ONE], [-ONE, -40000, ONE, -40000], 0),
            ([20 * ONE, ONE], [-ONE, -50768, ONE, 14768], 0),
            ([20 * ONE, ONE], [ONE, 14768, -ONE, -50768], 0),
        ] {
            let mut world = EnemyWorld::new();
            world.spawn_shot(0, [0, 0], velocity, ShotKind::Spit, 0, 0);
            world.tick_shots(&region, [i32::MIN / 2; 4], 1, &|_| edge, |_, _| Hurt::Ignored);
            let s = world.shots[0].unwrap();
            assert!(s.impact);
            assert!(s.x.abs().max(s.y.abs()) < 40000);
            assert_eq!(s.bullet_pose().angle, angle * ONE);
        }
    }

    /// The Blocker lobs its goop over a gap at 20 up. The
    /// Aspid's bullet at the same speed would still be climbing long after.
    #[test]
    fn blocker_goop_arcs_over_where_an_aspid_shot_would_not() {
        let mut world = EnemyWorld::new();
        world.spawn_shot(0, [0, 0], [0, 20 * ONE], ShotKind::Goop, 0, 0);
        world.spawn_shot(0, [0, 0], [0, 20 * ONE], ShotKind::Spit, 0, 0);
        // `tick_shots` needs a region and terrain; a scene with no edges and
        // wide bounds leaves gravity as the only thing acting on either.
        let region = crate::world::Region {
            scene: 0,
            bounds: [-400 * ONE, -400 * ONE, 400 * ONE, 400 * ONE],
            collision_bounds: [-400 * ONE, -400 * ONE, 400 * ONE, 400 * ONE],
            actors: &[],
        };
        let mut peaks = [None; 2];
        for t in 1..=60u32 {
            world.tick_shots(&region, [i32::MIN / 2; 4], 0, &|_| [0; 4], |_, _| {
                Hurt::Ignored
            });
            for (slot, peak) in world.shots.iter().zip(peaks.iter_mut()) {
                let shot = slot.expect("neither shot ends without terrain or a hero");
                if shot.vy <= 0 && peak.is_none() {
                    *peak = Some(t);
                }
            }
        }
        // 20 / (.6 * 60) seconds in ticks, against 20 / (.05 * 60), which is
        // more than six seconds and so has not turned over inside this run.
        assert_eq!(peaks[0], Some(34), "goop apex");
        assert_eq!(
            peaks[1], None,
            "an Aspid shot is still climbing after a second"
        );
    }
}
/// `sync_region`'s placement table against the search it replaces: random
/// placement lists over two scenes, with source ids shared between lists and
/// repeated within one, seated, swapped and reset in random order.
#[cfg(test)]
mod placement_table_tests {
    use super::*;
    static SPECS: [ActorSpec; 2] = [
        runner_runtime_tests::SPEC,
        ActorSpec {
            walk_clip: 7,
            ..runner_runtime_tests::SPEC
        },
    ];
    #[test]
    fn placement_table_answers_the_placement_search() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n) as usize
        };
        let mut regions = Vec::new();
        for _ in 0..24 {
            let scene = next(2);
            let count = next(7);
            let actors: Vec<_> = (0..count)
                .map(|_| {
                    let placement = hk_sim::ActorPlacement {
                        source_id: next(10) as u32,
                        x: next(64) as i32 * ONE,
                        ..runner_runtime_tests::AT
                    };
                    (placement, &SPECS[next(2)])
                })
                .collect();
            regions.push(crate::world::Region {
                scene,
                bounds: [0; 4],
                collision_bounds: [0; 4],
                actors: Box::leak(actors.into_boxed_slice()),
            });
        }
        let mut world = EnemyWorld::new();
        let mut checked = 0;
        for _ in 0..4000 {
            if next(10) == 0 {
                world.reset_scene(next(2));
            }
            let region = regions[next(regions.len() as u64)];
            world.sync_region(&region);
            // Seated in full, as an unconditional sync would leave it.
            for (placement, _) in crate::world::region_actors(&region) {
                assert!(world
                    .actors
                    .iter()
                    .flatten()
                    .any(|a| a.scene == region.scene && a.source_id == placement.source_id));
            }
            let other = regions[next(regions.len() as u64)];
            for (slot, actor) in world.actors.iter().enumerate() {
                let Some(actor) = actor else { continue };
                for r in [region, other] {
                    if actor.scene != r.scene {
                        continue;
                    }
                    let found = crate::world::region_actors(&r)
                        .find(|(p, _)| p.source_id == actor.source_id);
                    let spec = world.spec_in(slot, &r, actor.source_id);
                    assert_eq!(
                        spec.map(|s| s as *const _),
                        found.map(|(_, s)| s as *const _)
                    );
                    if core::ptr::eq(r.actors, region.actors) && r.scene == region.scene {
                        assert_eq!(
                            world.placed_spec[slot].map(|s| s as *const _),
                            found.map(|(_, s)| s as *const _)
                        );
                        if let Some((placement, _)) = found {
                            let (listed, _) =
                                crate::world::region_actor(&r, world.placement[slot] as usize)
                                    .unwrap();
                            assert_eq!(listed, placement);
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
    }
}

#[cfg(test)]
mod climber_ray_tests {
    use super::*;
    fn less(a: u64, b: u64, c: u64, d: u64) -> bool {
        let w = |x: u64| WideU::from_parts((x >> 32) as u32, x as u32);
        ray_fraction_less(w(a), w(b), w(c), w(d))
    }
    #[test]
    fn exact_order_survives_close_hits_and_large_denominators() {
        // These distinct hits round to the same Q16 fraction.
        assert!(less(1, 100_001, 1, 100_000));
        assert!(!less(1, 100_000, 1, 100_001));
        assert!(less(u64::MAX - 2, u64::MAX, u64::MAX - 1, u64::MAX));
        assert!(!less(1, 3, 2, 6));
        assert!(less(0, 9, 1, 9));
        assert!(!less(9, 9, 9, 9));
    }
    #[test]
    fn exact_order_matches_wide_reference() {
        for a in 0..24_u64 {
            for b in 1..24_u64 {
                for c in 0..24_u64 {
                    for d in 1..24_u64 {
                        assert_eq!(less(a, b, c, d),
                            (a as u128 * d as u128) < (c as u128 * b as u128));
                    }
                }
            }
        }
    }
    /// The block under 'Climber 4' of Crossroads_07: 5.99 units wide and 0.88 tall, in the cooked
    /// room's own Q16 words, its top edge wound the other way from its bottom one.
    fn block() -> [[i32; 4]; 4] {
        let (left, right, bottom, top) = (1_536_749, 1_929_310, 3_136_140, 3_193_608);
        [
            [left, bottom, right, bottom],
            [right, bottom, right, top],
            [right, top, left, top],
            [left, top, left, bottom],
        ]
    }
    #[test]
    fn a_ray_through_a_thin_block_reports_the_nearer_face_whichever_way_the_edges_wind() {
        let edges = block();
        let reversed = [edges[3], edges[2], edges[1], edges[0]];
        // The Tiktik is authored on the block's top face. For this ray the two hits' parameters
        // cross-multiplied to ~6e20, which wrapped i64 and ranked the underside nearer, so it
        // attached there and walked the block the wrong way round.
        let ray = hk_sim::climber::Ray {
            position: [1_735_329, 3_194_868],
            rotation_degrees_q16: 0,
            scale_x_sign: 1,
            local_origin: hk_sim::climber::BODY_OFFSET,
            local_direction: [0, -ONE],
            length: 2 * ONE,
            layer_mask: 256,
        };
        let top =
            climber_ray_hit(ray, edges.len(), &|i| edges[i]).expect("the ray meets the block");
        assert_eq!(
            top[1], edges[2][1],
            "the top face is nearer than the underside"
        );
        assert_eq!(
            climber_ray_hit(ray, reversed.len(), &|i| reversed[i]),
            Some(top)
        );
    }
}

#[cfg(test)]
mod mawlek_contacts {
    use super::*;
    use hk_sim::{mawlek::{Action, Phase, Senses}, Nail, NailResponse, ONE};

    fn contact(arm: usize, dx: i32, dy: i32, armed: bool) -> (u16, u16) {
        const SPEC: ActorSpec = ActorSpec {
            controller: hk_sim::ActorController::Mawlek { wake: [-ONE, -ONE, ONE, ONE] },
            ..crate::SPEC
        };
        const ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 1] = [(crate::PLACEMENT, &SPEC)];
        let r = crate::world::Region { scene: crate::mawlek_art::MW_SCENE, actors: &ACTORS, ..crate::region() };
        let bytes = crate::room();
        let room = hk_format::Room::parse(&bytes).unwrap();
        let mut w = EnemyWorld::new();
        w.sync_region(&r);
        let actor = w.actors.iter_mut().flatten().next().unwrap();
        let mut boss = actor.mawlek().unwrap();
        let side = if arm == 0 { 1 } else { -1 };
        // Hold the actor's transform fixed while the actual intro and selected
        // arm's anticipation run. Enter the world tick during a live swipe.
        for _ in 0..500 {
            let actions = boss.controller.tick(Senses {
                hero_in_wake: boss.controller.phase() == Phase::Dormant,
                grounded: true, floor_ahead: true,
                hero_x: side * 4 * ONE, hero_in_arm: [arm == 0, arm == 1],
                ..Senses::default()
            });
            let active = actions.contains(Action::ArmHitbox(arm as u8, true));
            actor.apply_mawlek(&mut boss, actions, &mut |_| {});
            if active { break; }
        }
        assert_eq!(boss.arm_hitbox, [arm == 0, arm == 1]);
        // Grounded was supplied directly above instead of stepping the
        // intro jump. Clear its launch velocity at the fixture floor.
        actor.vy = 0;
        actor.grounded = true;
        actor.seat_mawlek(boss);
        let mut p = Player::spawn(actor.x + side * dx, actor.y + dy);
        p.facing = -side;
        let mut v = Vitals::new(crate::VITAL_PARAMS);
        let mut nail = Nail::new();
        nail.active = armed;
        nail.age = 2;
        let settings = crate::cheats::Settings::new();
        let attacks = crate::slash(&nail, crate::NAIL_POLYGONS, &p, settings);
        w.tick(&r, &room, &mut crate::world::State, &mut p, &mut v,
            &attacks, &mut NailResponse::new(), settings, [0, 0, -2496922], |_| {}, |_, _, _, _| None);
        let actor = w.actors.iter().flatten().next().unwrap();
        assert!(actor.mawlek().unwrap().arm_hitbox[arm]);
        let bounds = MawlekRuntime::relative(crate::mawlek_art::MW_ARM_HITBOX[arm], actor.x, actor.y);
        if let Some(slash) = attacks.slash() {
            assert!(slash.hits(bounds), "the old rectangle would have parried");
            if dy == 7 * ONE / 2 {
                let blade = MawlekRuntime::swipe(arm, actor.x, actor.y);
                assert!(!crate::world::polygons_overlap(&blade, slash.points()));
            }
        } else {
            assert!(overlap(bounds, [p.x - ONE / 4, p.y - ONE, p.x + ONE / 4, p.y]));
            // The runtime harness is shorter than data/params.rs. Check the
            // cooked hero shape against the same moving blade as well.
            let body = [p.x - 16384, p.y - 91136, p.x + 16384, p.y - 7168];
            assert!(overlap(bounds, body));
            let blade = MawlekRuntime::swipe(arm, actor.x, actor.y);
            assert_eq!(hk_sim::polygon_hits_box(&blade, body), v.health < crate::VITAL_PARAMS.max_health);
        }
        (crate::VITAL_PARAMS.max_health - v.health, p.quake_invuln)
    }

    #[test]
    fn swipe_does_not_hurt_in_empty_corners() {
        for arm in 0..2 {
            assert_eq!(contact(arm, 4 * ONE, 0, false), (1, 0));
            assert_eq!(contact(arm, 5 * ONE, -2 * ONE, false), (0, 0));
            assert_eq!(contact(arm, 41 * ONE / 8, 3 * ONE, false), (0, 0));
        }
    }

    #[test]
    fn parry_requires_tink_to_reach_the_swipe() {
        for arm in 0..2 {
            assert_eq!(contact(arm, 7 * ONE, 0, true), (0, 15));
            assert_eq!(contact(arm, 15 * ONE / 2, -2 * ONE, true), (0, 0));
            assert_eq!(contact(arm, 8 * ONE, 5 * ONE / 2, true), (0, 0));
            assert_eq!(contact(arm, 5 * ONE, 7 * ONE / 2, true), (0, 15));
        }
    }
}

#[cfg(test)]
mod warrior_contacts {
    use super::*;
    use hk_sim::zombie_shield::{Clip, Phase};
    use hk_sim::{Nail, NailResponse, ONE};

    const SPEC: ActorSpec = ActorSpec {
        controller: hk_sim::ActorController::ZombieShield {
            clips: [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21],
            attack: [-278200, -132710, 278200, 413204],
        },
        bounds: [-57344, -82944, 16384, 30720],
        walk_clip: 0,
        turn_clip: 1,
        ..crate::SPEC
    };
    const ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 1] = [(
        hk_sim::ActorPlacement { source_id: 313, y: 82944, ..crate::PLACEMENT }, &SPEC,
    )];

    // level54:313. Preserve the authored frame counts, rates and wrap modes
    // for all 22 animation slots, but draw nothing in this contact fixture.
    fn room() -> Vec<u8> {
        crate::clip_room([
            (7, 10, 0), (2, 10, 2), (6, 12, 0), (3, 15, 2), (3, 15, 2), (2, 10, 2), (2, 10, 2),
            (2, 15, 2), (2, 15, 2), (5, 10, 2), (1, 12, 2), (1, 12, 2), (6, 10, 2),
            (5, 12, 2), (1, 10, 2), (1, 12, 2), (2, 10, 2), (1, 12, 2), (3, 10, 2),
            (1, 10, 2), (1, 12, 2), (4, 10, 2),
        ])
    }

    #[test]
    fn missing_husks_blocks_real_warrior_sword_access() {
        let r = crate::world::Region { scene: 20, actors: &ACTORS, ..crate::region() };
        let mut w = EnemyWorld::new();
        w.sync_region(&r);
        let warrior = w.actors.iter_mut().flatten().next().unwrap();
        assert!(warrior.zombie_shield_mut().is_some());
        crate::modules::HUSKS_MISSING.with(|missing| {
            missing.set(Some(0));
            assert!(warrior.zombie_shield_mut().is_none());
            assert_eq!(missing.take(), Some(1));
        });
        assert!(warrior.zombie_shield_mut().is_some());
    }

    fn fight(side: i32, chain: bool, dx: i32, dy: i32) -> [u8; 3] {
        let r = crate::world::Region { scene: 20, actors: &ACTORS, ..crate::region() };
        let bytes = room();
        let room = hk_format::Room::parse(&bytes).unwrap();
        let mut w = EnemyWorld::new();
        w.sync_region(&r);
        let mut parries = [0; 3];
        let mut live = [0; 3];
        let mut lunges = 0;
        crate::scene_sfx::SWORDS.with(|count| count.set(0));
        for tick in 0..260 {
            let a = w.actors.iter().flatten().next().unwrap();
            let fighting = matches!(a.zombie_shield().unwrap().controller.phase(), Phase::Attack { .. });
            // Renew the nail at the selected offset on each test tick. A
            // blocked swing on entry earns the chain rather than forcing it.
            let (x, y) = if fighting { (dx, dy) } else { (3 * ONE, 0) };
            let mut p = Player::spawn(a.x + side * x, a.y + y);
            p.facing = -side;
            let mut nail = Nail::new();
            nail.active = fighting || (tick == 0 && chain);
            nail.age = 2;
            let settings = crate::cheats::Settings::new();
            let attacks = crate::slash(&nail, crate::NAIL_POLYGONS, &p, settings);
            let mut v = Vitals::new(crate::VITAL_PARAMS);
            let events = w.tick(&r, &room, &mut crate::world::State, &mut p, &mut v,
                &attacks, &mut NailResponse::new(), settings, [0, 0, -2496922], |_| {}, |_, _, _, _| None);
            let a = w.actors.iter().flatten().next().unwrap();
            let state = a.zombie_shield().unwrap();
            let shield = state.controller;
            let lunge = state.animation_tick == 0 && matches!(
                shield.clip(), Clip::A1Lunge | Clip::A3Lunge1 | Clip::A3Lunge2 | Clip::A3Lunge3
            );
            let swings = crate::scene_sfx::SWORDS.with(|count| count.take());
            assert_eq!(swings, usize::from(lunge));
            lunges += swings;
            if tick == 0 {
                assert_eq!(events.blocked, u16::from(chain));
            }
            if fighting && !matches!(shield.phase(), Phase::Attack { .. }) { break; }
            let slot = match shield.clip() {
                Clip::A1Slash | Clip::A3Slash1 => 0,
                Clip::A3Lunge2 => 1,
                Clip::A3Slash3 => 2,
                _ => {
                    assert_eq!(p.quake_invuln, 0);
                    continue;
                }
            };
            live[slot] += 1;
            parries[slot] += u8::from(p.quake_invuln == 15);
        }
        assert_eq!(lunges, if chain { 3 } else { 1 });
        assert_eq!(live, if chain { [5, 5, 5] } else { [5, 0, 0] });
        parries
    }

    #[test]
    fn a_warrior_raises_then_aims_and_only_moves_when_retargeting() {
        use crate::scene_sfx::{SHIELDS, ZOMBIE_SHIELD_MOVE as AIM, ZOMBIE_SHIELD_RAISE as RAISE};
        let r = crate::world::Region { scene: 20, actors: &ACTORS, ..crate::region() };
        let bytes = room();
        let room = hk_format::Room::parse(&bytes).unwrap();
        let mut w = EnemyWorld::new();
        let mut v = Vitals::new(crate::VITAL_PARAMS);
        let mut p = Player::spawn(-3 * ONE, ONE);
        let mut tick = |x: i32, y: i32| {
            p.x = x * ONE;
            p.y = y * ONE;
            SHIELDS.with(|log| log.borrow_mut().clear());
            w.tick(&r, &room, &mut crate::world::State, &mut p, &mut v, &HeroAttacks::new(),
                &mut NailResponse::new(), crate::cheats::Settings::new(), [0, 0, -2496922], |_| {}, |_, _, _, _| None);
            SHIELDS.with(|log| log.take())
        };
        assert_eq!(tick(-3, 1), [(RAISE, 3686, 4506), (AIM, 3686, 4506)]);
        assert!(tick(-3, 1).is_empty());
        for (x, y) in [(-3, 4), (3, 4), (3, 1)] {
            assert_eq!(tick(x, y), [(AIM, 3686, 4506)]);
            assert!(tick(x, y).is_empty());
        }
    }

    #[test]
    fn a_live_warrior_blade_clashes_once_but_its_empty_corner_never_does() {
        for side in [-1, 1] {
            assert_eq!(fight(side, false, 19 * ONE / 4, 0), [1, 0, 0]);
            assert_eq!(fight(side, true, 19 * ONE / 4, 0), [1, 1, 1]);
            assert_eq!(fight(side, true, 5 * ONE, -5 * ONE / 4), [0, 0, 0]);
            assert_eq!(fight(side, true, 41 * ONE / 8, 5 * ONE / 4), [0, 0, 1]);
        }
    }
}

#[cfg(test)]
mod dice_tests {
    use super::*;

    #[test]
    fn a_retry_rolls_afresh_and_the_same_lives_roll_the_same() {
        // One boss met on ten lives running in scene 11, `then` left once after the third.
        let lives = |then: Option<usize>| {
            let mut dice = 0;
            core::array::from_fn::<u32, 10, _>(|life| {
                let seed = seed(4242, dice);
                dice = throw_dice(dice, 11);
                if let (2, Some(scene)) = (life, then) {
                    dice = throw_dice(dice, scene);
                }
                seed
            })
        };
        let first = lives(None);
        assert_eq!(first[0], seed(4242, 0), "the first room rolls as its source id");
        for (i, seed) in first.iter().enumerate() {
            assert!(!first[..i].contains(seed));
        }
        assert_eq!(first, lives(None));
        assert_eq!(first[..3], lives(Some(12))[..3]);
        assert_ne!(first[3..], lives(Some(12))[3..]);
    }

    #[test]
    fn two_of_a_kind_in_one_room_do_not_roll_alike() {
        // Ids a few apart, as a scene's copies of one enemy have, over 2,000 rooms: how often each of the
        // first three rolls of the two lies within a twentieth of the other. One in ten is chance.
        for apart in 1..=40 {
            let (mut dice, mut close) = (0, [0; 3]);
            for room in 0..2000 {
                dice = throw_dice(dice, room % 97);
                let (mut a, mut b) = (seed(8046, dice), seed(8046 + apart, dice));
                for n in &mut close {
                    (a, b) = (psx_fx::NrLcg::step(a), psx_fx::NrLcg::step(b));
                    let d = a.wrapping_sub(b);
                    *n += u32::from(d.min(d.wrapping_neg()) < u32::MAX / 20);
                }
            }
            assert!(close.iter().all(|n| (80..=420).contains(n)), "{apart} apart: {close:?} of 2000");
        }
    }
}

/// Both Roll L and Roll R drive the same sound and particle system. The placed
/// prefab centers its emitter. The child spat by Elder Baldur has an offset.
#[inline(never)]
pub(crate) fn rolling(pos: [i32; 2], dust_x: i32) {
    crate::scene_sfx::loop_near(crate::scene_sfx::ROLLER_ROLLING, pos, 4096, 4096);
    crate::hit_fx::stream(&grains::ROLL_DUST, [pos[0] + dust_x, pos[1]], 1, 0);
}
