//! The resident HKFSM03 kernel (docs/FSM-V2-DESIGN.md sections 2.1 to 2.3).
//!
//! Everything a PlayMaker FSM needs that is not an action: entering a state, the ordered
//! action pass, event transitions, the finished set, the delayed-event queue and the
//! operand API the family handlers call. It is not generic and calls nothing through a
//! pointer: the simulation runs on the 1 KiB scratchpad stack and the build's stack guard
//! refuses recursion and register calls there, so family dispatch is a direct call per
//! family (each an import site while its module is evicted) and cross-FSM events are
//! queued and drained iteratively, never delivered by a nested call.
//!
//! A tree is one actor's FSMs. Its runtime block is plain bytes the caller owns (inline in
//! the actor), laid out from the bank by `init`:
//!
//! ```text
//! 8 B tree header   rng u32, queue length u8, faults u8, spare u16
//! queue             4 B each: event u8, target u8 (0xff = every FSM that handles it), delay u16
//! FSM headers       4 B each: state, previous state, flags, data offset in words (zero for a full lookup)
//! FSM data          cells (i32), scratch bytes, bits, object handles, finished bitset
//! ```
//!
//! What the world gives an action, and what the action does to it, goes through `Env`, a plain
//! struct the actor adapter fills before a step and reads after it.
use crate::{WalkParams, WalkState};
use hk_format::fsm3::{self as f3, Bank, F_FIXED, F_LATE, F_UPDATE, NONE8};

pub const PH_ENTER: u8 = 0;
pub const PH_UPDATE: u8 = 1;
pub const PH_FIXED: u8 = 2;
pub const PH_LATE: u8 = 3;
pub const PH_COLLISION_ENTER: u8 = 4;
pub const PH_COLLISION_STAY: u8 = 5;

/// A handler's result: bit 0 = the action finished, the rest = 1 + the event it raises (0 = none).
pub const R_CONT: u16 = 0;
pub const R_FIN: u16 = 1;
/// GotoPreviousState: go back to the state the FSM left last (above the event bits, which reach bit 9).
pub const R_PREV: u16 = 1 << 15;
#[inline(always)]
pub const fn r_event(event: u8) -> u16 {
    ((event as u16) + 1) << 1
}
/// A result: `fin` says the action finished, `event` is raised (an event that is NONE raises nothing).
#[inline(always)]
pub const fn r_with(fin: bool, event: u8) -> u16 {
    (fin as u16) | if event == NONE8 { 0 } else { r_event(event) }
}
/// The stateless-action default: finished unless the action stays active across frames.
#[inline(always)]
pub const fn r_stateless(flags: u8) -> u16 {
    if flags & (F_UPDATE | F_FIXED | F_LATE) == 0 {
        R_FIN
    } else {
        R_CONT
    }
}

/// +1 when a heading moves right, -1 otherwise: the sign FaceDirection reads of a velocity along it.
pub fn heading_sign(angle: i32, speed: i32) -> i32 {
    let a = angle.rem_euclid(360 * crate::ONE);
    if speed != 0 && !(90 * crate::ONE..=270 * crate::ONE).contains(&a) {
        1
    } else {
        -1
    }
}

#[cfg(feature = "trace")]
pub mod trace {
    //! The kernel's observable stream, for comparing it with the original's (tools/hkref FsmTrace).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Cause {
        /// Raised by the action at this index of the state.
        Action(u8),
        /// All actions of the state finished.
        Finish,
        /// Handed to the tree from outside (`Tree::event`).
        External,
        /// Delivered from the tree's event queue.
        Queue,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Ev {
        StateEnter { fsm: u8, state: u8 },
        Action { fsm: u8, state: u8, index: u8, family: u8, op: u8, phase: u8 },
        ActionFinish { fsm: u8, state: u8, index: u8 },
        Event { fsm: u8, state: u8, event: u8, cause: Cause },
        Transition { fsm: u8, event: u8, from: u8, to: u8 },
        /// A boss tree's action switched a scene object on or off.
        Activate { fsm: u8, object: u8, on: bool },
    }
    pub static mut SINK: Option<fn(Ev)> = None;
    pub fn emit(e: Ev) {
        // SAFETY: tests install the sink before running a tree and run one tree at a time.
        unsafe {
            if let Some(f) = SINK {
                f(e)
            }
        }
    }
}
macro_rules! trace {
    ($e:expr) => {
        #[cfg(feature = "trace")]
        {
            trace::emit($e);
        }
    };
}

/// Transitions one step (an event or a tick) may take before the FSM is stopped.
pub const BUDGET: u8 = 32;
const FSM_HEADER: usize = 4;
const TREE_HEADER: usize = 8;
const QUEUE_ENTRY: usize = 4;

const ENTERED: u8 = 1;
const FIN_SENT: u8 = 2;
const DEAD: u8 = 4;
/// The FSM's GameObject (or an ancestor) is inactive: it is not stepped and gets no events until it is activated again.
const INACTIVE: u8 = 8;
/// What the kernel tests for it: nothing in a build without boss trees (their banks are the only ones that switch an FSM
/// off), so the light trees' kernel is the same code as before the boss tier.
const GATE: u8 = if cfg!(feature = "boss") { INACTIVE } else { 0 };

/// What the actor gives the actions and takes back. All Q16.16.
#[derive(Clone, Copy, Debug)]
pub struct Env {
    /// Time since the previous step in Q16.16 simulation ticks (one tick = 65536): the game clock a plain `Wait`
    /// counts, and the wall clock a `Wait` with realTime counts (it keeps running through a pause).
    pub dt_scaled: i32,
    pub dt_real: i32,
    pub pos: [i32; 3],
    pub hero: [i32; 3],
    pub camera: [i32; 3],
    /// The Walker's three senses: grounded, wall ahead, ledge ahead.
    pub senses: (bool, bool, bool),
    pub walk: WalkState,
    pub walk_params: WalkParams,
    /// Written by WalkLeftRight: this step's horizontal speed (signed).
    pub velocity: i32,
    /// Up, right, down, left contact bits for CheckCollisionSide.
    pub contacts: u8,
    /// Gruzzer body: heading and speed set by SetVelocityAsAngle, the facing FaceDirection derives.
    pub angle: i32,
    pub speed: i32,
    pub facing: i8,
    /// The body's velocity. FaceDirection reads its sign; the Gruzzer keeps only the heading's sign here.
    pub vel: [i32; 2],
    /// Vengefly senses, supplied by the actor: the line-of-sight detector's two answers and the alert radius.
    pub can_see_hero: bool,
    pub in_alert_range: bool,
    pub alert_range: i32,
    /// BoundsBoxCollider's answer, supplied by the actor: the size (x, y; Q16.16) of the collider the tree names.
    pub bounds: [i32; 2],
    /// Ticks left in the clip being played (0xffff loops, 0 = it has completed).
    pub anim_left: u16,
    /// Clips asked for this step, in order: (a cooked string id, the tick to start at). `play_count` of them.
    pub plays: [(u32, u16); 3],
    pub play_count: u8,
    /// (clip string id, length in 60 Hz ticks, 0xffff = loops) for the clips this actor plays.
    pub clips: [(u32, u16); 4],
    /// One-shot sounds asked for this step (bit set), and the audio pitch last set.
    pub sound: u8,
    pub pitch: i32,
    /// Particle emitters asked for or stopped this step (`FX_*`); the adapter presents what it has.
    pub fx: u8,
    /// What the actions touched this step: `DIRTY_*` (the velocity, the facing, each velocity axis written, the scale).
    pub dirty: u8,
    /// The actor's Walker component (walker.rs), null when it has none: StartWalker, StopWalker and SetWalkerFacing act on it.
    pub walker: *mut crate::walker::Walker,
    /// What the Walker's own queries found this step (`walker::WS_*`).
    pub walker_senses: u8,
    /// The actor's transform x scale (Q16.16): SetScale, FlipScale, GetScale and the Walker read and write it.
    pub scale_x: i32,
    /// The actor's transform y scale (Q16.16): GetScale reads it and FlipScale flips it; only its sign is kept elsewhere
    /// (`position_of` mirrors the children by it, as the x scale's sign).
    pub scale_y: i32,
    /// The clip AudioPlayRandom picked this step (an index into its list).
    pub sound_pick: u8,
    /// Writes to the actor's HealthManager this step (`HEALTH_*`) and the hp SetHP set.
    pub health: u8,
    /// SetRecoilFreeze wrote the actor's `Recoil.freezeInPlace` this step (`RECOIL_*`).
    pub recoil: u8,
    pub hp: i32,
    /// InstaDeath's direction (the sign of its operand: 1 or -1) for `HEALTH_DIE`.
    pub die_dir: i8,
    /// SetDamageHeroAmount's `DamageHero.damageDealt` (clamped to 0..=127); -1 = not written.
    pub damage_hero: i8,
    /// SetGeoDrop's small, medium and large counts the actor's HealthManager takes; -1 = not written (a count above
    /// `i16::MAX` is held there).
    pub geo: [i16; 3],
    /// SetAudioVolume's volume of the actor's AudioSource (Q16.16); -1 until it is written.
    pub volume: i32,
    /// The clip SetAudioClip put on the actor's AudioSource (a cooked string id), with `SOUND_CLIP`.
    pub audio_clip: u32,
    /// The clip AudioPlay played as a one-shot (a cooked string id), with `SOUND_ONE_SHOT`.
    pub one_shot: u32,
    /// The clip AudioPlayerOneShot picked (a cooked string id, `NO_PLAY`: none) and its player's pitch range (pitchMin,
    /// pitchMax; Q16.16), with `SOUND_STARTLE`. The pitch is not drawn here: the tree's generator is left to its own draws.
    pub player_clip: u32,
    pub player_pitch: [i32; 2],
    /// SetCircleCollider switched the actor's circle collider (`COLLIDER_*`).
    pub collider: u8,
    /// Switches the actions threw on the actor this step (`SW_*`): its MeshRenderer, its Collider2D, its Rigidbody2D's
    /// isKinematic (each with its value in the next bit), and an AudioStop of its AudioSource.
    pub switches: u8,
    /// SetGravity2dScale's `Rigidbody2D.gravityScale` (Q16.16); `UNWRITTEN` until it is written.
    pub gravity: i32,
    /// SetRecoilSpeed's `Recoil` speed (Q16.16), with `RECOIL_SPEED`.
    pub recoil_speed: i32,
    /// SendMessage to the actor this step: the method (a cooked string id, `NO_PLAY`: none) and its int argument. The adapter
    /// does what the method does for the scripts it models.
    pub message: (u32, i32),
    /// HealthManager.GetAttackDirection's answer, supplied by the actor: `directionOfLastAttack` (0 right, 1 up, 2 left,
    /// 3 down, as the hit's cardinal).
    pub attack_direction: i32,
    /// The CallMethodProper of this step the adapter carries out (`CALL_*`, 0: none) and the object it names.
    pub call: (u8, u8),
    /// Tk2dSpriteSetScale's sprite scale (x, y; Q16.16), with `DIRTY_SPRITE_SCALE`.
    pub sprite_scale: [i32; 2],
    /// The clip playing reached its trigger frame this step (tk2d's frame event, which Tk2dWatchAnimationEvents raises).
    pub trigger_frame: bool,
    /// The FlingObjectsFromGlobalPool request of this step (fling.rs; `count` 0: none).
    pub fling: crate::fling::Fling,
    /// The room's terrain edges (Q16.16 segments, layer Terrain) that RayCast2d casts against; null with no terrain.
    pub terrain: *const [i32; 4],
    pub terrain_count: u16,
    /// The save record's PlayerData reserve (null when the tree has no business with it) and the writes made.
    pub pd: *mut i32,
    pub pd_writes: u16,
    /// The actor's z rotation, Q16.16 degrees in [0, 360) as Unity's `eulerAngles.z` reads it: GetRotation reads it,
    /// iTweenRotateTo, LookAt2dGameObjectSmooth and RotateTo turn it.
    pub rotation: i32,
    /// The child that carries the actor's sprite (`ENT_SELF` when the actor carries it itself, NONE8 for none named) and its
    /// local z rotation (Q16.16 degrees in [0, 360)): SetRotation and Rotate on that child turn the drawn art, not the body.
    pub art: u8,
    pub art_rotation: i32,
    /// The actor's children the tree names, as `(entity handle, local x, local y)` in the actor's unturned frame (Q16.16),
    /// `point_count` of them; null when the tree names none. `position_of` mirrors them by the scales and turns them by `rotation`.
    pub points: *const (u8, [i32; 2]),
    pub point_count: u8,
    /// What became of those children (`points` order, `point_count` of them), kept by the adapter across steps: whether each
    /// is active or destroyed, and its scale. Null when the adapter keeps none: the actions on a child then change nothing.
    pub kids: *mut Kid,
    /// The CreateObject and FireAtTarget request of this step (`Spawn::count` 0: none).
    pub spawn: Spawn,
    /// The FSM whose iTweenMoveBy last started on the actor (NONE8: none). iTween.ConflictCheck disposes a running move of
    /// the same object when another starts, so only this FSM's MoveBy moves it; the caller keeps it across steps.
    pub move_tween: u8,
    /// The Hatcher cage's children still in it, a bit per child (`ENT_CAGE_CHILD` + bit): GetChildCount and GetRandomChild of
    /// `ENT_CAGE` read it. Zero for a tree with no cage.
    pub cage: u32,
    /// What the actions asked of a cage child this step (`Order::handle` NONE8: nothing).
    pub order: Order,
    /// The hero's contact with this script's trigger volume this tick: bit 0 entered, 1 inside, 2 left.
    pub trigger: u8,
    /// The nail's slash against the same volume this tick: bit 0 entered, 1 inside, 2 left (Trigger2dEventLayer's
    /// "Nail Attack").
    pub nail: u8,
    /// Terrain against the volume of the FSM `terrain_fsm` names this tick: bit 0 entered, 1 inside, 2 left
    /// (Trigger2dEventLayer on layer 8).
    pub terrain_touch: u8,
    pub terrain_fsm: u8,
    /// The FSMs (bit per FSM index) whose Trigger2dEvent reads `trigger`; the others' volumes have no hero contact. All by
    /// default (a tree with one trigger volume).
    pub trigger_fsms: u8,
    /// A boss tree's scene objects and native requests (fsm3_world.rs); null for a light tree.
    #[cfg(feature = "boss")]
    pub world: *mut crate::fsm3_world::World,
    /// Oracle replay only: values the next RandomFloat calls return instead of drawing (consumed in order).
    #[cfg(feature = "trace")]
    pub forced_random: [i32; 8],
    #[cfg(feature = "trace")]
    pub forced_n: u8,
    /// Oracle replay only: the event the next SendRandomEvent draw must pick, and the length (Q16.16 seconds) the next
    /// WaitRandom of each FSM must wait (-1: draw).
    #[cfg(feature = "trace")]
    pub forced_events: [u8; 4],
    #[cfg(feature = "trace")]
    pub forced_events_n: u8,
    #[cfg(feature = "trace")]
    pub forced_wait: [i32; 24],
}
pub const NO_PLAY: u32 = u32::MAX;
/// `AudioPlayerOneShot`: a pooled player plays one of the action's clips (`Env::player_clip`, `Env::player_pitch`). The
/// Vengefly's startle cry was its first user, hence the name.
pub const SOUND_STARTLE: u8 = 1;
/// `AudioPlaySimple`: a one-shot on the actor's own audio source.
pub const SOUND_SIMPLE: u8 = 2;
pub const FX_PARTICLES_PLAY: u8 = 1;
pub const FX_PARTICLES_STOP: u8 = 2;
pub const DIRTY_VEL: u8 = 1;
pub const DIRTY_FACING: u8 = 2;
/// Which velocity components were written (with `DIRTY_VEL`), and the scale.
pub const DIRTY_VEL_X: u8 = 4;
pub const DIRTY_VEL_Y: u8 = 8;
pub const DIRTY_SCALE: u8 = 16;
pub const DIRTY_SPRITE_SCALE: u8 = 32;
/// DetachChildren unparented the actor's children.
pub const DIRTY_DETACH_CHILDREN: u8 = 64;
/// DestroySelf destroyed the actor.
pub const DIRTY_DESTROY: u8 = 128;
/// `Env::collider`: SetCircleCollider wrote the collider's `enabled` (its value in the next bit).
pub const COLLIDER_CIRCLE: u8 = 1;
pub const COLLIDER_CIRCLE_ON: u8 = 2;
/// The actor's own looping AudioSource was told to play or stop this step (`SOUND_LOOP`); `SOUND_LOOP_ON` says the last
/// order was play. `SOUND_RANDOM`: AudioPlayRandom played a one-shot (`Env::sound_pick`, at `Env::pitch`).
pub const SOUND_LOOP: u8 = 4;
pub const SOUND_LOOP_ON: u8 = 8;
pub const SOUND_RANDOM: u8 = 16;
/// SetAudioClip changed the clip of the actor's AudioSource (`Env::audio_clip`).
pub const SOUND_CLIP: u8 = 32;
/// AudioPlay started the actor's AudioSource on its own clip (`SOUND_PLAY`) or played `Env::one_shot` on it (`SOUND_ONE_SHOT`);
/// the action's volume is not kept.
pub const SOUND_PLAY: u8 = 64;
pub const SOUND_ONE_SHOT: u8 = 128;
/// `Env::health`: SetHP wrote `hp`; SetHealthManagerReset wrote `deathReset` (its value in the next bit); SetIsDead wrote
/// `isDead` (its value in the next bit).
pub const HEALTH_HP: u8 = 1;
pub const HEALTH_DEATH_RESET: u8 = 2;
pub const HEALTH_DEATH_RESET_ON: u8 = 4;
pub const HEALTH_IS_DEAD: u8 = 8;
pub const HEALTH_IS_DEAD_ON: u8 = 16;
/// `Env::fx`: SetParticleEmission turned an emitter's emission on or off.
pub const FX_EMISSION_ON: u8 = 4;
pub const FX_EMISSION_OFF: u8 = 8;
/// `Env::health`: SetInvincible wrote `invincible` (its value in the next bit).
pub const HEALTH_INVINCIBLE: u8 = 32;
pub const HEALTH_INVINCIBLE_ON: u8 = 64;
/// `Env::health`: InstaDeath asked for `HealthManager.Die` in `Env::die_dir` (the adapter skips it when the actor is dead).
pub const HEALTH_DIE: u8 = 128;
/// `Env::recoil`: SetRecoilFreeze wrote `freezeInPlace` (its value in the next bit).
pub const RECOIL_FREEZE: u8 = 1;
pub const RECOIL_FREEZE_ON: u8 = 2;
/// `Env::recoil`: SetRecoilSpeed wrote the speed (`Env::recoil_speed`).
pub const RECOIL_SPEED: u8 = 4;
/// `Env::switches`.
pub const SW_MESH: u8 = 1;
pub const SW_MESH_ON: u8 = 2;
pub const SW_COLLIDER: u8 = 4;
pub const SW_COLLIDER_ON: u8 = 8;
pub const SW_KINEMATIC: u8 = 16;
pub const SW_KINEMATIC_ON: u8 = 32;
pub const SW_AUDIO_STOP: u8 = 64;
/// CallMethodProper's methods, as the cook codes them: HealthManager.GetAttackDirection (answered from
/// `Env::attack_direction`), HeroController.RelinquishControl, RegainControl and StartAnimationControl, and
/// DialogueBox.StartConversation (requests in `Env::call`).
pub const CALL_GET_ATTACK_DIRECTION: u8 = 1;
pub const CALL_RELINQUISH_CONTROL: u8 = 2;
pub const CALL_REGAIN_CONTROL: u8 = 3;
pub const CALL_START_ANIMATION_CONTROL: u8 = 4;
pub const CALL_START_CONVERSATION: u8 = 5;
/// An Env value no action has written.
pub const UNWRITTEN: i32 = i32::MIN;
/// `Env::fx`: ActivateGameObject switched one of the actor's children on (an effect sprite; the adapter presents what it
/// has).
pub const FX_CHILD_ON: u8 = 16;
/// The object CreateObject made this step, as the handle it stores (the light tier makes at most one a step).
pub const ENT_SPAWNED: u8 = 0xfc;

/// An order to a child of the Hatcher cage (hk_format::fsm3::is_cage_child): the light tier keeps no other object, so what
/// SetPosition, SetVelocity2d and SendEventByName ask of one is handed to the actor's adapter after the pass. One child a step:
/// an action naming another child starts the order again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    /// The child (NONE8: no order this step).
    pub handle: u8,
    /// The event sent to it (NONE8: none).
    pub event: u8,
    /// Which of `pos` and `vel` were written (`ORDER_*`).
    pub set: u8,
    /// World position and velocity, Q16.16.
    pub pos: [i32; 2],
    pub vel: [i32; 2],
}
impl Order {
    pub const NONE: Order = Order { handle: NONE8, event: NONE8, set: 0, pos: [0; 2], vel: [0; 2] };
}
pub const ORDER_POS_X: u8 = 1;
pub const ORDER_POS_Y: u8 = 2;
pub const ORDER_VEL_X: u8 = 4;
pub const ORDER_VEL_Y: u8 = 8;
impl Env {
    /// The order to cage child `handle`, started afresh when the step's order named another one.
    pub fn order_to(&mut self, handle: u8) -> &mut Order {
        if self.order.handle != handle {
            self.order = Order { handle, ..Order::NONE };
        }
        &mut self.order
    }
}

/// CreateObject and FireAtTarget on the light tier: the object is made by the actor's adapter after the pass, at the
/// spawn point CreateObject named; FireAtTarget's aim is taken from that point when the adapter makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawn {
    /// Objects asked for this step (0 or 1).
    pub count: u8,
    /// The prefab (the tree's entity handle for it) and the spawn point (an entity handle, NONE8: the actor).
    pub prefab: u8,
    pub point: u8,
    /// FireAtTarget on the made object: the target (NONE8: not fired), its offset, the speed and the spread (Q16.16).
    pub target: u8,
    pub offset: [i32; 2],
    pub speed: i32,
    pub spread: i32,
    /// CreateObject's and SpawnObjectFromGlobalPool's `position`: an offset from the spawn point, or the world position when
    /// the action names no spawn point (`SPAWN_NO_POINT`; the origin when it names neither). Q16.16.
    pub place: [i32; 2],
    /// Their `rotation`'s z angle when one is given (`SPAWN_TURNED`; otherwise the spawn point's, Q16.16 degrees).
    pub rotation: i32,
    /// `SPAWN_NO_POINT`, `SPAWN_TURNED`.
    pub how: u8,
}
/// The action named no spawn point: `Spawn::place` is the world position.
pub const SPAWN_NO_POINT: u8 = 1;
/// The action gave a rotation: `Spawn::rotation` replaces the spawn point's.
pub const SPAWN_TURNED: u8 = 2;
impl Spawn {
    pub const NONE: Spawn = Spawn {
        count: 0,
        prefab: NONE8,
        point: NONE8,
        target: NONE8,
        offset: [0; 2],
        speed: 0,
        spread: 0,
        place: [0; 2],
        rotation: 0,
        how: 0,
    };
}

impl Env {
    pub const fn new() -> Self {
        Self {
            dt_scaled: 65536,
            dt_real: 65536,
            pos: [0; 3],
            hero: [0; 3],
            camera: [0; 3],
            senses: (false, false, false),
            walk: WalkState::new(-1, false),
            walk_params: WalkParams { speed: 0, turn_ticks: 0, turn_cooldown_ticks: 0 },
            velocity: 0,
            contacts: 0,
            angle: 0,
            speed: 0,
            facing: -1,
            vel: [0; 2],
            can_see_hero: false,
            in_alert_range: false,
            alert_range: 0,
            bounds: [0; 2],
            switches: 0,
            gravity: UNWRITTEN,
            recoil_speed: 0,
            message: (NO_PLAY, 0),
            attack_direction: 0,
            call: (0, NONE8),
            anim_left: 0xffff,
            plays: [(NO_PLAY, 0); 3],
            play_count: 0,
            clips: [(NO_PLAY, 0xffff); 4],
            sound: 0,
            pitch: 0,
            fx: 0,
            dirty: 0,
            walker: core::ptr::null_mut(),
            walker_senses: 0,
            scale_x: crate::ONE,
            scale_y: crate::ONE,
            sound_pick: 0,
            health: 0,
            recoil: 0,
            hp: 0,
            die_dir: 1,
            damage_hero: -1,
            geo: [-1; 3],
            volume: -1,
            one_shot: 0,
            player_clip: NO_PLAY,
            player_pitch: [0; 2],
            collider: 0,
            sprite_scale: [crate::ONE; 2],
            trigger_frame: false,
            fling: crate::fling::Fling { object: 0, count: 0, origin: [0; 2], speed: [0; 2], angle: [0; 2], variation: [0; 2], seed: 0, cartesian: false },
            audio_clip: 0,
            terrain: core::ptr::null(),
            terrain_count: 0,
            pd: core::ptr::null_mut(),
            pd_writes: 0,
            rotation: 0,
            art: NONE8,
            art_rotation: 0,
            points: core::ptr::null(),
            point_count: 0,
            kids: core::ptr::null_mut(),
            spawn: Spawn::NONE,
            move_tween: NONE8,
            cage: 0,
            order: Order::NONE,
            trigger: 0,
            nail: 0,
            terrain_touch: 0,
            terrain_fsm: 0xff,
            trigger_fsms: 0xff,
            #[cfg(feature = "boss")]
            world: core::ptr::null_mut(),
            #[cfg(feature = "trace")]
            forced_random: [0; 8],
            #[cfg(feature = "trace")]
            forced_n: 0,
            #[cfg(feature = "trace")]
            forced_events: [0xff; 4],
            #[cfg(feature = "trace")]
            forced_events_n: 0,
            #[cfg(feature = "trace")]
            forced_wait: [-1; 24],
        }
    }
}
impl Env {
    /// Where entity `handle` is: the actor, the hero, the camera, one of the actor's `points` (its local offset mirrored
    /// by the signs of the actor's scales, then turned by its rotation: `Transform.TransformPoint`, whose magnitudes the
    /// cook already took); anything else is the origin.
    pub fn position_of(&self, handle: u8) -> [i32; 3] {
        match handle {
            f3::ENT_SELF => self.pos,
            f3::ENT_HERO => self.hero,
            f3::ENT_CAMERA => self.camera,
            _ => self.point(handle).map_or([0; 3], |o| {
                let o = [if self.scale_x < 0 { -o[0] } else { o[0] }, if self.scale_y < 0 { -o[1] } else { o[1] }];
                let t = turn(o, self.rotation);
                [self.pos[0] + t[0], self.pos[1] + t[1], self.pos[2]]
            }),
        }
    }
    /// The entity handle of the actor's child number `i` (in the order the tree names them), NONE8 past the last.
    pub fn child(&self, i: usize) -> u8 {
        if self.points.is_null() || i >= self.point_count as usize {
            return NONE8;
        }
        // SAFETY: the adapter points `points` at `point_count` entries of its family's static table.
        unsafe { (*self.points.add(i)).0 }
    }
    /// The local offset of child `handle`, if the tree's actor has it.
    pub fn point(&self, handle: u8) -> Option<[i32; 2]> {
        if self.points.is_null() {
            return None;
        }
        // SAFETY: the adapter points `points` at `point_count` entries of its family's static table.
        let points = unsafe { core::slice::from_raw_parts(self.points, self.point_count as usize) };
        points.iter().find(|p| p.0 == handle).map(|p| p.1)
    }
}

/// One of the actor's children as the actions left it (`Env::kids`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kid {
    /// `KID_ON`, `KID_GONE`.
    pub flags: u8,
    /// Its local x and y scale (Q16.16).
    pub scale: [i32; 2],
}
/// The child is active (ActivateGameObject).
pub const KID_ON: u8 = 1;
/// The child was destroyed (DestroyObject): nothing switches it on again.
pub const KID_GONE: u8 = 2;
impl Kid {
    /// A child as authored: active or not, at scale 1.
    pub const fn new(on: bool) -> Self {
        Kid { flags: if on { KID_ON } else { 0 }, scale: [crate::ONE; 2] }
    }
}
impl Env {
    /// The actor's children the tree names (`points`).
    #[inline(always)]
    pub fn set_points(&mut self, points: &'static [(u8, [i32; 2])]) {
        self.points = points.as_ptr();
        self.point_count = points.len() as u8;
    }
    /// The state of child `handle`, when the adapter keeps it.
    pub fn kid(&mut self, handle: u8) -> Option<&mut Kid> {
        if self.kids.is_null() || self.points.is_null() {
            return None;
        }
        // SAFETY: the adapter points `points` at `point_count` entries of its family's static table.
        let points = unsafe { core::slice::from_raw_parts(self.points, self.point_count as usize) };
        let i = points.iter().position(|p| p.0 == handle)?;
        // SAFETY: the adapter points `kids` at `point_count` entries it owns for the length of the step.
        Some(unsafe { &mut *self.kids.add(i) })
    }
}

/// `v` turned counter-clockwise by `deg` (Q16.16 degrees), Q16.16.
#[inline(never)]
pub fn turn(v: [i32; 2], deg: i32) -> [i32; 2] {
    if deg == 0 {
        return v;
    }
    let q12 = (deg.rem_euclid(360 << 16) / 5760) as u16;
    let (s, c) = (psx_math::sincos::sin_q12(q12), psx_math::sincos::cos_q12(q12));
    use psx_math::int32::mul_shr_i32;
    [mul_shr_i32(v[0], c, 12) - mul_shr_i32(v[1], s, 12), mul_shr_i32(v[0], s, 12) + mul_shr_i32(v[1], c, 12)]
}

/// `Mathf.Atan2(y, x) * Rad2Deg` as Q16.16 degrees in (-180, 180].
#[inline(never)]
pub fn atan2_deg(y: i32, x: i32) -> i32 {
    let d = psx_math::sincos::atan2_q12_fine(y, x) as i32 * 5760;
    if d > 180 << 16 {
        d - (360 << 16)
    } else {
        d
    }
}

/// An angle as Unity's `eulerAngles.z` reads it back: Q16.16 degrees in [0, 360).
#[inline(always)]
pub fn euler(deg: i32) -> i32 {
    deg.rem_euclid(360 << 16)
}
impl Default for Env {
    fn default() -> Self {
        Self::new()
    }
}

/// One actor's FSMs: the bank, the runtime block, the world.
pub struct Tree<'a> {
    pub bank: Bank<'a>,
    mem: *mut u8,
    pub env: &'a mut Env,
    budget: u8,
}

/// What a handler sees: the tree, the FSM it belongs to and the action's operands.
pub struct Ctx<'t, 'a> {
    pub t: &'t mut Tree<'a>,
    pub f: u8,
    pub flags: u8,
    pub phase: u8,
    /// Index of the action within its state.
    pub index: u8,
    ops: usize,
    /// Byte offsets from the runtime block of this FSM's regions: cells, scratch bytes, bits, object handles,
    /// finished set. Worked out once per pass so an operand access is an add, not a walk over the bank.
    at: [u16; 5],
}

pub type Handler = fn(&mut Ctx<'_, '_>, u8) -> u16;

#[inline(always)]
fn dir_u16(bank: Bank<'_>, f: u8, k: usize) -> usize {
    bank.u16_at(bank.dir_at(f) + k)
}

/// Byte offset of FSM `f`'s data in the runtime block (4-aligned): after the headers and the queue,
/// each FSM's data in bank order. `f` = the FSM count gives the end.
fn fsm_base(bank: Bank<'_>, f: u8) -> usize {
    let mut at = TREE_HEADER + QUEUE_ENTRY * bank.queue_cap() as usize + FSM_HEADER * bank.fsm_count() as usize;
    for g in 0..f {
        at = (at + 3) & !3;
        at += 4 * dir_u16(bank, g, 4)
            + bank.byte(bank.dir_at(g) + 10) as usize
            + dir_u16(bank, g, 6).div_ceil(8)
            + dir_u16(bank, g, 8)
            + bank.byte(bank.dir_at(g) + 3) as usize;
    }
    (at + 3) & !3
}

/// Where FSM `f`'s data regions start, as byte offsets from the block: 0 cells, 1 scratch bytes, 2 bits,
/// 3 object handles, 4 finished set.
#[inline(never)]
unsafe fn layout(b: Bank<'_>, mem: *mut u8, f: u8) -> [u16; 5] {
    let h = mem.add(TREE_HEADER + QUEUE_ENTRY * b.queue_cap() as usize + FSM_HEADER * f as usize);
    let words = *h.add(3);
    let mut at = if words == 0 { fsm_base(b, f) } else { usize::from(words) * 4 };
    let mut out = [0u16; 5];
    for k in 0..5 {
        out[k] = at as u16;
        at += match k {
            0 => 4 * dir_u16(b, f, 4),
            1 => b.byte(b.dir_at(f) + 10) as usize,
            2 => dir_u16(b, f, 6).div_ceil(8),
            3 => dir_u16(b, f, 8),
            _ => 0,
        };
    }
    out
}

/// A tree's runtime block read without a world: what an actor asks of its graph between steps.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    bank: Bank<'a>,
    mem: *mut u8,
}
impl<'a> Block<'a> {
    /// # Safety
    /// `mem` must have been laid out by `Tree::init` for this exact bank.
    #[inline(always)]
    pub unsafe fn new(bank: Bank<'a>, mem: *mut u8) -> Self {
        Self { bank, mem }
    }
    #[inline(always)]
    unsafe fn fh(&self, f: u8) -> *mut u8 {
        self.mem.add(TREE_HEADER + QUEUE_ENTRY * self.bank.queue_cap() as usize + FSM_HEADER * f as usize)
    }
    /// The state FSM `f` is in.
    #[inline(never)]
    pub fn state(&self, f: u8) -> u8 {
        unsafe { *self.fh(f) }
    }
    /// The state it came from.
    pub fn previous(&self, f: u8) -> u8 {
        unsafe { *self.fh(f).add(1) }
    }
    #[inline(never)]
    pub fn dead(&self, f: u8) -> bool {
        unsafe { *self.fh(f).add(2) & DEAD != 0 }
    }
    /// Activate (restart from its start state, variables kept) or deactivate FSM `f`, as Unity does with its GameObject.
    /// Returns whether anything changed.
    #[inline(never)]
    pub fn set_active(&self, f: u8, on: bool) -> bool {
        unsafe {
            let h = self.fh(f);
            let was_off = *h.add(2) & INACTIVE != 0;
            if on && was_off {
                let start = self.bank.dir(f).start;
                *h = start;
                *h.add(1) = start;
                *h.add(2) &= !(ENTERED | FIN_SENT | INACTIVE);
                let lay = layout(self.bank, self.mem, f);
                core::ptr::write_bytes(self.mem.add(lay[4] as usize), 0, self.bank.byte(self.bank.dir_at(f) + 3) as usize);
                true
            } else if !on && !was_off {
                *h.add(2) |= INACTIVE;
                true
            } else {
                false
            }
        }
    }
    /// Whether FSM `f` is switched off with its GameObject.
    #[inline(never)]
    pub fn inactive(&self, f: u8) -> bool {
        unsafe { *self.fh(f).add(2) & INACTIVE != 0 }
    }
    /// Stop FSM `f` for good (the actor died).
    #[inline(never)]
    pub fn kill(&self, f: u8) {
        unsafe { *self.fh(f).add(2) |= DEAD }
    }
    /// Cell `i` of FSM `f` (tests and telemetry; handlers use the operand API).
    #[inline(never)]
    pub fn cell(&self, f: u8, i: usize) -> i32 {
        unsafe { self.mem.add(layout(self.bank, self.mem, f)[0] as usize).cast::<i32>().add(i).read_unaligned() }
    }
    pub fn set_cell(&self, f: u8, i: usize, v: i32) {
        unsafe { self.mem.add(layout(self.bank, self.mem, f)[0] as usize).cast::<i32>().add(i).write_unaligned(v) }
    }
    #[inline(never)]
    pub fn scratch_word(&self, f: u8, off: usize) -> i32 {
        unsafe { self.mem.add(layout(self.bank, self.mem, f)[1] as usize).add(off).cast::<i32>().read_unaligned() }
    }
    pub fn bit_value(&self, f: u8, i: usize) -> bool {
        unsafe { *self.mem.add(layout(self.bank, self.mem, f)[2] as usize).add(i >> 3) & (1 << (i & 7)) != 0 }
    }
    #[inline(always)]
    pub fn set_bit(&self, f: u8, i: usize, v: bool) {
        unsafe {
            let byte = self.mem.add(layout(self.bank, self.mem, f)[2] as usize).add(i >> 3);
            *byte = (*byte & !(1 << (i & 7))) | ((v as u8) << (i & 7));
        }
    }
    /// Object handle slot `i` of FSM `f`.
    pub fn obj(&self, f: u8, i: usize) -> u8 {
        unsafe { *self.mem.add(layout(self.bank, self.mem, f)[3] as usize).add(i) }
    }
    pub fn set_obj(&self, f: u8, i: usize, h: u8) {
        unsafe { *self.mem.add(layout(self.bank, self.mem, f)[3] as usize).add(i) = h }
    }
}

impl<'a> Tree<'a> {
    /// Lay a tree out in `mem` and apply every FSM's initial images. FSMs start un-entered:
    /// the first `step` enters their start state.
    ///
    /// # Safety
    /// `mem` must be `bank.runtime_bytes()` long and 4-aligned; `bank` must have passed `Bank::parse`.
    #[inline(never)]
    pub unsafe fn init(bank: Bank<'a>, mem: *mut u8, env: &'a mut Env, seed: u32) -> Self {
        let n = bank.fsm_count();
        let total = bank.runtime_bytes();
        core::ptr::write_bytes(mem, 0, total);
        mem.cast::<u32>().write(seed);
        let cap = bank.queue_cap() as usize;
        for f in 0..n {
            let d = bank.dir(f);
            let h = mem.add(TREE_HEADER + QUEUE_ENTRY * cap + FSM_HEADER * f as usize);
            *h = d.start;
            *h.add(1) = d.start;
            let cells = fsm_base(bank, f);
            // Cache the aligned base in the spare header byte. Zero keeps the full walk for large offsets.
            *h.add(3) = if cells < 1024 { (cells >> 2) as u8 } else { 0 };
            let bits = cells + 4 * d.cells as usize + d.scratch as usize;
            let objs = bits + (d.bits as usize).div_ceil(8);
            // Initial images: non-zero cells, then the bit image (if any), then the object handles.
            let mut p = d.init_at as usize;
            for _ in 0..d.init_count {
                let slot = if d.wide {
                    let s = bank.u16_at(p);
                    p += 2;
                    s
                } else {
                    let s = bank.byte(p) as usize;
                    p += 1;
                    s
                };
                let v = i32::from_le_bytes([bank.byte(p), bank.byte(p + 1), bank.byte(p + 2), bank.byte(p + 3)]);
                p += 4;
                mem.add(cells + 4 * slot).cast::<i32>().write_unaligned(v);
            }
            let tail = d.end as usize - p;
            let bit_bytes = tail - d.objs as usize;
            core::ptr::copy_nonoverlapping(bank.bytes().as_ptr().add(p), mem.add(bits), bit_bytes);
            core::ptr::copy_nonoverlapping(bank.bytes().as_ptr().add(p + bit_bytes), mem.add(objs), d.objs as usize);
        }
        debug_assert!(fsm_base(bank, n) <= total);
        Self { bank, mem, env, budget: BUDGET }
    }

    /// Attach an already initialised runtime block (the actor keeps it between steps).
    ///
    /// # Safety
    /// `mem` must have been laid out by `init` for this exact bank.
    #[inline(always)]
    pub unsafe fn attach(bank: Bank<'a>, mem: *mut u8, env: &'a mut Env) -> Self {
        Self { bank, mem, env, budget: BUDGET }
    }

    #[inline(always)]
    unsafe fn fh(&self, f: u8) -> *mut u8 {
        self.mem.add(TREE_HEADER + QUEUE_ENTRY * self.bank.queue_cap() as usize + FSM_HEADER * f as usize)
    }
    /// One of FSM `f`'s data regions, see `layout`.
    #[inline(never)]
    unsafe fn region(&self, f: u8, k: usize) -> *mut u8 {
        self.mem.add(layout(self.bank, self.mem, f)[k] as usize)
    }

    #[inline(always)]
    pub fn block(&self) -> Block<'a> {
        Block { bank: self.bank, mem: self.mem }
    }
    pub fn state(&self, f: u8) -> u8 {
        self.block().state(f)
    }
    pub fn previous(&self, f: u8) -> u8 {
        self.block().previous(f)
    }
    pub fn dead(&self, f: u8) -> bool {
        self.block().dead(f)
    }
    pub fn kill(&mut self, f: u8) {
        self.block().kill(f)
    }
    pub fn set_active(&mut self, f: u8, on: bool) -> bool {
        self.block().set_active(f, on)
    }
    pub fn cell(&self, f: u8, i: usize) -> i32 {
        self.block().cell(f, i)
    }
    pub fn set_cell(&mut self, f: u8, i: usize, v: i32) {
        self.block().set_cell(f, i, v)
    }
    pub fn scratch_word(&self, f: u8, off: usize) -> i32 {
        self.block().scratch_word(f, off)
    }
    pub fn bit_value(&self, f: u8, i: usize) -> bool {
        self.block().bit_value(f, i)
    }
    #[inline(always)]
    pub fn set_bit(&mut self, f: u8, i: usize, v: bool) {
        self.block().set_bit(f, i, v)
    }
    pub fn obj(&self, f: u8, i: usize) -> u8 {
        self.block().obj(f, i)
    }
    pub fn set_obj(&mut self, f: u8, i: usize, h: u8) {
        self.block().set_obj(f, i, h)
    }
    /// Transitions refused because the step ran out of budget.
    pub fn faults(&self) -> u8 {
        unsafe { *self.mem.add(5) }
    }
    pub fn rng(&self) -> u32 {
        unsafe { self.mem.cast::<u32>().read() }
    }

    // ---- the machine ------------------------------------------------------------------

    /// Take the transition for `event` in FSM `f`, if the state or the globals have one.
    /// Returns whether the FSM changed state (the caller then runs the enter pass).
    #[inline(never)]
    unsafe fn transition(&mut self, f: u8, event: u8) -> bool {
        let b = self.bank;
        let h = self.fh(f);
        let rec = self.bank.state(f, *h);
        let mut target = NONE8;
        let mut at = rec.block as usize;
        for _ in 0..rec.transitions {
            if b.byte(at) == event {
                target = b.byte(at + 1);
                break;
            }
            at += 2;
        }
        if target == NONE8 {
            let d = self.bank.dir(f);
            let mut g = d.globals_at as usize;
            for _ in 0..d.globals {
                if b.byte(g) == event {
                    target = b.byte(g + 1);
                    break;
                }
                g += 2;
            }
        }
        target != NONE8 && self.jump(f, target, event)
    }

    /// Move FSM `f` to state `target` on `event` (NONE8: GotoPreviousState), the state it leaves becoming the previous one.
    /// Returns false when the step's transition budget is spent, which kills the FSM.
    #[inline(never)]
    unsafe fn jump(&mut self, f: u8, target: u8, event: u8) -> bool {
        let _ = event; // the trace's alone
        let h = self.fh(f);
        if self.budget == 0 {
            *h.add(2) |= DEAD;
            *self.mem.add(5) = (*self.mem.add(5)).saturating_add(1);
            return false;
        }
        self.budget -= 1;
        trace!(trace::Ev::Transition { fsm: f, event, from: *h, to: target });
        *h.add(1) = *h;
        *h = target;
        *h.add(2) &= !(ENTERED | FIN_SENT);
        core::ptr::write_bytes(self.region(f, 4), 0, self.bank.byte(self.bank.dir_at(f) + 3) as usize);
        true
    }

    /// Run the enter pass of the state FSM `f` is in, and again after every transition it takes.
    #[inline(never)]
    unsafe fn enter(&mut self, f: u8) {
        loop {
            let h = self.fh(f);
            if *h.add(2) & (ENTERED | DEAD | GATE) != 0 {
                return;
            }
            *h.add(2) |= ENTERED;
            trace!(trace::Ev::StateEnter { fsm: f, state: *h });
            if !self.pass(f, PH_ENTER) {
                return;
            }
        }
    }

    /// One ordered pass over the current state's actions. Returns whether a transition was taken.
    #[inline(never)]
    unsafe fn pass(&mut self, f: u8, phase: u8) -> bool {
        let b = self.bank;
        let h = self.fh(f);
        let rec = self.bank.state(f, *h);
        let lay = layout(self.bank, self.mem, f);
        let fin = self.mem.add(lay[4] as usize);
        let mut at = rec.block as usize + 2 * rec.transitions as usize;
        for i in 0..rec.actions {
            let head = b.byte(at);
            let (fam, flags, op) = (head & 0xf, head >> 4, b.byte(at + 1));
            if *h.add(2) & GATE != 0 {
                return false;
            }
            let k = self.bank.arity_at(at);
            let done = *fin.add((i >> 3) as usize) & (1 << (i & 7)) != 0;
            let wanted = match phase {
                PH_ENTER => true,
                PH_UPDATE => flags & F_UPDATE != 0,
                PH_FIXED => flags & F_FIXED != 0,
                PH_LATE => flags & F_LATE != 0,
                // OnCollisionEnter2D/OnCollisionStay2D reach only the actions that override them; an everyFrame
                // FloatSubtract or SetVelocity2d must not run a second time in the frame's contact callback.
                _ => listens_to_contacts(fam, op),
            };
            if !done && wanted {
                let mut c = Ctx { t: &mut *(self as *mut Self), f, flags, phase, index: i, ops: at + 2, at: lay };
                trace!(trace::Ev::Action { fsm: f, state: *h, index: i, family: fam, op, phase });
                let r = dispatch(&mut c, fam, op);
                if r & R_FIN != 0 {
                    *fin.add((i >> 3) as usize) |= 1 << (i & 7);
                    trace!(trace::Ev::ActionFinish { fsm: f, state: *h, index: i });
                }
                let ev = (r >> 1) as u8; // R_PREV sits above the byte
                if ev != 0 {
                    trace!(trace::Ev::Event { fsm: f, state: *h, event: ev - 1, cause: trace::Cause::Action(i) });
                }
                if ev != 0 && self.transition(f, ev - 1) {
                    return true;
                }
                if r & R_PREV != 0 && self.jump(f, *h.add(1), NONE8) {
                    return true;
                }
            }
            at += 2 + 2 * k;
        }
        // FINISHED once, when every action of the state has finished.
        if *h.add(2) & FIN_SENT == 0 {
            let na = rec.actions as usize;
            let mut all = true;
            for i in 0..na {
                if *fin.add(i >> 3) & (1 << (i & 7)) == 0 {
                    all = false;
                    break;
                }
            }
            if all {
                *h.add(2) |= FIN_SENT;
                trace!(trace::Ev::Event { fsm: f, state: *h, event: f3::FINISHED, cause: trace::Cause::Finish });
                return self.transition(f, f3::FINISHED);
            }
        }
        false
    }

    /// Deliver every queued event that is due. Iterative: a delivery may queue more.
    #[inline(never)]
    unsafe fn drain(&mut self) {
        let mut guard = 0u8;
        loop {
            let q = self.mem.add(TREE_HEADER);
            let n = *self.mem.add(4) as usize;
            let mut at = n;
            for i in 0..n {
                if q.add(QUEUE_ENTRY * i).add(2).cast::<u16>().read_unaligned() == 0 {
                    at = i;
                    break;
                }
            }
            if at == n || guard == BUDGET {
                return;
            }
            guard += 1;
            let e = q.add(QUEUE_ENTRY * at);
            let (ev, target) = (*e, *e.add(1));
            // Remove it, keeping the order of the rest.
            core::ptr::copy(e.add(QUEUE_ENTRY), e, QUEUE_ENTRY * (n - at - 1));
            *self.mem.add(4) = (n - 1) as u8;
            self.budget = BUDGET;
            for g in 0..self.bank.fsm_count() {
                if ((target == NONE8 && self.bank.handles(g, ev)) || target == g) && *self.fh(g).add(2) & (DEAD | GATE) == 0 {
                    trace!(trace::Ev::Event { fsm: g, state: *self.fh(g), event: ev, cause: trace::Cause::Queue });
                    if self.transition(g, ev) {
                        self.enter(g);
                    }
                }
            }
        }
    }

    /// Age the queue by one simulation tick: entries not yet due count down.
    #[inline(never)]
    unsafe fn age(&mut self) {
        let q = self.mem.add(TREE_HEADER);
        for i in 0..*self.mem.add(4) as usize {
            let d = q.add(QUEUE_ENTRY * i).add(2).cast::<u16>();
            let v = d.read_unaligned();
            if v > 1 {
                d.write_unaligned(v - 1);
            } else if v == 1 {
                d.write_unaligned(0);
            }
        }
    }

    /// Run one phase over every FSM of the tree, in bank order. Entering a start state is part of
    /// the first step. Update steps also age and deliver the delayed events.
    #[inline(never)]
    pub fn step(&mut self, phase: u8) {
        unsafe {
            if phase == PH_UPDATE {
                self.age();
                self.drain();
            }
            for f in 0..self.bank.fsm_count() {
                if *self.fh(f).add(2) & (DEAD | GATE) != 0 {
                    continue;
                }
                self.budget = BUDGET;
                self.enter(f);
                if phase != PH_ENTER && self.pass(f, phase) {
                    self.enter(f);
                }
                self.drain();
            }
        }
    }

    /// Hand FSM `f` an event from outside the tree (a message, a feed). Its transition and enter
    /// pass run now.
    #[inline(never)]
    pub fn event(&mut self, f: u8, event: u8) {
        unsafe {
            if *self.fh(f).add(2) & (DEAD | GATE) != 0 {
                return;
            }
            self.budget = BUDGET;
            trace!(trace::Ev::Event { fsm: f, state: *self.fh(f), event, cause: trace::Cause::External });
            if self.transition(f, event) {
                self.enter(f);
            }
            self.drain();
        }
    }
}

// ---- family dispatch ------------------------------------------------------------------

/// The actions with a collision callback (family 5 CheckCollisionSide and its Enter twin, family 2 Collision2dEvent):
/// the only ones a contact phase runs.
#[inline(always)]
fn listens_to_contacts(family: u8, op: u8) -> bool {
    use hk_format::fsm3::ops::{ai, events};
    (family == 5 && (op == ai::CHECK_COLLISION_SIDE || op == ai::CHECK_COLLISION_SIDE_ENTER))
        || (family == 2 && op == events::COLLISION2D_EVENT)
}

/// `ops` as a bit set of two words, for the kernel's one test per action of a split family (fsm3_aim.rs, fsm3_steer.rs);
/// every op number is below 64.
pub const fn op_bits(ops: &[u8]) -> [u32; 2] {
    let mut out = [0u32; 2];
    let mut k = 0;
    while k < ops.len() {
        assert!(ops[k] < 64);
        out[(ops[k] >> 5) as usize] |= 1 << (ops[k] & 31);
        k += 1;
    }
    out
}

/// Whether `op` is in a set `op_bits` made.
#[inline(always)]
pub fn op_in(set: [u32; 2], op: u8) -> bool {
    let word = if op < 32 { set[0] } else { set[1] };
    op < 64 && (word >> (op & 31)) & 1 != 0
}

/// A family whose module code is not written yet refuses its actions: the cook never emits one.
#[inline(never)]
pub fn refuse(_c: &mut Ctx<'_, '_>, _op: u8) -> u16 {
    R_CONT
}

#[inline(never)]
fn dispatch(c: &mut Ctx<'_, '_>, family: u8, op: u8) -> u16 {
    use crate::{
        fsm3_ai, fsm3_animation, fsm3_audio, fsm3_events, fsm3_flow, fsm3_fx, fsm3_math, fsm3_object,
        fsm3_collider, fsm3_combat, fsm3_playerdata, fsm3_raycast, fsm3_timers, fsm3_transform,
    };
    // A boss tree runs the boss tier's handlers, which act on its scene objects (fsm3_world.rs).
    #[cfg(feature = "boss")]
    if c.t.bank.boss() {
        return crate::fsm3b::entry(c, family, op);
    }
    match family {
        0 => fsm3_flow::entry(c, op),
        1 => fsm3_math::entry(c, op),
        2 => fsm3_events::entry(c, op),
        3 => fsm3_timers::entry(c, op),
        // The aiming and the steering actions are modules of their own (fsm3_aim.rs, fsm3_steer.rs), carried only where
        // a tree uses one of them.
        4 if crate::fsm3_aim::holds(4, op) => crate::fsm3_aim::transform(c, op),
        4 if crate::fsm3_steer::holds(4, op) => crate::fsm3_steer::transform(c, op),
        4 => fsm3_transform::entry(c, op),
        5 if crate::fsm3_aim::holds(5, op) => crate::fsm3_aim::ai(c, op),
        5 if crate::fsm3_steer::holds(5, op) => crate::fsm3_steer::ai(c, op),
        5 => fsm3_ai::entry(c, op),
        6 => fsm3_raycast::entry(c, op),
        7 => fsm3_animation::entry(c, op),
        8 => fsm3_object::entry(c, op),
        9 => fsm3_audio::entry(c, op),
        10 => fsm3_fx::entry(c, op),
        11 => fsm3_collider::entry(c, op),
        12 => fsm3_combat::entry(c, op),
        13 => fsm3_playerdata::entry(c, op),
        _ => refuse(c, op),
    }
}

// ---- operand API (what handlers import) ---------------------------------------------------

impl<'t, 'a> Ctx<'t, 'a> {
    #[inline(always)]
    unsafe fn reg(&self, k: usize) -> *mut u8 {
        self.t.mem.add(self.at[k] as usize)
    }
    #[inline(always)]
    fn bit_at(&self, p: u16) -> bool {
        unsafe { *self.reg(2).add((p >> 3) as usize) & (1 << (p & 7)) != 0 }
    }
    /// Operand `n` as its raw word.
    #[inline(always)]
    pub fn word(&self, n: u8) -> u16 {
        self.t.bank.word(self.ops + 2 * n as usize)
    }

    /// Operand word `w` as a value. `q16` selects the INLINE reading: a Q16.16 literal or a plain integer.
    #[inline(never)]
    pub fn value_of(&self, w: u16, q16: bool) -> i32 {
        let (tag, p) = f3::split(w);
        unsafe {
            match tag {
                f3::T_CELL => self.reg(0).cast::<i32>().add(p as usize).read_unaligned(),
                f3::T_INLINE => {
                    let v = f3::inline_value(p);
                    if q16 {
                        v << 16
                    } else {
                        v
                    }
                }
                f3::T_CONST => self.t.bank.pool(self.f, p as usize),
                f3::T_BIT => self.bit_at(p) as i32,
                _ => 0,
            }
        }
    }
    /// Operand `n` as a Q16.16 value (`q16`) or an integer.
    #[inline(always)]
    pub fn val(&self, n: u8, q16: bool) -> i32 {
        self.value_of(self.word(n), q16)
    }
    /// Operand `n` as a Q16.16 value.
    #[inline(always)]
    pub fn fixed(&self, n: u8) -> i32 {
        self.val(n, true)
    }
    /// Operand `n` as an integer.
    #[inline(always)]
    pub fn int(&self, n: u8) -> i32 {
        self.val(n, false)
    }
    /// Operands to skip before an action's own parameters: 1 when its owner-default parameter was
    /// cooked as an explicit object operand, 0 when it means the owner and the operand was dropped.
    #[inline(always)]
    pub fn skip(&self) -> u8 {
        (self.flags & f3::F_OWNER == 0) as u8
    }
    /// The entity an owner-default parameter names in a boss tree: the FSM's own GameObject, not the boss (handle 0).
    #[cfg(feature = "boss")]
    #[inline(always)]
    pub fn otarget(&self) -> u8 {
        if self.flags & f3::F_OWNER != 0 {
            self.t.bank.owner(self.f)
        } else {
            self.obj(0)
        }
    }
    /// The entity an owner-default parameter names: the GameObject the FSM is attached to (the actor, or the child whose FSM
    /// it is; the cook records each FSM's).
    #[inline(always)]
    pub fn target(&self) -> u8 {
        if self.flags & f3::F_OWNER != 0 {
            self.t.bank.owner(self.f)
        } else {
            self.obj(0)
        }
    }
    /// Whether operand `n` names nothing (the original "None" variable, an unset event).
    #[inline(always)]
    pub fn is_none(&self, n: u8) -> bool {
        f3::split(self.word(n)).0 == f3::T_NONE
    }

    /// Store `v` through operand `n` (a cell). A NONE operand discards it, as PlayMaker does.
    #[inline(never)]
    pub fn set(&mut self, n: u8, v: i32) {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_CELL {
            unsafe { self.reg(0).cast::<i32>().add(p as usize).write_unaligned(v) }
        }
    }

    /// Operand `n` as a boolean (a bit, or an INLINE 0/1).
    #[inline(never)]
    pub fn bit(&self, n: u8) -> bool {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_BIT {
            self.bit_at(p)
        } else {
            p != 0
        }
    }
    #[inline(never)]
    pub fn set_bit(&mut self, n: u8, v: bool) {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_BIT {
            unsafe {
                let byte = self.reg(2).add((p >> 3) as usize);
                *byte = (*byte & !(1 << (p & 7))) | ((v as u8) << (p & 7));
            }
        }
    }

    /// Component `k` of a vector operand: a run of cells (a variable) or of constants (a literal). Anything else reads 0.
    #[inline(never)]
    pub fn comp(&self, n: u8, k: u8) -> i32 {
        let (tag, p) = f3::split(self.word(n));
        unsafe {
            match tag {
                f3::T_CELL => self.reg(0).cast::<i32>().add(p as usize + k as usize).read_unaligned(),
                f3::T_CONST => self.t.bank.pool(self.f, p as usize + k as usize),
                _ => 0,
            }
        }
    }
    /// Store `v` as component `k` of a vector variable operand (anything but a variable discards it).
    #[inline(never)]
    pub fn set_comp(&mut self, n: u8, k: u8, v: i32) {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_CELL {
            unsafe { self.reg(0).cast::<i32>().add(p as usize + k as usize).write_unaligned(v) }
        }
    }
    /// Throw switch `sw` (`SW_*`, its value in the next bit) on the actor, when the action's target is the actor: another
    /// object's renderer, collider or body is not modelled on this tier. It always finishes.
    #[inline(never)]
    pub fn switch(&mut self, sw: u8, on: bool) -> u16 {
        if self.target() == f3::ENT_SELF {
            let e = self.env();
            e.switches = e.switches & !(sw << 1) | sw | if on { sw << 1 } else { 0 };
        }
        R_FIN
    }
    /// The world the boss tier's actions act on. A boss bank always runs with one.
    #[cfg(feature = "boss")]
    #[inline(always)]
    pub fn world(&mut self) -> &mut crate::fsm3_world::World {
        let w = self.t.env.world;
        debug_assert!(!w.is_null());
        // SAFETY: the adapter that attached the tree set `env.world` to its own World for the length of the pass.
        unsafe { &mut *w }
    }
    /// The entity the FSM `g` belongs to (its GameObject), as the cook wrote it.
    #[cfg(feature = "boss")]
    #[inline(always)]
    pub fn fsm_owner(&self, g: u8) -> u8 {
        self.t.bank.owner(g)
    }
    /// Operand `n` as an entity handle (NONE8 when unset).
    #[inline(never)]
    pub fn obj(&self, n: u8) -> u8 {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_OBJ {
            unsafe { *self.reg(3).add(p as usize) }
        } else {
            NONE8
        }
    }
    #[inline(never)]
    pub fn set_obj(&mut self, n: u8, handle: u8) {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_OBJ {
            unsafe { *self.reg(3).add(p as usize) = handle }
        }
    }

    /// Operand `n` as an event id (NONE8 when the event is unset).
    #[inline(never)]
    pub fn event(&self, n: u8) -> u8 {
        let (tag, p) = f3::split(self.word(n));
        if tag == f3::T_EVENT {
            p as u8
        } else {
            NONE8
        }
    }

    /// Ask for clip `id` from tick `from`; a later request this step comes after it.
    pub fn play(&mut self, id: u32, from: u16) {
        let e = self.env();
        let n = (e.play_count as usize).min(e.plays.len() - 1);
        e.plays[n] = (id, from);
        if (e.play_count as usize) < e.plays.len() {
            e.play_count += 1;
        }
    }

    /// Read the field after any explicit owner operand. This entry stays resident.
    /// The boss-tier `pd_read_at` lives in an overlay absent from ordinary rooms.
    #[inline(never)]
    pub fn pd_read(&mut self) -> i32 {
        let slot = self.int(self.skip()) as usize;
        let e = self.env();
        if e.pd.is_null() {
            0
        } else {
            // SAFETY: as in the writer, the slot is inside the reserve.
            unsafe { *e.pd.add(slot) }
        }
    }

    /// `pd_read` for a field slot named by operand `n`.
    #[inline(never)]
    pub fn pd_read_at(&mut self, n: u8) -> i32 {
        let slot = self.int(n) as usize;
        let e = self.env();
        if e.pd.is_null() {
            0
        } else {
            // SAFETY: as in the writer, the slot is inside the reserve.
            unsafe { *e.pd.add(slot) }
        }
    }

    /// Operand word `w` (an array element) as a boolean.
    #[inline(never)]
    pub fn bit_of(&self, w: u16) -> bool {
        let (tag, p) = f3::split(w);
        if tag == f3::T_BIT {
            self.bit_at(p)
        } else {
            p != 0
        }
    }

    /// Store `v` through operand word `w` (an array element): a variable takes it, anything else discards it.
    #[inline(never)]
    pub fn set_of(&mut self, w: u16, v: i32) {
        let (tag, p) = f3::split(w);
        if tag == f3::T_CELL {
            unsafe { self.reg(0).cast::<i32>().add(p as usize).write_unaligned(v) }
        }
    }

    /// Operand word `w` (an array element) as an event id.
    #[inline(always)]
    pub fn event_of(&self, w: u16) -> u8 {
        let (tag, p) = f3::split(w);
        if tag == f3::T_EVENT {
            p as u8
        } else {
            NONE8
        }
    }

    /// Scratch bytes at `off` of this FSM, as a 32-bit word, a 16-bit half or a byte (stateful actions
    /// keep their timers here).
    #[inline(never)]
    pub fn scratch32(&self, off: u8) -> i32 {
        unsafe { self.reg(1).add(off as usize).cast::<i32>().read_unaligned() }
    }
    #[inline(never)]
    pub fn set_scratch32(&mut self, off: u8, v: i32) {
        unsafe { self.reg(1).add(off as usize).cast::<i32>().write_unaligned(v) }
    }
    #[inline(never)]
    pub fn scratch16(&self, off: u8) -> i16 {
        unsafe { self.reg(1).add(off as usize).cast::<i16>().read_unaligned() }
    }
    #[inline(never)]
    pub fn set_scratch16(&mut self, off: u8, v: i16) {
        unsafe { self.reg(1).add(off as usize).cast::<i16>().write_unaligned(v) }
    }
    #[inline(never)]
    pub fn scratch8(&self, off: u8) -> u8 {
        unsafe { *self.reg(1).add(off as usize) }
    }
    #[inline(never)]
    pub fn set_scratch8(&mut self, off: u8, v: u8) {
        unsafe { *self.reg(1).add(off as usize) = v }
    }

    /// The next 32-bit pseudo-random value (a Q16.16-friendly LCG, deterministic per tree).
    #[inline(never)]
    pub fn rand(&mut self) -> u32 {
        unsafe {
            let p = self.t.mem.cast::<u32>();
            let x = psx_fx::NrLcg::step(p.read());
            p.write(x);
            x
        }
    }

    /// `ActionHelpers.GetRandomWeightedIndex` over the array whose first element is at byte `weights`: `Random.Range(0, sum
    /// of the weights)`, then the first index whose weight the remainder is below (each weight passed is subtracted). None
    /// when the draw falls through (the original's -1). Shared by SendRandomEvent and AudioPlayRandom, which live in
    /// different family modules.
    #[inline(never)]
    pub fn weighted_index(&mut self, weights: usize, n: usize) -> Option<usize> {
        let mut total = 0i32;
        for i in 0..n {
            total = total.saturating_add(self.value_of(self.array_word(weights, i), true));
        }
        let draw = (self.rand() >> 8) as i32;
        let mut r = psx_math::int32::mul_shr_i32(draw, total, 24);
        for i in 0..n {
            let weight = self.value_of(self.array_word(weights, i), true);
            if r < weight {
                return Some(i);
            }
            r -= weight;
        }
        None
    }

    /// The generator's state, without drawing.
    #[inline(never)]
    pub fn rand_state(&self) -> u32 {
        // SAFETY: the tree header's first word is the generator.
        unsafe { self.t.mem.cast::<u32>().read() }
    }

    /// Queue `event` for delivery: to every FSM of the tree that handles it (`target` = NONE8) or to
    /// one. `delay` ticks; 0 means once the current pass is over.
    #[inline(never)]
    pub fn send(&mut self, event: u8, target: u8, delay: u16) {
        if event == NONE8 {
            return;
        }
        unsafe {
            let n = *self.t.mem.add(4) as usize;
            if n >= self.t.bank.queue_cap() as usize {
                *self.t.mem.add(5) = (*self.t.mem.add(5)).saturating_add(1);
                return;
            }
            let e = self.t.mem.add(TREE_HEADER + QUEUE_ENTRY * n);
            *e = event;
            *e.add(1) = target;
            e.add(2).cast::<u16>().write_unaligned(delay);
            *self.t.mem.add(4) = (n + 1) as u8;
        }
    }

    /// Array operand `n`: its element count and the byte offset of the first element.
    #[inline(never)]
    pub fn array(&self, n: u8) -> (usize, usize) {
        let (_, p) = f3::split(self.word(n));
        self.t.bank.array(self.f, p as usize)
    }
    /// Element `i` of an array whose first element is at byte `first`.
    #[inline(always)]
    pub fn array_word(&self, first: usize, i: usize) -> u16 {
        self.t.bank.word(first + 2 * i)
    }

    pub fn env(&mut self) -> &mut Env {
        self.t.env
    }
}
