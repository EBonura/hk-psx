//! Source Great Door damage stages and session persistence. The transition
//! departure follows two source NextFrame events after an instant blackout.
//! The 2.5 second delay belongs to the destination entry, not this departure.
use hk_format::Room;

/// EnterScene follows the destination gate. A Door Control exit (UP, side 5)
/// into left1 starts outside the floor like a rightward side exit. The cook
/// requires a left or door destination for that source. An actual door
/// arrival instead plays Exit Door To Idle in place, even from a side exit.
pub fn walk_in_direction(side: u8, enters_door: bool) -> Option<i32> {
    match (side, enters_door) {
        (1, false) => Some(-1),
        (2 | 5, false) => Some(1),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub struct Params {
    pub stage_hits: [u8; 3],
    pub cooldown: u8,
    pub transition: u16,
    pub entry_delay: u16,
}
#[derive(Clone, Copy)]
pub struct Entry {
    pub spawn: [i32; 2],
    pub region: usize,
    pub settle: u16,
    pub fade_delay: u16,
    pub fade: u16,
    pub lead: u16,
    pub walk: u16,
    pub speed: i32,
}
#[derive(Clone, Copy)]
pub struct Binding {
    pub frames: [u16; 3],
    pub edges: &'static [u16],
}
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../data/great_door.rs"
));
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    FastChips,
    DoorPieces,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Strike {
    pub hit: bool,
    pub opened: bool,
    /// This hit moved the door to a more damaged pose (`Break 1`, `Break 2`),
    /// which the source answers with `AverageShake`; an ordinary `Hit` sends
    /// `EnemyKillShake`.
    pub damage: Option<Damage>,
}
pub struct World {
    hits: u8,
    cooldown: u8,
    wait: u16,
    transitions: u16,
    entry: u16,
    entered: bool,
    entry_scene: u8,
    entry_delay: u16,
    entry_direction: i8,
    entry_vertical: bool,
    /// Entering through the destination's bottom gate, and the drop after the
    /// rise that lasts until the Knight lands.
    from_below: bool,
    dropping: bool,
}
/// HeroController.EnterScene's bottom-gate branch (`<EnterScene>d__487`,
/// GatePosition 3): the Knight is placed 3.0 units above the destination gate
/// (IL 0x04b5), held through the 0.165 s and 0.2 s waits, moved at
/// SPEED_TO_ENTER_SCENE_HOR toward his facing and SPEED_TO_ENTER_SCENE_UP for
/// TIME_TO_ENTER_SCENE_BOT, then released to gravity with that horizontal speed
/// and no input until he lands. Serialized values from the installed
/// HeroController: 6.0, 9.4 and 0.1 s. The gate's alwaysEnterLeft/Right flags
/// force his facing (world::Gate::bottom_entry); otherwise he keeps the facing
/// he left the other room with.
pub const BOTTOM_ENTRY_RAISE: i32 = 3 * 65536;
pub const ENTER_HOR: i32 = 6 * 65536;
const ENTER_UP: i32 = 616038;
const ENTER_BOT_TICKS: u16 = 6;
/// GatePosition.door (`<EnterScene>d__487` IL 0x0b9b): a 0.4 s wait, then `FadeSceneIn` and `Exit Door To Idle`
/// together; control comes back when the clip ends (`GetClipDuration`, DOOR_OUT_TICKS). A side gate's wait
/// before its fade is 0.165 s (`settle`). The camera's own 0.1 s fade delay (`fade_delay`) applies to both.
const DOOR_HOLD: u16 = 24;
#[no_mangle]
pub static mut HK_GREAT_DOOR_HITS: u32 = 0;
#[no_mangle]
pub static mut HK_GREAT_DOOR_STAGE: u32 = 0;
#[no_mangle]
pub static mut HK_GREAT_DOOR_OPENED: u32 = 0;
#[no_mangle]
pub static mut HK_GREAT_DOOR_WAIT: u32 = 0;
#[no_mangle]
pub static mut HK_GREAT_DOOR_ENTRY_WAIT: u32 = 0;
#[no_mangle]
pub static mut HK_GREAT_DOOR_TRANSITIONS: u32 = 0;
/// Hits answered with the source's `Hit` reaction (the nail impact, the camera
/// shake and the door's recoil), one per accepted hit: 13 for a whole door.
#[no_mangle]
pub static mut HK_GREAT_DOOR_FX: u32 = 0;
/// How far, in Q16 world units, and for how many ticks the art moves on a hit:
/// the walls' own 0.1 unit (docs/SECRETS.md), out and back. The recoil rides the
/// hit cooldown (the world state is held to 16 bytes), so it is the cooldown's
/// first `FLINCH_TICKS` ticks.
const FLINCH_TICKS: u8 = 3;
const FLINCH_UNITS: i32 = 6554;
impl World {
    pub const fn new() -> Self {
        Self {
            hits: 0,
            cooldown: 0,
            wait: 0,
            transitions: 0,
            entry: 0,
            entered: false,
            entry_scene: 0,
            entry_delay: 0,
            entry_direction: 1,
            entry_vertical: false,
            from_below: false,
            dropping: false,
        }
    }
    /// Top-entry drop: 0.33 s of ignored input after the Knight reappears with -12 units/s.
    const TOP_WALK: u16 = 20;
    pub fn reset(&mut self) {
        *self = Self::new();
        self.publish();
    }
    pub fn opened(&self) -> bool {
        self.hits >= PARAMS.stage_hits[2]
    }
    pub fn hits(&self) -> u8 {
        self.hits
    }
    /// Tutorial_01 level6:12857 saves only Activated. The local Hits counter
    /// and the cracked poses go away when the scene is loaded again. Keep the
    /// existing card field, using the final hit count to represent an open door.
    fn persistent_hits(hits: u8) -> u8 {
        let last = PARAMS.stage_hits[2];
        if hits >= last { last } else { 0 }
    }
    pub fn saved_hits(&self) -> u8 {
        Self::persistent_hits(self.hits)
    }
    pub fn restore(&mut self, hits: u8) {
        self.hits = Self::persistent_hits(hits);
        self.publish();
    }
    pub fn pending(&self) -> bool {
        self.wait != 0
            || self.entry != 0
            || self.dropping
            || (self.transitions != 0 && !self.entered)
    }
    pub fn blackout(&self) -> bool {
        self.shade() == 255
    }
    pub fn entering(&self) -> bool {
        self.entry != 0 || self.dropping
    }
    /// The bottom entry's drop, which takes the source's horizontal speed.
    pub fn dropping(&self) -> bool {
        self.dropping
    }
    /// A hazard respawn or a gate taken mid-drop ends a bottom entry early.
    pub fn end_drop(&mut self) {
        if self.from_below || self.dropping {
            if self.from_below {
                self.entry = 0;
            }
            self.from_below = false;
            self.dropping = false;
            self.publish();
        }
    }
    /// Call after the tick's movement: a bottom entry ends when the Knight lands.
    pub fn landed(&mut self, grounded: bool) {
        if self.dropping && grounded {
            self.dropping = false;
            self.from_below = false;
        }
    }
    /// HeroController.EnterScene timings are scene independent; ENTRY holds the
    /// audited values (spawn/region there belong to the Great Door only).
    fn entry_spec(&self) -> &'static Entry {
        &ENTRY
    }
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn walk_ticks(&self) -> u16 {
        if self.from_below {
            ENTER_BOT_TICKS
        } else if self.entry_direction == 0 {
            // A door arrival ends DOOR_HOLD + DOOR_OUT_TICKS after it begins (settle + lead + walk).
            DOOR_HOLD + crate::DOOR_OUT_TICKS - self.entry_spec().settle - self.entry_spec().lead
        } else if self.entry_vertical {
            Self::TOP_WALK
        } else {
            self.entry_spec().walk
        }
    }
    /// The black wait before `FadeSceneIn`: a door's own, or a side gate's settle.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn hold(&self) -> u16 {
        if self.entry_direction == 0 {
            DOOR_HOLD
        } else {
            self.entry_spec().settle
        }
    }
    fn entry_direction(&self) -> i32 {
        self.entry_direction as i32
    }
    pub fn entry_footsteps(&self) -> bool {
        let e = self.entry_spec();
        !self.entry_vertical && !self.from_below && self.entry != 0 && self.entry <= e.lead + e.walk
    }
    pub fn forced_direction(&self) -> i32 {
        if self.dropping
            || (!self.entry_vertical && self.entry != 0 && self.entry <= self.walk_ticks())
        {
            self.entry_direction()
        } else {
            0
        }
    }
    /// Top entry hides the Knight until the drop starts.
    pub fn hidden(&self) -> bool {
        self.entry_vertical && self.entry > self.walk_ticks()
    }
    pub fn shade(&self) -> u8 {
        if self.wait != 0 || (self.transitions != 0 && !self.entered) {
            return 255;
        }
        if self.entry == 0 {
            return 0;
        }
        let e = self.entry_spec();
        let elapsed = e.settle + self.entry_delay + e.lead + self.walk_ticks() - self.entry;
        let fade_elapsed = elapsed.saturating_sub(self.hold() + e.fade_delay);
        255 - ((fade_elapsed.min(e.fade) as u32 * 255) / e.fade as u32) as u8
    }
    /// Apply after tick(), instead of ordinary input/gravity/collision motion.
    /// Source transition velocity is horizontal and gravity remains disabled.
    pub fn apply_entry(&self, player: &mut hk_sim::Player) -> bool {
        if self.from_below && self.entry != 0 {
            player.grounded = false;
            player.jumping = false;
            // A jump held through the load is not a jump: its release would
            // cut the scripted rise short (hk-sim's jump-release cut).
            player.was_jump = false;
            player.facing = self.entry_direction();
            if self.entry > self.walk_ticks() {
                player.vy = 0;
                return true;
            }
            // The rise is a set velocity with gravity off, which the source
            // lets Box2D move; the hole it rises through is open, so the
            // position is stepped directly as the horizontal entry's is.
            player.x += self.entry_direction() * (ENTER_HOR / 60);
            player.y += ENTER_UP / 60;
            player.vy = ENTER_UP;
            return true;
        }
        if self.entry == 0 {
            return false;
        }
        if self.entry_vertical {
            // Hidden with gravity off, then the drop (velocity set once by the
            // caller) runs ordinary physics while input stays ignored.
            if !self.hidden() {
                return false;
            }
            player.vy = 0;
            player.grounded = false;
            player.jumping = false;
            return true;
        }
        if self.entry_direction == 0 {
            self.door_pose(player);
            return true;
        }
        let dir = self.forced_direction();
        player.x += dir * (self.entry_spec().speed / 60);
        player.vy = 0;
        player.grounded = true;
        player.facing = self.entry_direction();
        player.jumping = false;
        player.jump_tick = 0;
        player.land_tick = 0;
        let animation = u16::from(dir != 0);
        if player.animation != animation {
            player.animation = animation;
            player.animation_tick = 0;
        } else {
            player.animation_tick = player.animation_tick.wrapping_add(1);
        }
        true
    }
    /// GatePosition.door: he stands at the door, `Exit Door To Idle` from the end of DOOR_HOLD, no input.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    fn door_pose(&self, player: &mut hk_sim::Player) {
        let e = self.entry_spec();
        let elapsed = e.settle + e.lead + self.walk_ticks() - self.entry;
        player.vy = 0;
        player.grounded = true;
        player.jumping = false;
        player.animation = crate::DOOR_CLIP_BASE as u16 + 1;
        player.animation_tick = u32::from(elapsed.saturating_sub(DOOR_HOLD));
    }
    /// Call only after the successful Great Door destination spawn. Repeated
    /// scene activations must not restart this session's one entry delay.
    pub fn begin_entry(&mut self, scene: usize) {
        if scene == TARGET_SCENE && self.transitions == 1 && !self.entered {
            self.entered = true;
            self.start_entry(scene, PARAMS.entry_delay, 1, false);
        }
    }
    /// Every side gate uses the same source entry sequence (settle, fade,
    /// lead, forced walk at RUN_SPEED) without the first Great Door opening's
    /// additional destination delay. `direction` is the walk-in direction.
    pub fn begin_gate_entry(&mut self, scene: usize, direction: i32) {
        self.start_entry(scene, 0, direction, false);
    }
    /// Entering at a door (HeroController `<EnterScene>d__487`, GatePosition.door): DOOR_HOLD black, then the
    /// fade and `Exit Door To Idle` where he stands, control back when it ends. Direction 0 marks it.
    pub fn begin_door_entry(&mut self, scene: usize) {
        self.start_entry(scene, 0, 0, false);
    }
    /// Top entry: hidden with gravity off for the settle and lead waits, then
    /// the -12 units/s drop with input ignored for 0.33 s.
    #[allow(dead_code)]
    pub fn begin_top_entry(&mut self, scene: usize) {
        self.start_entry(scene, 0, 1, true);
    }
    /// Leaving through a top gate enters the destination through its bottom
    /// one: see `BOTTOM_ENTRY_RAISE`. The caller has already raised the spawn.
    pub fn begin_bottom_entry(&mut self, scene: usize, facing: i32) {
        self.start_entry(scene, 0, facing, false);
        self.from_below = true;
        let e = self.entry_spec();
        self.entry = e.settle + e.lead + ENTER_BOT_TICKS;
        self.publish();
    }
    /// A gate load that ran behind an already black screen counts toward the entry's
    /// blackout hold (settle plus the fade delay): the source starts that wait once
    /// the scene is active, so it runs while the rest of the load finishes. Credits
    /// at most the hold still to run, so a load shorter than the hold leaves the
    /// rest of it, and a longer one adds nothing on top. Only the black stretch is
    /// credited: the lead and the walk-in keep their full length.
    pub fn credit_hold(&mut self, ticks: u16) {
        // Study builds can switch the overlap off (HK_NO_LEAD_OVERLAP) to measure it.
        if option_env!("HK_NO_LEAD_OVERLAP").is_some() || self.entry == 0 || self.dropping || self.entry_delay != 0 {
            return;
        }
        let e = self.entry_spec();
        let total = e.settle + e.lead + self.walk_ticks();
        let elapsed = total.saturating_sub(self.entry);
        // Whole 5-tick steps (6 vblanks): the simulation's 50 Hz phase against the 60 Hz
        // polls repeats every 5 ticks, so a recorded input tape stays in phase with the
        // entry timeline after a credited hold.
        let ticks = ticks - ticks % 5;
        let credit = ticks.min((self.hold() + e.fade_delay).saturating_sub(elapsed) / 5 * 5);
        self.entry -= credit;
        self.publish();
    }
    /// The drop begins on the tick the Knight reappears.
    pub fn drop_starts(&self) -> bool {
        self.entry_vertical && self.entry == self.walk_ticks()
    }
    fn start_entry(&mut self, scene: usize, delay: u16, direction: i32, vertical: bool) {
        assert!(scene <= u8::MAX as usize);
        self.from_below = false;
        self.dropping = false;
        self.entry_scene = scene as u8;
        self.entry_delay = delay;
        self.entry_direction = direction.signum().max(-1) as i8;
        self.entry_vertical = vertical;
        let e = self.entry_spec();
        self.entry = e.settle + delay + e.lead + self.walk_ticks();
        self.publish();
    }
    fn stage(&self) -> usize {
        if self.hits >= PARAMS.stage_hits[1] {
            2
        } else if self.hits >= PARAMS.stage_hits[0] {
            1
        } else {
            0
        }
    }
    fn publish(&self) {
        unsafe {
            HK_GREAT_DOOR_HITS = self.hits as u32;
            HK_GREAT_DOOR_STAGE = self.stage() as u32;
            HK_GREAT_DOOR_OPENED = u32::from(self.opened());
            HK_GREAT_DOOR_WAIT = self.wait as u32;
            HK_GREAT_DOOR_TRANSITIONS = self.transitions as u32;
            HK_GREAT_DOOR_ENTRY_WAIT = self.entry as u32;
        }
    }
    pub fn tick(&mut self, scene: usize) -> bool {
        if self.entry != 0 {
            if scene == self.entry_scene as usize {
                self.entry -= 1;
            }
            if self.entry == 0 && self.from_below {
                self.dropping = true;
            }
            self.publish();
            return false;
        }
        if scene != 0 {
            return false;
        }
        self.cooldown = self.cooldown.saturating_sub(1);
        let due = self.wait == 1;
        self.wait = self.wait.saturating_sub(1);
        if due {
            self.transitions = self.transitions.saturating_add(1);
        }
        self.publish();
        due
    }
    pub fn strike(&mut self, scene: usize, polygon: &[[i32; 2]]) -> Strike {
        if scene != 0
            || self.opened()
            || self.cooldown != 0
            || !hk_sim::polygon_hits_box(polygon, BOUNDS)
        {
            return Strike::default();
        }
        let before = self.stage();
        self.hits += 1;
        self.cooldown = PARAMS.cooldown;
        let opened = self.opened();
        if opened {
            self.wait = PARAMS.transition;
        }
        unsafe {
            HK_GREAT_DOOR_FX = HK_GREAT_DOOR_FX.saturating_add(1);
        }
        self.publish();
        Strike {
            hit: true,
            opened,
            damage: match (before, self.stage(), opened) {
                (0, 1, false) => Some(Damage::FastChips),
                (1, 2, false) => Some(Damage::DoorPieces),
                _ => None,
            },
        }
    }
    /// The door art's horizontal offset: it recoils away from the Knight for
    /// half the flinch and returns for the rest.
    pub fn flinch_x(&self, away: i32) -> i32 {
        if self.cooldown > PARAMS.cooldown.saturating_sub(FLINCH_TICKS) {
            FLINCH_UNITS * away
        } else {
            0
        }
    }
    pub fn frame(&self, region: usize, camera: (i32, i32)) -> Option<usize> {
        if self.opened() {
            return None;
        }
        let binding = binding(region)?;
        // Conservative world bounds for all three source sprite poses.
        if (camera.0 - POSITION[0]).abs() > 20 * 65536
            || (camera.1 - POSITION[1]).abs() > 18 * 65536
        {
            return None;
        }
        Some(binding.frames[self.stage()] as usize)
    }
}
/// Door frames and owned edges of a catalogue slot; slots are sorted.
fn binding(region: usize) -> Option<&'static Binding> {
    REGIONS
        .binary_search_by_key(&(region as u16), |(slot, _)| *slot)
        .ok()
        .map(|i| &REGIONS[i].1)
}
/// The door's exclusions and its draw are the `great_door` room module (host/code_modules.py), carried
/// by Tutorial_01, the one scene with door views; the door's state (`World`: hits, opened, the entry
/// walk) stays resident, as it outlives the scene and rides the save.
#[inline(always)]
fn here() -> bool {
    crate::modules::loaded(crate::modules::GREAT_DOOR)
}
#[inline(always)]
pub fn apply(world: &World, state: &mut crate::world::State, region: usize) {
    if world.opened() && here() {
        apply_here(state, region)
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn apply_here(state: &mut crate::world::State, region: usize) {
    {
        if let Some(binding) = binding(region) {
            state.append_script_edges(binding.edges);
        }
    }
}
/// One door pose, drawn as the rectangle of animation slots it was cooked into,
/// each tile covering its own share of the pose's world box.
#[inline(always)]
pub fn draw(room: &Room, frame: usize, camera: (i32, i32), dx: i32) -> u32 {
    if here() {
        draw_here(room, frame, camera, dx)
    } else {
        0
    }
}
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn draw_here(room: &Room, frame: usize, camera: (i32, i32), dx: i32) -> u32 {
    let (_, cols, rows) = room.frame_grid(frame);
    for tile in 0..cols * rows {
        let (texture, b) = room.frame_tile(frame, tile);
        let coords = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
        let mut vertices = [(0i16, 0i16); 4];
        for (k, (x, y)) in coords.iter().enumerate() {
            vertices[k] = (
                (160 + ((((POSITION[0] + dx + x - camera.0) >> 8) * SCALE) >> 20)) as i16,
                (120 - ((((POSITION[1] + y - camera.1) >> 8) * SCALE) >> 20)) as i16,
            );
        }
        crate::render::texture(texture, vertices, (128, 128, 128));
    }
    (cols * rows) as u32
}

/// Route telemetry for the gate arrivals (`probe`): entries that ended, and the largest drop, in
/// Q16 units, the Knight fell from where his walk-in ended to the ground. A Knight set down on the
/// ground (HeroController.EnterScene's FindGroundPointY) falls by the 0.01 of its lift or not at all.
#[no_mangle]
pub static mut HK_GATE_ENTRIES: u32 = 0;
#[no_mangle]
pub static mut HK_GATE_ENTRY_DROP_MAX: u32 = 0;
/// One tick after the Knight's movement: `entering` is `World::entering`.
pub fn probe(entering: bool, grounded: bool, y: i32, jumping: bool) {
    const NONE: i32 = i32::MIN;
    static mut WAS: bool = false;
    static mut FROM: i32 = NONE;
    static mut AIR: bool = false;
    static mut TICKS: u8 = 0;
    unsafe {
        if WAS && !entering {
            FROM = y;
            AIR = false;
            TICKS = 0;
            HK_GATE_ENTRIES = HK_GATE_ENTRIES.wrapping_add(1);
        }
        WAS = entering;
        if FROM == NONE || entering {
            return;
        }
        TICKS = TICKS.saturating_add(1);
        if jumping {
            FROM = NONE;
        } else if !grounded {
            AIR = true;
        } else if AIR {
            let drop = (FROM - y).max(0) as u32;
            HK_GATE_ENTRY_DROP_MAX = HK_GATE_ENTRY_DROP_MAX.max(drop);
            FROM = NONE;
        } else if TICKS >= 3 {
            FROM = NONE;
        }
    }
}
