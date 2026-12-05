//! The compact actor tier: an enemy family's original PlayMaker trees on the HKFSM03 kernel, with no body of its
//! own (host/enemy_families.json; docs/ENEMY-FAMILIES.md).
//!
//! The caller owns the placement (position and quarter turn), the hero's body, the health and the hit flash. This
//! module owns what the tree decides: which clip plays when, what box the sprite's frame puts on the object (tk2d
//! writes a Box sprite's collider into the object each time the frame changes), the object's z rotation when its tree
//! turns it, and the objects it asks to be made. `tick` is one nominal 60 Hz frame; the tree's waits count simulation
//! ticks.
use crate::fsm3::{Block, Env, Spawn, Tree, PH_ENTER, PH_UPDATE};
use hk_format::fsm3::Bank;

/// A clip as the animation draw reads it: frames, rate (a whole number of frames a second), wrap (0 loop, 1 loop
/// from `loop_start`, 2 once) and the frame a section loop returns to.
#[derive(Clone, Copy, Debug)]
pub struct ClipInfo {
    pub frames: u8,
    pub fps: u8,
    pub wrap: u8,
    pub loop_start: u8,
    /// The frame tk2d raises the clip's trigger event on (255: none).
    pub trigger: u8,
}

/// What the cooker (host/hk-fsm `enemy_family.rs`) knows of one family.
pub struct Family {
    pub name: &'static str,
    pub bank: &'static [u8],
    /// The bound clips, in manifest order.
    pub clips: &'static [ClipInfo],
    /// `(clip, frame, box)`: the hurt box a frame puts on the object, in the actor's own frame, Q16.
    pub boxes: &'static [(u8, u8, [i32; 4])],
    /// The box of the object's own collider when no frame puts one on it (a CircleCollider2D as its 2r square), in the
    /// actor's own frame, Q16; None: only the frames' boxes.
    pub body: Option<[i32; 4]>,
    /// `(string id of a clip name in the bank, clip)`.
    pub slots: &'static [(u32, u8)],
    /// `(string id, length in 60 Hz ticks)` of the finite clips the animation actions wait for.
    pub env_clips: [(u32, u16); 4],
    /// The clip the corpse plays (255: none) and the clip the object rests on before its tree first plays one.
    pub death_slot: u8,
    pub rest_slot: u8,
    /// Bytes of tree memory one placement needs (the bank's runtime block, a whole number of words).
    pub runtime: u16,
    /// The children the tree names, `(entity handle, local offset)` in the actor's unturned frame, Q16 (Env::points).
    pub points: &'static [(u8, [i32; 2])],
    /// The tree turns the object (its rotation starts at the placement's and is the tree's from then on).
    pub turns: bool,
    /// `(fsm, cell)` of each float variable whose initial value is the placement's (the actor spec carries the values).
    pub vary: &'static [(u8, u16)],
    /// The spec clip slot of the object the tree makes (CreateObject), 255: it makes none.
    pub shot_slot: u8,
    /// The object is a kinematic body its tree moves (SetVelocity2d, DecelerateV2): the caller keeps its velocity and x
    /// scale (`Senses`, `Out`) and moves it.
    pub moves: bool,
    /// The moving body is dynamic under gravity (Rigidbody2D gravity scale 1): the caller moves it with the terrain solver,
    /// its horizontal speed the tree's.
    pub gravity: bool,
    /// The `Shell` that follows the object (deparent_and_follow: its position each frame, its scale never), in the object's
    /// unmirrored frame, Q16; None: no shell.
    pub shell: Option<[i32; 4]>,
    /// The object carries `BigBouncer`: a down-slash on it bounces the hero high.
    pub bounce_high: bool,
    /// The HealthManager's `invincibleFromDirection` (0: none; the authored `invincible` is then the guest's direction test).
    pub blocks_from: u8,
    /// The tree's `BLOCKED DOWN` event (255: none), which `HealthManager.Invincible` sends for a blocked down-slash.
    pub ev_blocked_down: u8,
    /// The trigger box of the child whose tree reads terrain (Trigger2dEventLayer on Terrain), in the object's own frame
    /// (mirrored with its x scale), Q16; and that FSM.
    pub terrain_box: Option<[i32; 4]>,
    pub terrain_fsm: u8,
    /// The FSMs whose Trigger2dEvent reads the trigger box (a bit per FSM).
    pub trigger_fsms: u8,
    /// The PlayerData bool (`player_data` field id) the placements wait for, 255: none. They come from the alternative
    /// scene a loader picks once the bool is set, so the guest spawns them only then.
    pub after_flag: u8,
    /// The entity handle of the child that carries the sprite (host/enemy_families.json `sprite_child`; 255: the object
    /// carries it): the tree's SetRotation and Rotate on that child turn the drawn art (`Out::art_rotation`), not the body.
    pub art: u8,
    /// The Rigidbody2D's authored gravity scale (Q16.16) of a family under gravity, until SetGravity2dScale writes one.
    pub gravity_scale: i32,
    /// `(string id, AudioClip name)` of every AudioClip the trees name: the one-shots AudioPlaySimple, AudioPlay and
    /// AudioPlayerOneShotSingle play (`Out::one_shot`). The guest maps the name to its scene sound.
    pub sounds: &'static [(u32, &'static str)],
    /// The AudioClip of the object's own AudioSource when that source loops ("" when it has none or does not loop): AudioPlay
    /// with no clip starts it, AudioStop stops it. And whether it starts with the object (PlayOnAwake).
    pub voice_loop: &'static str,
    pub voice_awake: bool,
}
include!("../../../data/enemy_families.rs");

fn family(id: u8) -> &'static Family {
    &FAMILIES[id as usize]
}
fn bank(id: u8) -> Bank<'static> {
    // SAFETY: the cooker parses the bank it emits and the module transport hash-checks it.
    unsafe { Bank::from_verified(family(id).bank) }
}

/// The clip the tree played this step, and the tick it starts at.
pub type Play = Option<(u8, u32)>;

/// What the caller knows of the world this step.
#[derive(Clone, Copy)]
pub struct Senses {
    /// The hero's body overlaps the trigger box now.
    pub inside: bool,
    /// The object's and the hero's positions, Q16.
    pub pos: [i32; 3],
    pub hero: [i32; 3],
    /// The room's terrain edges RayCast2d casts against (null with none).
    pub terrain: *const [i32; 4],
    pub terrain_count: u16,
    /// The playing clip's trigger frame came up this step (`triggered`).
    pub trigger_frame: bool,
    /// The terrain child's box (`Family::terrain_box`) overlaps the room's terrain now.
    pub terrain_inside: bool,
    /// A moving family's velocity and transform x scale (Q16) as the last step left them, and the 50 Hz fixed steps that fall
    /// in this 60 Hz tick (run before the update, as Unity runs FixedUpdate first).
    pub vel: [i32; 2],
    pub scale_x: i32,
    pub fixed_steps: u8,
    /// The sides (up, right, down, left bits, CheckCollisionSide's order) the caller's last move stopped the body on.
    pub contacts: u8,
    /// HealthManager.directionOfLastAttack (0 right, 1 up, 2 left, 3 down), which GetAttackDirection returns.
    pub attack_direction: u8,
    /// Of `contacts`, the sides the body was not touching the move before (OnCollisionEnter2D's, CheckCollisionSideEnter).
    pub contacts_enter: u8,
    /// The art child's z rotation as the last step left it (`Family::art`), Q16.16 degrees.
    pub art_rotation: i32,
}
impl Senses {
    /// A tree that only listens on its trigger box (the Plant Trap).
    pub const fn trigger(inside: bool) -> Self {
        Self {
            inside,
            pos: [0; 3],
            hero: [0; 3],
            terrain: core::ptr::null(),
            terrain_count: 0,
            trigger_frame: false,
            terrain_inside: false,
            vel: [0; 2],
            scale_x: 1 << 16,
            fixed_steps: 0,
            contacts: 0,
            attack_direction: 0,
            contacts_enter: 0,
            art_rotation: 0,
        }
    }
}

/// What the tree asked for this step besides its clip.
#[derive(Clone, Copy)]
pub struct Out {
    pub play: Play,
    /// CreateObject and FireAtTarget (`count` 0: nothing made).
    pub spawn: Spawn,
    /// `Env::sound` and the one-shot clip AudioPlaySimple named (a cooked string id).
    pub sound: u8,
    pub one_shot: u32,
    /// `Env::fx`.
    pub fx: u8,
    /// The velocity and x scale the actions left (a moving family's body keeps them).
    pub vel: [i32; 2],
    pub scale_x: i32,
    /// `Env::switches`: the renderer, collider, isKinematic and AudioStop requests of this step (`fsm3::SW_*`).
    pub switches: u8,
    /// SetGravity2dScale's gravity scale (Q16.16), `fsm3::UNWRITTEN` when no action wrote one this step.
    pub gravity: i32,
    /// SetRecoilSpeed's speed (Q16.16), when an action wrote one this step.
    pub recoil_speed: Option<i32>,
    /// SendMessage to the object: the method's string id (`fsm3::NO_PLAY`: none) and its argument.
    pub message: (u32, i32),
    /// CallMethodProper's request (`fsm3::CALL_*`, 0: none) and the object it names.
    pub call: (u8, u8),
    /// The art child's z rotation (`Family::art`), Q16.16 degrees in [0, 360): the caller keeps it and draws by it.
    pub art_rotation: i32,
}

/// `FsmActor::flags`.
const INSIDE: u8 = 1;
const INVINCIBLE_SET: u8 = 2;
const INVINCIBLE_ON: u8 = 4;
/// The terrain child's box overlapped terrain last tick.
const TERRAIN: u8 = 8;
/// A blocked down-slash waits for the next tick (`blocked_down`).
const BLOCKED: u8 = 16;

/// One placement's trees.
#[derive(Clone, Copy)]
pub struct FsmActor {
    /// The tree's memory: `Family::runtime` bytes in the room's state block (a pool data package, `art_fsm_state`), at the
    /// offset the cook gave the placement. Null only in a value that was never built by `new`.
    /// The address as two words, so the actor stays 4-aligned on a 64-bit host (the guest's high word is zero).
    mem: [u32; 2],
    /// The z rotation, Q16.16 degrees in [0, 360) (`Env::rotation`).
    rotation: i32,
    anim_left: u16,
    family: u8,
    /// `INSIDE`: the hero was inside the trigger box last tick; `INVINCIBLE_*`: what the tree's SetInvincible last wrote;
    /// `TERRAIN`: the terrain child's box was in terrain last tick; `BLOCKED`: a BLOCKED DOWN to hand the tree.
    flags: u8,
}
const _: () = assert!(core::mem::size_of::<FsmActor>() <= 16, "an FsmActor must stay a handle: its tree memory is the room's state block");

impl FsmActor {
    /// The tree spawned already running: its start states entered where the object stands, turned `rotation` (Q16.16
    /// degrees), with the placement's initial values of the family's varying variables (`Family::vary`, in order). What
    /// the tree asks for on entry is returned.
    #[inline(never)]
    ///
    /// # Safety
    /// `mem` is `Family::runtime` bytes of writable, 4-aligned memory that nothing else uses while the actor lives.
    pub unsafe fn new(family: u8, seed: u32, mem: *mut u32, rotation: i32, senses: Senses, vary: &[i32]) -> (Self, Out) {
        // SAFETY: the caller's contract is `seat`'s and `start`'s.
        let mut me = unsafe { Self::seat(family, mem, rotation) };
        let out = unsafe { me.start(seed, rotation, senses, vary) };
        (me, out)
    }
    /// The object seated at `rotation` with its trees not started yet (`start` starts them).
    ///
    /// # Safety
    /// As `new`.
    #[inline(never)]
    pub unsafe fn seat(family: u8, mem: *mut u32, rotation: i32) -> Self {
        Self { mem: split(mem), rotation: crate::fsm3::euler(rotation), anim_left: 0xffff, family, flags: 0 }
    }
    /// Start the trees of a seated object (`new`'s second half).
    ///
    /// # Safety
    /// The object was made by `seat` and not started.
    #[inline(never)]
    pub unsafe fn start(&mut self, seed: u32, rotation: i32, senses: Senses, vary: &[i32]) -> Out {
        self.rotation = crate::fsm3::euler(rotation);
        let mut env = self.env(0, &senses);
        // SAFETY: `seat`'s caller gave `mem` the bank's runtime size, 4-aligned.
        let mut tree = unsafe { Tree::init(bank(self.family), self.block(), &mut env, seed) };
        for (&(f, cell), &v) in family(self.family).vary.iter().zip(vary) {
            tree.set_cell(f, cell as usize, v);
        }
        tree.step(PH_ENTER);
        self.harvest(&env)
    }
    fn block(&self) -> *mut u8 {
        join(self.mem)
    }
    fn env(&self, trigger: u8, senses: &Senses) -> Env {
        let f = family(self.family);
        let mut env = Env::new();
        env.anim_left = self.anim_left;
        env.clips = f.env_clips;
        env.trigger = trigger;
        env.pos = senses.pos;
        env.hero = senses.hero;
        env.terrain = senses.terrain;
        env.terrain_count = senses.terrain_count;
        env.trigger_frame = senses.trigger_frame;
        env.vel = senses.vel;
        env.scale_x = senses.scale_x;
        env.rotation = self.rotation;
        if f.art != 255 {
            env.art = f.art;
            env.art_rotation = senses.art_rotation;
        }
        env.points = f.points.as_ptr();
        env.point_count = f.points.len() as u8;
        env.terrain_fsm = f.terrain_fsm;
        env.trigger_fsms = f.trigger_fsms;
        env.attack_direction = i32::from(senses.attack_direction);
        env
    }
    /// Fold what the actions did back into the actor, and say what they asked for.
    fn harvest(&mut self, env: &Env) -> Out {
        self.anim_left = env.anim_left;
        if family(self.family).turns {
            self.rotation = env.rotation;
        }
        if env.health & crate::fsm3::HEALTH_INVINCIBLE != 0 {
            let on = env.health & crate::fsm3::HEALTH_INVINCIBLE_ON != 0;
            self.flags = self.flags & !INVINCIBLE_ON | INVINCIBLE_SET | if on { INVINCIBLE_ON } else { 0 };
        }
        let play = env.plays[..env.play_count as usize].last().and_then(|(id, from)| {
            let slot = family(self.family).slots.iter().find(|s| s.0 == *id)?.1;
            Some((slot, u32::from(*from)))
        });
        let recoil_speed = (env.recoil & crate::fsm3::RECOIL_SPEED != 0).then_some(env.recoil_speed);
        Out {
            play,
            spawn: env.spawn,
            sound: env.sound,
            one_shot: env.one_shot,
            fx: env.fx,
            vel: env.vel,
            scale_x: env.scale_x,
            switches: env.switches,
            gravity: env.gravity,
            recoil_speed,
            message: env.message,
            call: env.call,
            art_rotation: env.art_rotation,
        }
    }
    /// One nominal 60 Hz frame.
    #[inline(never)]
    pub fn tick(&mut self, senses: Senses) -> Out {
        let was = self.flags & INSIDE != 0;
        let (entered, left) = (senses.inside && !was, !senses.inside && was);
        self.flags = self.flags & !INSIDE | if senses.inside { INSIDE } else { 0 };
        if self.anim_left != 0 && self.anim_left != 0xffff {
            self.anim_left -= 1;
        }
        let mut env = self.env(u8::from(entered) | u8::from(senses.inside) << 1 | u8::from(left) << 2, &senses);
        let was = self.flags & TERRAIN != 0;
        let now = senses.terrain_inside;
        env.terrain_touch = u8::from(now && !was) | u8::from(now) << 1 | u8::from(!now && was) << 2;
        self.flags = self.flags & !TERRAIN | if now { TERRAIN } else { 0 };
        let blocked = self.flags & BLOCKED != 0;
        self.flags &= !BLOCKED;
        // SAFETY: `mem` was laid out for this bank by `new`.
        let mut tree = unsafe { Tree::attach(bank(self.family), self.block(), &mut env) };
        // HealthManager.Invincible's SendEventToGameObject runs in the hit's physics callback, before this frame's
        // updates: the root's FSM (the bank's first) takes it first.
        let ev = family(self.family).ev_blocked_down;
        if blocked && ev != 255 {
            tree.event(0, ev);
        }
        // The last move's contact reaches OnCollisionEnter2D (the sides it newly touches) and OnCollisionStay2D first, then the
        // frame's fixed steps and its update.
        if senses.contacts_enter != 0 {
            tree.env.contacts = senses.contacts_enter;
            tree.step(crate::fsm3::PH_COLLISION_ENTER);
            tree.env.contacts = 0;
        }
        if senses.contacts != 0 {
            tree.env.contacts = senses.contacts;
            tree.step(crate::fsm3::PH_COLLISION_STAY);
            tree.env.contacts = 0;
        }
        for _ in 0..senses.fixed_steps {
            tree.step(crate::fsm3::PH_FIXED);
        }
        tree.step(PH_UPDATE);
        self.harvest(&env)
    }
    /// A down-slash was blocked (`HealthManager.Invincible` on the object, or on its Shell, whose `Block Bounce` forwards it):
    /// the tree takes `BLOCKED DOWN` at the start of the next tick.
    #[inline(never)]
    pub fn blocked_down(&mut self) {
        self.flags |= BLOCKED;
    }
    /// The z rotation, Q16.16 degrees in [0, 360).
    #[inline(never)]
    pub fn rotation(&self) -> i32 {
        self.rotation
    }
    /// What the tree's SetInvincible last wrote, if it has written it.
    #[inline(never)]
    pub fn invincible(&self) -> Option<bool> {
        (self.flags & INVINCIBLE_SET != 0).then_some(self.flags & INVINCIBLE_ON != 0)
    }
    /// The object is destroyed: its trees stop for good.
    #[inline(never)]
    pub fn die(&mut self) {
        // SAFETY: as above.
        let block = unsafe { Block::new(bank(self.family), self.block()) };
        for f in 0..bank(self.family).fsm_count() {
            block.kill(f);
        }
    }
}

/// The world point of child `handle` of a family's object standing at `pos` turned `rotation`, or the object's own
/// position when the family does not name the child.
#[inline(never)]
pub fn point_at(id: u8, handle: u8, pos: [i32; 2], rotation: i32) -> [i32; 2] {
    match family(id).points.iter().find(|p| p.0 == handle) {
        Some(p) => {
            let t = crate::fsm3::turn(p.1, rotation);
            [pos[0] + t[0], pos[1] + t[1]]
        }
        None => pos,
    }
}

/// The clip the object shows before its tree has played one, and the tick that holds its last frame.
#[inline(never)]
pub fn rest(id: u8) -> (u8, u32) {
    let f = family(id);
    let c = f.clips[f.rest_slot as usize];
    (f.rest_slot, u32::from(c.frames) * 60 / u32::from(c.fps))
}

/// The clip a dying object plays, if it has one.
#[inline(never)]
pub fn death(id: u8) -> Option<u8> {
    Some(family(id).death_slot).filter(|s| *s != 255)
}

/// The frame of `clip` that plays at `tick` (the animation draw's own rule).
#[inline(never)]
pub fn frame_at(id: u8, clip: u8, tick: u32) -> u8 {
    let c = family(id).clips[clip as usize];
    let elapsed = crate::fixed::mul_div_floor(tick, u32::from(c.fps), 60);
    let n = u32::from(c.frames);
    let start = u32::from(c.loop_start);
    let frame = match c.wrap {
        0 => elapsed % n,
        1 if elapsed >= n => start + (elapsed - start) % (n - start),
        1 => elapsed,
        _ => elapsed.min(n - 1),
    };
    frame as u8
}

/// Whether the frame of `clip` playing at `tick` is the clip's trigger frame and the one at the tick before was not (tk2d
/// raises the event when the frame comes up).
#[inline(never)]
pub fn triggered(id: u8, clip: u8, tick: u32) -> bool {
    let t = family(id).clips[clip as usize].trigger;
    t != 255 && frame_at(id, clip, tick) == t && (tick == 0 || frame_at(id, clip, tick - 1) != t)
}

/// Whether a once-clip has played out.
#[inline(never)]
pub fn finished(id: u8, clip: u8, tick: u32) -> bool {
    let c = family(id).clips[clip as usize];
    c.wrap == 2 && crate::fixed::mul_div_floor(tick, u32::from(c.fps), 60) >= u32::from(c.frames)
}

/// The box the frame playing at `tick` puts on the object, else the object's own collider, in the actor's own frame
/// (None: no collider).
#[inline(never)]
pub fn hurt_box(id: u8, clip: u8, tick: u32) -> Option<[i32; 4]> {
    let frame = frame_at(id, clip, tick);
    let f = family(id);
    f.boxes.iter().find(|b| b.0 == clip && b.1 == frame).map(|b| b.2).or(f.body)
}

/// The spec clip slot of the object the family's tree makes (255: none).
#[inline(never)]
pub fn shot_slot(id: u8) -> u8 {
    family(id).shot_slot
}

/// Whether the family's object is a body its tree moves.
#[inline(never)]
pub fn moves(id: u8) -> bool {
    family(id).moves
}

/// How many families the cooked table holds (rows left out by the `HK_POST_BOSS_SCENES` switch are not counted).
pub fn family_count() -> usize {
    FAMILIES.len()
}

/// The `player_data` field id a family's placements wait for (`Family::after_flag`).
#[inline(never)]
pub fn after_flag(id: u8) -> Option<u32> {
    Some(u32::from(family(id).after_flag)).filter(|f| *f != 255)
}

/// The authored gravity scale of a family under gravity (`Family::gravity_scale`), Q16.16.
#[inline(never)]
pub fn gravity_scale(id: u8) -> i32 {
    family(id).gravity_scale
}

/// Whether the family's sprite is on a child its tree turns (`Family::art`).
#[inline(never)]
pub fn turns_art(id: u8) -> bool {
    family(id).art != 255
}

/// The name of the AudioClip string `string` of the family's trees names (`Family::sounds`), if it names one.
#[inline(never)]
pub fn sound_clip(id: u8, string: u32) -> Option<&'static str> {
    family(id).sounds.iter().find(|s| s.0 == string).map(|s| s.1)
}

/// The looping clip of the object's own AudioSource and whether it plays on awake (`Family::voice_loop`), if it has one.
#[inline(never)]
pub fn voice_loop(id: u8) -> Option<(&'static str, bool)> {
    let f = family(id);
    (!f.voice_loop.is_empty()).then_some((f.voice_loop, f.voice_awake))
}

/// Whether the family's moving body falls under gravity.
#[inline(never)]
pub fn gravity(id: u8) -> bool {
    family(id).gravity
}

/// The family's Shell box (`Family::shell`).
#[inline(never)]
pub fn shell(id: u8) -> Option<[i32; 4]> {
    family(id).shell
}

/// Whether the object carries `BigBouncer`.
#[inline(never)]
pub fn bounce_high(id: u8) -> bool {
    family(id).bounce_high
}

/// The terrain child's box (`Family::terrain_box`).
#[inline(never)]
pub fn terrain_box(id: u8) -> Option<[i32; 4]> {
    family(id).terrain_box
}

/// `HealthManager.IsBlockingByDirection` for a nail hit from `cardinal` (0 right, 1 up, 2 left, 3 down) on an object whose
/// `invincible` is set: `invincibleFromDirection` 0 blocks every direction, the others their own table.
#[inline(never)]
pub fn blocks(from: u8, cardinal: u8) -> bool {
    match (from, cardinal) {
        (0, _) => true,
        (1 | 5 | 8 | 10, 0) => true,
        (2 | 5..=9, 1) => true,
        (3 | 6 | 9 | 11, 2) => true,
        (4 | 7..=11, 3) => true,
        _ => false,
    }
}

/// The family's `invincibleFromDirection` (`Family::blocks_from`).
#[inline(never)]
pub fn blocks_from(id: u8) -> u8 {
    family(id).blocks_from
}

/// Whether a box overlaps any terrain edge (a segment crossing or lying inside it).
#[inline(never)]
pub fn box_in_terrain(b: [i32; 4], edges: &[[i32; 4]]) -> bool {
    edges.iter().any(|e| segment_meets_box(*e, b))
}

/// Whether the segment meets the closed box, by separating axes, exact in 32-bit words.
fn segment_meets_box(e: [i32; 4], b: [i32; 4]) -> bool {
    // Separating axes: the box's own two axes (the segment's bounds against the box),
    // then the segment's normal (all four corners strictly on one side of its line).
    let (lx, hx) = (e[0].min(e[2]), e[0].max(e[2]));
    let (ly, hy) = (e[1].min(e[3]), e[1].max(e[3]));
    if hx < b[0] || lx > b[2] || hy < b[1] || ly > b[3] {
        return false;
    }
    let (p, q) = ([e[0], e[1]], [e[2], e[3]]);
    let side = |x: i32, y: i32| crate::fixed::cross_sign(p, q, [x, y]);
    let s = [side(b[0], b[1]), side(b[2], b[1]), side(b[0], b[3]), side(b[2], b[3])];
    !(s.iter().all(|&v| v > 0) || s.iter().all(|&v| v < 0))
}

/// Whether the family's tree turns its object.
#[inline(never)]
pub fn turns(id: u8) -> bool {
    family(id).turns
}

/// A box of the actor's frame turned by `quarter` quarter turns about the origin.
#[inline(never)]
pub fn turned(b: [i32; 4], quarter: i32) -> [i32; 4] {
    let turn = |x: i32, y: i32| match quarter.rem_euclid(4) {
        0 => [x, y],
        1 => [-y, x],
        2 => [-x, -y],
        _ => [y, -x],
    };
    let (p, q) = (turn(b[0], b[1]), turn(b[2], b[3]));
    [p[0].min(q[0]), p[1].min(q[1]), p[0].max(q[0]), p[1].max(q[1])]
}

/// Bytes of tree memory one placement of `id` needs.
#[inline(never)]
pub fn runtime_bytes(id: u8) -> usize {
    family(id).runtime as usize
}

// The block's address as two words (the host's pointers are 64 bits wide, the guest's 32).
#[cfg(target_pointer_width = "64")]
fn split(p: *mut u32) -> [u32; 2] {
    let a = p as usize;
    [a as u32, (a >> 32) as u32]
}
#[cfg(not(target_pointer_width = "64"))]
fn split(p: *mut u32) -> [u32; 2] {
    [p as usize as u32, 0]
}
#[cfg(target_pointer_width = "64")]
fn join(w: [u32; 2]) -> *mut u8 {
    (w[0] as usize | (w[1] as usize) << 32) as *mut u8
}
#[cfg(not(target_pointer_width = "64"))]
fn join(w: [u32; 2]) -> *mut u8 {
    w[0] as usize as *mut u8
}
