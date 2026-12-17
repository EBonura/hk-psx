//! Chests and pickups (host/pickups.py).
//!
//! A chest opens to a nail hit with the Knight inside its `Hero Region`,
//! flings its Geo and frees the item it holds. A shiny is taken with UP or DOWN inside
//! its `Inspect Region`; a heart or vessel piece on touch. The `Key Giver`'s
//! City Crest waits for `falseKnightDefeated`; the Egg Sac's Rancid Egg for its corpse's
//! `Burst` this visit (`release`). Opened chests and taken pickups
//! are the source's `PersistentBoolItem`s, kept in the world save as
//! `persist::Kind::Pickup`; the caller records them.
//!
//! The art is in the scene's own actor bank, appended to every view of the
//! scene, so this module links tables only. A view's first pickup frame is
//! `REGIONS`' base; the frame indices below are relative to it.
//!
//! A shiny in reach shows the `INSPECT` prompt marker over it (`prompt`).
//! Ordinary banners (`title_card::show_item`) stay up for 4.2 s. The Journal
//! and Cloak wait for the player to dismiss the get-item message.
//!
//! A chest whose room cannot fit the `Open` frames still uses the same event clock.
//! Its solid body and a fully simulated throw for its item remain absent.
#[cfg(not(test))]
use hk_format::Room;
#[cfg(not(test))]
use crate::dialogue::Approach;
#[cfg(test)]
use crate::npc_state::Approach;

#[derive(Clone, Copy)]
pub struct Chest {
    pub scene: u16,
    pub local: u8,
    pub position: [i32; 2],
    pub closed: u16,
    pub opened: u16,
    pub body: [i32; 4],
    pub reach: [i32; 4],
    /// Small, medium and large coins `Spawn Items` flings.
    pub geo: [u16; 3],
    pub speed: [i32; 2],
    pub angle: [i32; 2],
    /// Projection at its own depth, x4096 (host FOCAL/(z-CAM_Z)).
    pub scale: i32,
    /// The lid's `Open` clip, played once before the opened frame; count 0
    /// in a view without room for it.
    pub open_first: u16,
    pub open_count: u16,
    pub open_fps: u32,
}
/// What a pickup gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grant {
    Charm(u8),
    Trinket(u8),
    CityKey,
    MaskShard,
    VesselFragment,
    RancidEgg,
    /// A PlayerData ability bit (`persist::HAS_*`) the shiny's big-item state sets, and another PlayerData bool it sets
    /// (a `player_data` field id, 0 for none): the Cloak's `Dash` writes `corn_greenpathLeft` too.
    Ability(u8, u8),
    /// The Hunter's Journal: the big-item state `Journal` sets hasJournal.
    Journal,
}
impl Grant {
    pub fn big_item(self) -> bool {
        matches!(self, Self::Ability(..) | Self::Journal)
    }
}
#[derive(Clone, Copy)]
pub struct Pickup {
    /// Loose Rewards / Heart Piece in Crossroads_38. Issued and taken separately.
    pub grub_piece: bool,
    pub scene: u16,
    /// Local id in the scene's save space: the chests first, then these.
    pub local: u8,
    pub position: [i32; 2],
    pub reach: [i32; 4],
    /// Heart and vessel pieces are taken on contact, a shiny on UP or DOWN.
    pub touch: bool,
    pub grant: Grant,
    /// The local id of the chest it waits in, or NO_CHEST.
    pub chest: u8,
    pub after_false_knight: bool,
    /// A Heart Piece `Battle Control` hides until its arena is won
    /// (Crossroads_09's, after Brooding Mawlek).
    pub after_arena: bool,
    /// The Cloak Corpse's shiny: `Cloak Corpse Control` activates it once
    /// `hornet1Defeated`.
    pub after_hornet: bool,
    /// The Hunter's Journal in Fungus1_08: out once metHunter holds (the Hunter's `Spit`, or `Check Journal
    /// Placement` on a later load).
    pub after_hunter: bool,
    pub first: u16,
    pub count: u16,
    /// Frames per second, x256.
    pub fps: u32,
    pub scale: i32,
    /// `Fling On Start`: where the opened chest throws it from.
    pub fling: Option<[i32; 2]>,
    /// The message line; empty for heart and vessel pieces.
    pub name: &'static str,
    /// The enemy (its source id) whose corpse frees this shiny on `Burst` (the Egg Sac's Rancid Egg), 0 for
    /// none: it waits until `release` names that enemy this scene visit.
    pub released_by: u32,
}
pub const NO_CHEST: u8 = u8::MAX;
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/pickups.rs"));

pub const MAX_CHESTS: usize = 2;
pub const MAX_PICKUPS: usize = 4;
#[derive(Clone, Copy)]
struct ChestState {
    index: u16,
    open: bool,
    age: u16,
}
// Chest Control in levels 6, 46, 142 and 155. Open is four frames at 12 Hz.
// Its trigger on frame 1 spawns the contents. Completion activates the tink.
const CHEST_SPAWN: u16 = 5;
const CHEST_OPENED: u16 = 20;
impl ChestState {
    fn fully_open(&self) -> bool {
        self.open && self.age >= CHEST_OPENED
    }
}
/// The throw out of a chest, in 60 Hz ticks, and how high it arcs.
const FLING_TICKS: u32 = 30;
const FLING_ARC: i32 = 3 * 65536;
/// `Shiny Control`: `Hero Down` waits 0.75 s, `Flash` 1.0 s, then `Hero Up`
/// plays Collect Normal 3 to its end.
const KNEEL_DOWN: u16 = 45;
const KNEEL_FLASH: u16 = 60;
const FLASH_END: u16 = KNEEL_DOWN + KNEEL_FLASH;
#[derive(Clone, Copy)]
struct Kneel {
    slot: u8,
    big_item: bool,
    ticks: u16,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    Waiting,
    Ready,
    Taken,
}
#[derive(Clone, Copy)]
struct PickupState {
    index: u16,
    phase: Held,
    ticks: u32,
}

#[no_mangle]
pub static mut HK_CHESTS_OPENED: u32 = 0;
#[no_mangle]
pub static mut HK_PICKUPS_TAKEN: u32 = 0;
/// Corpse shinies freed (`release` naming an enemy a pickup waits on), for routes.
#[no_mangle]
pub static mut HK_EGG_RELEASED: u32 = 0;
/// The enemy whose held corpse reached its `Burst` this scene visit (0 none): see `Pickup::released_by`.
static mut RELEASED: u32 = 0;
/// A held corpse (game/src/enemies.rs) reached its `Burst`: the shiny it holds, if any pickup waits on
/// `source`, comes out.
pub fn release(source: u32) {
    if PICKUPS.iter().any(|p| p.released_by == source) {
        unsafe {
            RELEASED = source;
            HK_EGG_RELEASED = HK_EGG_RELEASED.wrapping_add(1);
        }
    }
}
/// A shiny the Knight stands at and can inspect: the world point of its prompt marker
/// (`INSPECT`, as the original's `Arrow Prompt` over the `Shiny Item`'s `Prompt Marker`).
static mut PROMPT: Option<[i32; 2]> = None;
/// Where the marker sits above the shiny: 3 units.
const PROMPT_RISE: i32 = 3 * 65536;
/// The prompt marker's point while a shiny can be inspected (see `collect_pad`).
pub fn prompt() -> Option<[i32; 2]> {
    unsafe { PROMPT }
}

pub struct World {
    scene: usize,
    chests: [Option<ChestState>; MAX_CHESTS],
    pickups: [Option<PickupState>; MAX_PICKUPS],
    inspect_held: u8,
    kneel: Option<Kneel>,
    pub(crate) approach: Option<Approach>,
    /// `hornet1Defeated`, set by the caller each tick before `collect_pad`.
    pub hornet_defeated: bool,
    /// `metHunter`, set the same way.
    pub hunter_met: bool,
    grub_get: u8,
    grub_inside: bool,
    grub_given_here: bool,
    /// Position of level68:104 and whether In Air has reached Land.
    grubsong: Option<([i32; 2], bool)>,
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
fn polygon_hits_box(polygon: &[[i32; 2]], b: [i32; 4]) -> bool {
    let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
    for p in polygon {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    overlap([lo[0], lo[1], hi[0], hi[1]], b)
}
impl World {
    pub const fn new() -> Self {
        Self {
            scene: usize::MAX,
            chests: [None; MAX_CHESTS],
            pickups: [None; MAX_PICKUPS],
            inspect_held: 0,
            kneel: None,
            approach: None,
            hornet_defeated: false,
            hunter_met: false,
            grub_get: 0,
            grub_inside: false,
            grub_given_here: false,
            grubsong: None,
        }
    }
    /// A scene entered: chests shut and pickups waiting, except what the save
    /// says was opened or taken (`taken(local)`).
    #[inline(never)]
    pub fn enter_scene(&mut self, scene: usize, taken: &dyn Fn(usize) -> bool) {
        if self.scene == scene {
            return;
        }
        *self = Self {
            scene,
            ..Self::new()
        };
        // A corpse frees its shiny on this visit only: on a reload the enemy stays dead (its PersistentBoolItem)
        // and leaves no corpse.
        unsafe { RELEASED = 0 };
        // Tables are sorted by scene; the cook refuses more than fit.
        let (mut c, mut p) = (0, 0);
        for i in 0..CHESTS.len() {
            if usize::from(CHESTS[i].scene) == scene && c < MAX_CHESTS {
                let open = taken(usize::from(CHESTS[i].local));
                self.chests[c] = Some(ChestState {
                    index: i as u16,
                    open,
                    age: if open { u16::MAX } else { 0 },
                });
                c += 1;
            }
        }
        for i in 0..PICKUPS.len() {
            if usize::from(PICKUPS[i].scene) == scene && p < MAX_PICKUPS {
                let phase = if taken(usize::from(PICKUPS[i].local)) {
                    Held::Taken
                } else if PICKUPS[i].chest != NO_CHEST && taken(usize::from(PICKUPS[i].chest)) {
                    // Activated restores the untaken child without repeating Spawn Items' Geo.
                    Held::Ready
                } else {
                    Held::Waiting
                };
                self.pickups[p] = Some(PickupState {
                    index: i as u16,
                    phase,
                    ticks: 0,
                });
                p += 1;
            }
        }
    }
    /// The scene starts over on the next `enter_scene`, even the same one.
    pub fn leave(&mut self) {
        self.scene = usize::MAX;
    }
    /// `Chest Control`'s `Range?`: the nail's polygon on a shut chest with the
    /// Knight in `Hero Region`. Returns the chest it opened.
    #[inline(never)]
    pub fn strike(&mut self, polygon: &[[i32; 2]], body: [i32; 4]) -> Option<&'static Chest> {
        if polygon.len() < 3 {
            return None;
        }
        for c in self.chests.iter_mut().flatten() {
            let spec = &CHESTS[c.index as usize];
            if !polygon_hits_box(polygon, spec.body) {
                continue;
            }
            // An opened chest whose lid has finished: its `Opened` child, active from `Chest
            // Control`'s `Opened` state, carries a TinkEffect. The chest's own box stands in for
            // `Opened`'s (as wide, 0.31 units taller at the top).
            if c.fully_open() {
                crate::scene_sfx::tink();
            }
            if !c.open && overlap(spec.reach, body) {
                c.open = true;
                c.age = 0;
                #[cfg(not(test))]
                unsafe {
                    HK_CHESTS_OPENED = HK_CHESTS_OPENED.wrapping_add(1);
                }
                return Some(spec);
            }
        }
        None
    }
    /// Simulation time only. Both pause and Open's FreezeMoment stop the lid.
    pub fn tick_chests(&mut self, mut spawn: impl FnMut(&'static Chest)) {
        if self.chests[0].is_none() {
            return;
        }
        for p in self.pickups.iter_mut().flatten() {
            if p.phase == Held::Ready && PICKUPS[p.index as usize].chest != NO_CHEST {
                p.ticks = p.ticks.wrapping_add(1);
            }
        }
        for c in self.chests.iter_mut().flatten() {
            if !c.open || c.fully_open() {
                continue;
            }
            c.age += 1;
            if c.age == CHEST_SPAWN {
                let chest = &CHESTS[c.index as usize];
                spawn(chest);
                for p in self.pickups.iter_mut().flatten() {
                    if p.phase == Held::Waiting && PICKUPS[p.index as usize].chest == chest.local {
                        p.phase = Held::Ready;
                        p.ticks = 0;
                    }
                }
            }
        }
    }
    #[cfg(test)]
    pub fn collect(
        &mut self,
        body: [i32; 4],
        up: bool,
        false_knight_defeated: bool,
        arena_won: bool,
        taken: impl FnMut(&'static Pickup),
    ) {
        self.collect_pad(body, true, up, false, false_knight_defeated, arena_won, taken)
    }
    /// The two inspect templates (sharedassets6:1069 and sharedassets100:16)
    /// listen for fresh UP or DOWN before CanInspect. Sample both while paused
    /// or otherwise blocked so holding a direction never queues a collection.
    pub fn sample_inspect(&mut self, up: bool, down: bool) -> bool {
        let held = u8::from(up) | (u8::from(down) << 1);
        let pressed = held & !self.inspect_held;
        self.inspect_held = held;
        pressed != 0
    }
    /// level68:381 Heart Container Control. Count from activation, not scene entry.
    /// A taken piece stays gone. Leaving before collection reactivates it via
    /// Reward 5's persistent Activated state (grubRewards >= 5).
    pub fn grub_piece_tick(&mut self, issued: bool, blocked: bool, body: [i32; 4]) -> Option<&'static Pickup> {
        if !issued {
            // King Control pays after this step. On a later visit the
            // persistent reward is already issued on the first step.
            self.grub_given_here = true;
            return None;
        }
        let p = self.pickups.iter_mut().flatten().find(|p| PICKUPS[p.index as usize].grub_piece)?;
        let spec = &PICKUPS[p.index as usize];
        if self.grub_get != 0 {
            self.grub_get -= 1;
            if self.grub_get == 0 {
                unsafe { HK_PICKUPS_TAKEN = HK_PICKUPS_TAKEN.wrapping_add(1); }
                return Some(spec);
            }
            return None;
        }
        if p.phase == Held::Taken {
            return None;
        }
        // Pause, Appear Cloud (1 s + 1.5 s), Trail (12 units/s), Appear
        // and Appear Pause. The sprite is visible for the last half second.
        // Reward 5 Give sets Appear Source to level68:677. Activated only
        // re-enables the piece, so GetPosition leaves Appear Pos at (0,0,0).
        // At 60 Hz ceil(distance to 381 * 60 / 12) is 93 or 160 ticks.
        let appear = 1 + 60 + 90 + if self.grub_given_here { 93 } else { 160 };
        p.ticks = p.ticks.saturating_add(1);
        if p.ticks >= appear {
            p.phase = Held::Ready;
        }
        // Idle subscribes to Trigger2dEventLayer Enter, not Stay. Remember
        // an overlap already present on the last tick of Appear Pause.
        if p.ticks < appear + 30 {
            return None;
        }
        // The source uses a radius 0.5 CircleCollider2D, not its square bounds.
        // Reject outside the bounds before squaring in Q16 to keep the sum in u32.
        let inside = overlap(spec.reach, body) && {
            let x = (spec.reach[0] + spec.reach[2]) / 2;
            let y = (spec.reach[1] + spec.reach[3]) / 2;
            let dx = x.abs_diff(x.clamp(body[0], body[2]));
            let dy = y.abs_diff(y.clamp(body[1], body[3]));
            dx * dx + dy * dy <= 32768 * 32768
        };
        if p.ticks > appear + 30 && inside && !self.grub_inside && !blocked {
            // Get relinquishes control and hides the sprite. UI actually
            // increments heartPieces after Wait(0.6).
            p.phase = Held::Taken;
            self.grub_get = 36;
        }
        self.grub_inside = inside;
        None
    }
    /// Reward 10 activates the shiny independently of the heart and coins.
    /// The charm's own PD bool and PersistentBoolItem also suppress it on load.
    pub fn grubsong_tick(
        &mut self, issued: bool, owned: bool, fling: impl FnOnce([i32; 2]) -> ([i32; 2], bool),
    ) {
        if !issued || owned {
            self.grubsong = None;
            return;
        }
        for p in self.pickups.iter().flatten() {
            let spec = &PICKUPS[p.index as usize];
            if spec.grant == Grant::Charm(3) && p.phase != Held::Taken {
                self.grubsong = Some(fling(spec.position));
                return;
            }
        }
    }
    /// One tick of pickups. Pass both directions even while inspection is blocked.
    #[inline(never)]
    #[cfg_attr(not(test), optimize(size))]
    pub fn collect_pad(
        &mut self,
        body: [i32; 4],
        can_inspect: bool,
        up: bool,
        down: bool,
        false_knight_defeated: bool,
        arena_won: bool,
        mut taken: impl FnMut(&'static Pickup),
    ) {
        let pressed = self.sample_inspect(up, down);
        let mut kneel = None;
        let mut prompt = None;
        for (slot, p) in self
            .pickups
            .iter_mut()
            .enumerate()
            .filter_map(|(i, p)| p.as_mut().map(|p| (i, p)))
        {
            let spec = &PICKUPS[p.index as usize];
            if spec.grub_piece {
                continue;
            }
            // Shiny Control moves together with its Inspect Region.
            let mut at = spec.position;
            let mut reach = spec.reach;
            let mut inspectable = true;
            if spec.grant == Grant::Charm(3) {
                let Some((pos, ready)) = self.grubsong else { continue };
                for i in 0..4 {
                    reach[i] += pos[i % 2] - at[i % 2];
                }
                at = pos;
                inspectable = ready;
            }
            if spec.chest != NO_CHEST {
                if p.phase == Held::Waiting {
                    continue;
                }
            } else {
                p.ticks = p.ticks.wrapping_add(1);
            }
            if p.phase == Held::Waiting {
                if (!spec.after_false_knight || false_knight_defeated)
                    && (!spec.after_arena || arena_won)
                    && (!spec.after_hornet || self.hornet_defeated)
                    && (!spec.after_hunter || self.hunter_met)
                    && (spec.released_by == 0 || spec.released_by == unsafe { RELEASED })
                {
                    p.phase = Held::Ready;
                    p.ticks = 0;
                }
            }
            // A flung item is taken once it has landed.
            let landed = spec.fling.is_none() || p.ticks >= FLING_TICKS;
            if p.phase == Held::Ready && landed && inspectable && overlap(reach, body) {
                if spec.touch {
                    p.phase = Held::Taken;
                    taken(spec);
                    unsafe {
                        HK_PICKUPS_TAKEN = HK_PICKUPS_TAKEN.wrapping_add(1);
                    }
                } else if self.kneel.is_none() {
                    prompt = Some([at[0], at[1] + PROMPT_RISE]);
                }
                if !spec.touch && can_inspect && pressed && self.kneel.is_none() && kneel.is_none() {
                    // Shiny Control's Big Item? includes the Journal (level137:4374).
                    kneel = Some(Kneel {
                        slot: slot as u8,
                        big_item: spec.grant.big_item(),
                        ticks: 0,
                    });
                }
            }
        }
        if kneel.is_some() {
            self.kneel = kneel;
        }
        unsafe {
            PROMPT = prompt.filter(|_| self.kneel.is_none());
        }
    }
    #[cfg(test)]
    pub fn kneel_tick(&mut self, hurt: bool) -> Option<&'static Pickup> {
        // Kneel-only fixtures already face the item outside the approach interval.
        let index = self.pickups[usize::from(self.kneel?.slot)]?.index;
        self.inspect_tick(PICKUPS[index as usize].position[0] + 32768, -1, hurt, false)
    }
    /// One tick of approach and collection. Death and hazard resets always
    /// interrupt. Normal hits go to the states that listen for HERO DAMAGED.
    #[inline(never)]
    pub fn inspect_tick(&mut self, x: i32, facing: i32, hurt: bool, abort: bool) -> Option<&'static Pickup> {
        let mut k = self.kneel?;
        let p = self.pickups[usize::from(k.slot)].as_mut()?;
        let spec = &PICKUPS[p.index as usize];
        // level132:5138 and level137:4374 listen in Hero Down and Hero Up,
        // but neither Big Get Flash nor Dash / Journal.
        if abort || (hurt && !(k.big_item && (KNEEL_DOWN..=FLASH_END).contains(&k.ticks))) {
            if k.big_item && k.ticks < FLASH_END {
                // Never lose an interrupted, ungranted item.
                p.phase = Held::Ready;
            }
            self.kneel = None;
            self.approach = None;
            return None;
        }
        if k.ticks == 0 {
            // Each inspect region shares the shiny origin. Move To Offset
            // is 0.25 units either side. Use sharedassets6:1069's one-second
            // escape from blocked terrain also for the older Journal template
            // (sharedassets100:16), which otherwise waits for position forever.
            if let Some(walk) = &mut self.approach {
                if !walk.finished_after(x, 60) {
                    return None;
                }
                self.approach = None;
            } else {
                let target = if spec.grant == Grant::Charm(3) {
                    self.grubsong?.0[0]
                } else {
                    spec.position[0]
                };
                self.approach = Approach::start(0, x, facing, target, 1 << 14, 0);
                if self.approach.is_some() {
                    return None;
                }
            }
        }
        // Dash and Journal wait for GET ITEM MSG END. Hold the last
        // Collect Normal 2 pose through the card's Down state.
        if k.big_item && k.ticks == FLASH_END && crate::dialogue::card_modal() {
            return None;
        }
        k.ticks += 1;
        let up =
            (KNEEL_CLIPS[2].0.len() as u32 * 60 * 256).div_ceil(KNEEL_CLIPS[2].1.max(1)) as u16;
        self.kneel = if k.ticks >= FLASH_END + u16::from(k.big_item) + up {
            None
        } else {
            Some(k)
        };
        if k.ticks == KNEEL_DOWN {
            p.phase = Held::Taken;
            // Both the Journal and the Cloak play resources:1337 on entry
            // into Big Get Flash. Item Choice is a full second later.
            if k.big_item {
                crate::scene_sfx::play(crate::scene_sfx::SHINY_ITEM_PICKUP);
            }
        }
        // Big Get Flash hides the shiny but doesn't grant Dash or Journal until
        // Item Choice, one second later.
        let grant_at = if k.big_item { FLASH_END } else { KNEEL_DOWN };
        if k.ticks == grant_at {
            unsafe {
                HK_PICKUPS_TAKEN = HK_PICKUPS_TAKEN.wrapping_add(1);
            }
            return Some(spec);
        }
        None
    }
    /// Whether the pickup owns the Knight, including the scripted approach.
    pub fn kneeling(&self) -> bool {
        self.kneel.is_some() || self.grub_get != 0
    }
    #[cfg(test)]
    pub fn inspecting_cloak(&self) -> bool {
        self.kneel.is_some_and(|k| {
            let index = self.pickups[usize::from(k.slot)].unwrap().index;
            PICKUPS[usize::from(index)].after_hornet
        })
    }
    /// The kneel's frame, relative to the pickup frames: (block first, index).
    fn kneel_pose(&self) -> Option<u16> {
        if self.approach.is_some() {
            return None;
        }
        let k = self.kneel?;
        let &(_, first, held) = KNEELS.iter().find(|r| usize::from(r.0) == self.scene)?;
        if held {
            return Some(first);
        }
        let up_start = FLASH_END + u16::from(k.big_item);
        let (clip, age) = if k.ticks < KNEEL_DOWN {
            (0, k.ticks)
        } else if k.ticks < up_start {
            (1, k.ticks - KNEEL_DOWN)
        } else {
            (2, k.ticks - up_start)
        };
        let (frames, fps) = KNEEL_CLIPS[clip];
        let at = ((u32::from(age) * fps / (60 * 256)) as usize).min(frames.len() - 1);
        Some(first + u16::from(frames[at]))
    }
    /// Every frame to draw now, as (frame relative to the view's base, origin, scale).
    pub fn visible(&self, mut f: impl FnMut(u16, [i32; 2], i32)) {
        for c in self.chests.iter().flatten() {
            let spec = CHESTS[c.index as usize];
            let frame = if !c.open {
                spec.closed
            } else {
                let at = u32::from(c.age) * spec.open_fps / (60 * 256);
                if at < u32::from(spec.open_count) {
                    spec.open_first + at as u16
                } else if spec.open_count == 0 && c.age < CHEST_SPAWN {
                    spec.closed
                } else {
                    spec.opened
                }
            };
            f(frame, spec.position, spec.scale);
        }
        for p in self
            .pickups
            .iter()
            .flatten()
            .filter(|p| p.phase == Held::Ready)
        {
            let spec = PICKUPS[p.index as usize];
            let frame = hk_sim::fixed::mul_div_floor(u32::from(p.ticks), u32::from(spec.fps), (60 * 256)) as u32
                % u32::from(spec.count);
            let mut at = spec.position;
            if spec.grant == Grant::Charm(3) {
                let Some((pos, _)) = self.grubsong else { continue };
                at = pos;
            }
            if let Some(from) = spec.fling.filter(|_| p.ticks < FLING_TICKS) {
                // Out of the chest on a parabola: linear across, an arc up.
                let t = p.ticks as i32;
                let n = FLING_TICKS as i32;
                at = [
                    from[0] + (spec.position[0] - from[0]) / n * t,
                    from[1]
                        + (spec.position[1] - from[1]) / n * t
                        + FLING_ARC / (n * n) * 4 * t * (n - t),
                ];
            }
            f(spec.first + frame as u16, at, spec.scale);
        }
    }
    #[cfg(test)]
    fn phase(&self, n: usize) -> Held {
        self.pickups[n].unwrap().phase
    }
}
/// First pickup frame of a view's room, for the views of scenes that have any.
fn base(region: usize) -> Option<u16> {
    let at = BASES.partition_point(|r| usize::from(r.1) < region);
    BASES
        .get(at)
        .filter(|r| usize::from(r.0) <= region)
        .map(|r| r.2)
}
/// The Knight's body frame while he kneels to a shiny, as an absolute room
/// frame of the view `region`.
#[inline(never)]
pub fn kneel_frame(world: &World, region: usize) -> Option<usize> {
    Some(usize::from(base(region)? + world.kneel_pose()?))
}
/// The cooked draws of the drawn view that this module draws itself.
pub fn view_draws(view: usize) -> &'static [u16] {
    HIDE.iter()
        .find(|h| usize::from(h.0) == view)
        .map_or(&[], |h| h.1)
}
pub const MAX_DRAWS: usize = 4;
#[cfg(not(test))]
/// This frame's pickup frames (absolute room frame, origin), chosen where the
/// working set has room for them; a frame that does not fit is left out.
pub struct Draws {
    list: [(usize, [i32; 2], i32); MAX_DRAWS],
    len: usize,
}
#[cfg(not(test))]
impl World {
    #[inline(never)]
    pub fn append_needed(
        &self,
        room: &Room,
        region: usize,
        needed: &mut [u16],
        len: &mut usize,
    ) -> Draws {
        let mut out = Draws {
            list: [(0, [0; 2], 0); MAX_DRAWS],
            len: 0,
        };
        let Some(base) = base(region) else { return out };
        self.visible(|frame, origin, scale| {
            let frame = usize::from(base + frame);
            let (_, cols, rows) = room.frame_grid(frame);
            if out.len == MAX_DRAWS || *len + cols * rows > needed.len() {
                return;
            }
            crate::render::append_frame_keys(room, frame, needed, len);
            out.list[out.len] = (frame, origin, scale);
            out.len += 1;
        });
        out
    }
}
#[cfg(not(test))]
impl Draws {
    #[inline(never)]
    pub fn draw(&self, room: &Room, camera: (i32, i32)) -> u32 {
        let mut drawn = 0;
        for &(frame, origin, scale) in &self.list[..self.len] {
            drawn += draw_projected(room, frame, origin, scale, [scale, scale], camera);
        }
        drawn
    }
}
/// One room frame drawn at its own depth, as scenery is: `origin` (world Q16) is projected with `scale`
/// (host FOCAL/(z-CAM_Z), x4096) and the frame's box about it with `size` (the same times the object's own
/// scale on x and y; a negative x mirrors it). Shared by the pickups and the Grubfather's grub homes. A
/// frame more than 64 units from the camera is off screen and left out, which also keeps the products in
/// 32 bits.
#[cfg(not(test))]
#[inline(never)]
pub fn draw_projected(room: &Room, frame: usize, origin: [i32; 2], scale: i32, size: [i32; 2], camera: (i32, i32)) -> u32 {
    let dx = (origin[0] - camera.0) >> 8;
    let dy = (origin[1] - camera.1) >> 8;
    if dx.abs() > 16384 || dy.abs() > 16384 {
        return 0;
    }
    let (cx, cy) = (160 + ((dx * scale) >> 20), 120 - ((dy * scale) >> 20));
    let (_, cols, rows) = room.frame_grid(frame);
    for tile in 0..cols * rows {
        let (texture, b) = room.frame_tile(frame, tile);
        let coords = [(b[0], b[3]), (b[2], b[3]), (b[0], b[1]), (b[2], b[1])];
        let mut vertices = [(0i16, 0i16); 4];
        for (k, (x, y)) in coords.iter().enumerate() {
            vertices[k] = (
                (cx + (((x >> 8) * size[0]) >> 20)).clamp(-1024, 1023) as i16,
                (cy - (((y >> 8) * size[1]) >> 20)).clamp(-1024, 1023) as i16,
            );
        }
        crate::render::texture(texture, vertices, (128, 128, 128));
    }
    (cols * rows) as u32
}
#[cfg(not(test))]
pub fn apply(view: usize) {
    for &draw in view_draws(view) {
        crate::render::set_visible(draw as usize, false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const FAR: [i32; 4] = [-500 * 65536, -500 * 65536, -499 * 65536, -499 * 65536];
    #[test]
    fn chest_events_follow_the_source_animation_even_when_lid_art_is_absent() {
        for chest in CHESTS {
            let poly = [
                [chest.body[0], chest.body[1]],
                [chest.body[2], chest.body[1]],
                [chest.body[2], chest.body[3]],
            ];
            let mut w = World::new();
            w.enter_scene(chest.scene as usize, &|_| false);
            assert!(w.strike(&poly, chest.reach).is_some());
            let mut events = 0;
            let item = PICKUPS.iter().find(|p| p.scene == chest.scene && p.chest == chest.local);
            if let Some(item) = item {
                assert!(!item.after_false_knight && !item.after_arena && !item.after_hornet && !item.after_hunter);
                assert_eq!(item.released_by, 0);
            }
            for age in 0u32..=40 {
                if age != 0 {
                    w.collect(FAR, false, true, true, |_| unreachable!());
                    w.tick_chests(|c| {
                        assert_eq!((c.scene, c.local), (chest.scene, chest.local));
                        events += 1;
                    });
                }
                let lid = w.chests.iter().flatten()
                    .find(|c| CHESTS[c.index as usize].local == chest.local).unwrap();
                assert_eq!(lid.fully_open(), age >= 20, "tink at {age}, scene {}", chest.scene);
                if chest.open_count == 0 {
                    let mut drawn = None;
                    w.visible(|f, at, _| if at == chest.position { drawn = Some(f) });
                    assert_eq!(drawn, Some(if age < 5 { chest.closed } else { chest.opened }));
                }
                if let Some(item) = item {
                    for _ in 0..3 {
                        // Input continues while paused. The shiny must stay on the same frame.
                        w.collect(FAR, false, true, true, |_| unreachable!());
                    }
                    let pickup = w.pickups.iter().flatten()
                        .find(|p| PICKUPS[p.index as usize].local == item.local).unwrap();
                    assert_eq!(pickup.phase == Held::Ready, age >= 5, "item at {age}, scene {}", chest.scene);
                    assert_eq!(pickup.ticks, age.saturating_sub(5));
                }
                assert_eq!(events, i32::from(age >= 5), "spawn at {age}, scene {}", chest.scene);
            }
            w.leave();
            w.enter_scene(chest.scene as usize, &|local| local == chest.local as usize);
            if item.is_some() {
                assert!(w.pickups.iter().flatten().any(|p| p.phase == Held::Ready
                    && PICKUPS[p.index as usize].chest == chest.local));
            }
            assert!(w.strike(&poly, chest.reach).is_none());
            for _ in 0..25 {
                w.tick_chests(|_| panic!("an activated chest must not pay twice"));
            }
        }
    }
    #[test]
    fn a_chest_opens_to_a_hit_in_range_and_frees_what_it_holds() {
        let Some(spec) = PICKUPS.iter().find(|p| p.chest != NO_CHEST) else {
            return;
        };
        let chest = *CHESTS
            .iter()
            .find(|c| c.scene == spec.scene && c.local == spec.chest)
            .unwrap();
        let poly = [
            [chest.body[0], chest.body[1]],
            [chest.body[2], chest.body[1]],
            [chest.body[2], chest.body[3]],
        ];
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        let mut got = None;
        w.collect(spec.reach, false, true, true, |p| got = Some(p.grant));
        w.collect(spec.reach, true, true, true, |p| got = Some(p.grant));
        assert!(
            !w.kneeling() && got.is_none(),
            "a shut chest's item cannot be taken"
        );
        assert!(w.strike(&poly, chest.reach).is_some());
        assert!(w.strike(&poly, chest.reach).is_none(), "a chest opens once");
        // The lid's clip, then the item's flight, then UP kneels for it.
        let mut frames = std::vec::Vec::new();
        for _ in 0..120 {
            w.collect(spec.reach, false, true, true, |_| {});
            w.tick_chests(|_| {});
            w.visible(|f, _, _| frames.push(f));
        }
        if chest.open_count > 0 {
            assert!(frames.contains(&chest.open_first), "the lid opens");
        }
        w.collect(spec.reach, true, true, true, |p| got = Some(p.grant));
        assert!(
            w.kneeling() && got.is_none(),
            "UP starts the kneel, it does not take the item yet"
        );
        let mut ticks = 0;
        while w.kneeling() {
            ticks += 1;
            if let Some(p) = w.kneel_tick(false) {
                got = Some(p.grant);
            }
        }
        assert_eq!(got, Some(spec.grant));
        assert!(
            ticks > KNEEL_DOWN + KNEEL_FLASH,
            "the kneel runs through Hero Up"
        );
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|l| {
            l == chest.local as usize || l == spec.local as usize
        });
        let mut frames = std::vec::Vec::new();
        w.visible(|f, _, _| frames.push(f));
        assert_eq!(
            frames,
            [chest.opened],
            "a saved chest is open and its item gone"
        );
    }
    #[test]
    fn the_key_givers_crest_waits_for_the_false_knight_and_a_press() {
        let Some(spec) = PICKUPS.iter().find(|p| p.after_false_knight) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        for _ in 0..3 {
            w.collect(spec.reach, true, false, true, |_| {});
            w.collect(spec.reach, false, false, true, |_| {});
        }
        assert!(!w.kneeling(), "nothing before falseKnightDefeated");
        w.collect(spec.reach, true, false, true, |_| {});
        w.collect(spec.reach, true, true, true, |_| {});
        assert!(
            !w.kneeling(),
            "UP held from before it appeared is not a press"
        );
        w.collect(spec.reach, false, true, true, |_| {});
        w.collect(spec.reach, true, true, true, |_| {});
        assert!(w.kneeling());
        // A hit during Hero Down gives the crest back.
        assert!(w.kneel_tick(true).is_none());
        assert_eq!(w.phase(0), Held::Ready);
        w.collect(spec.reach, false, true, true, |_| {});
        w.collect(spec.reach, true, true, true, |_| {});
        let mut got = std::vec::Vec::new();
        while w.kneeling() {
            if let Some(p) = w.kneel_tick(false) {
                got.push(p.grant);
            }
        }
        assert_eq!(got, [Grant::CityKey]);
        assert_eq!(w.phase(0), Held::Taken);
    }
    #[test]
    fn the_mothwing_cloak_waits_for_hornet_and_grants_the_dash_bit() {
        let Some(spec) = PICKUPS.iter().find(|p| p.after_hornet) else {
            return;
        };
        // persist::HAS_DASH, the bit `Shiny Control`'s Dash state's hasDash write is kept in.
        // `Dash` also writes `corn_greenpathLeft`.
        assert_eq!(spec.grant, Grant::Ability(2, 82)); // 82: player_data.rs CORN_GREENPATH_LEFT
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        for _ in 0..3 {
            w.hornet_defeated = false;
            w.collect(spec.reach, true, true, true, |_| {});
            w.collect(spec.reach, false, true, true, |_| {});
        }
        assert!(!w.kneeling(), "nothing before hornet1Defeated");
        w.hornet_defeated = true;
        w.collect(spec.reach, false, true, true, |_| {});
        w.collect(spec.reach, true, true, true, |_| {});
        assert!(w.kneeling());
        let mut got = std::vec::Vec::new();
        while w.kneeling() {
            if let Some(p) = w.kneel_tick(false) {
                got.push(p.grant);
            }
        }
        assert_eq!(got, [spec.grant]);
    }
    #[test]
    fn the_arena_piece_waits_for_the_arena() {
        let Some(spec) = PICKUPS.iter().find(|p| p.after_arena) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        let mut got = None;
        w.collect(spec.reach, false, false, false, |p| got = Some(p.grant));
        assert_eq!(got, None, "hidden until Battle Control's End Wait");
        w.collect(spec.reach, false, false, true, |p| got = Some(p.grant));
        assert_eq!(got, Some(Grant::MaskShard));
    }
    #[test]
    fn a_corpse_shiny_waits_for_its_burst_this_visit() {
        let Some(spec) = PICKUPS.iter().find(|p| p.released_by != 0) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        // Another enemy's corpse frees nothing.
        release(spec.released_by.wrapping_add(1));
        for _ in 0..3 {
            w.collect(spec.reach, true, true, true, |_| {});
            w.collect(spec.reach, false, true, true, |_| {});
        }
        assert!(!w.kneeling(), "nothing before the corpse's Burst");
        release(spec.released_by);
        // The throw lands before it can be taken.
        for _ in 0..FLING_TICKS {
            w.collect(spec.reach, false, true, true, |_| {});
        }
        w.collect(spec.reach, true, true, true, |_| {});
        assert!(w.kneeling());
        let mut got = std::vec::Vec::new();
        while w.kneeling() {
            if let Some(p) = w.kneel_tick(false) {
                got.push(p.grant);
            }
        }
        assert_eq!(got, [spec.grant]);
        // A new visit starts with nothing released.
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        w.collect(spec.reach, false, true, true, |_| {});
        w.collect(spec.reach, true, true, true, |_| {});
        assert!(!w.kneeling(), "a corpse released on an earlier visit frees nothing now");
    }
    #[test]
    fn a_piece_is_taken_by_touch() {
        let Some(spec) = PICKUPS.iter().find(|p| p.touch && !p.after_arena) else {
            return;
        };
        let mut w = World::new();
        w.enter_scene(spec.scene as usize, &|_| false);
        let mut got = None;
        w.collect(FAR, false, false, true, |p| got = Some(p.grant));
        assert_eq!(got, None);
        w.collect(spec.reach, false, false, true, |p| got = Some(p.grant));
        assert_eq!(got, Some(spec.grant));
    }
    #[test]
    fn every_frame_and_region_is_in_range() {
        for w in BASES.windows(2) {
            assert!(w[0].0 <= w[0].1 && w[0].1 < w[1].0);
        }
        for c in CHESTS {
            assert!(c.closed != c.opened);
        }
        for p in PICKUPS {
            assert!(p.count > 0 && p.fps > 0);
        }
    }
}
