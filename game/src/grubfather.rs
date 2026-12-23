//! The Grubfather's `King Control` and his 46 rewards (host/grubfather.py
//! documents the FSM this follows and asserts it against the install).
//!
//! He has no conversation: he beckons while the Knight is away, and once the
//! Knight comes within his range he cheers (the first time a scene load), then
//! hands over one reward per grub saved that he has not yet paid for, with a
//! pause between gifts. `grubRewards` is the number paid so far, and the reward
//! paid is `Reward <grubRewards>`. Grubs saved is the port's own count of freed
//! grub jars (`persist::Kind::Grub`), which is what the source keeps as
//! `grubsCollected`.
//!
//! A Geo reward flings its Geo as single coins through the coin pool, each a
//! weighted draw of 1, 5 or 25 that falls back to the smaller coin when what is
//! left cannot pay it (`Remaining?`). Reward 5 activates a separate Heart Piece
//! in Loose Rewards, collected on touch. Reward 10 activates Grubsong, flung
//! and inspected. Later shinies outside the admitted jars still grant directly.
//!
//! He is drawn as a talk-less NPC of his view (host/npc_sources.py `DRAWN`):
//! his room bank holds `Cry`, `Idle`, `Beckon`, `Cheer` and `Gift`, and `pose`
//! picks the one his state plays (`Alone` and the default `Cry`; `All Given`,
//! `Cheer Pause` and `Recover Pause` `Idle`; `Beckon`; `Cheer?` `Cheer`; `Gift
//! Anim` `Gift`, which `Recover` and the last reward let run on).
//!
//! The grubs freed so far sit in the room's background (`Grub Saved N`,
//! `GrubBGControl`; host/grubfather.py reads its IL): a home shows when its
//! number is at most `grubsCollected` at the scene load, bounces (`Home Bounce`,
//! a loop), and waves (`Home Wave` once, then the bounce from its start) when the
//! Knight enters its `Wave Region` and it is not already waving. `Homes` is that,
//! `homes_prepare` and `HomeDraws` draw them at their own depth from the room's
//! scene bank. They are drawn
//! over the background scenery rather than sorted into it.
//!
//! Not reproduced: `Fat` (nothing in the port sets `fatGrubKing`), the dream
//! dialogue, `StoryRecord_visited`.
use crate::pickups::Grant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reward {
    /// Geo, and the y it flings from (Q16 world units; the x is `REWARD_X`).
    Geo(u16, i32),
    /// An item and the message that names it ("" for none).
    Item(Grant, &'static str),
}
/// A freed grub's home (`Grub Saved N`), as host/grubfather.py `home_sources` reads it.
#[derive(Clone, Copy)]
pub struct Home {
    /// `grubNumber`: shown once `grubsCollected` reaches it.
    pub number: u8,
    /// Q16 world units.
    pub position: [i32; 2],
    /// Projection at its depth, x4096 (host FOCAL/(z-CAM_Z)).
    pub scale: i32,
    /// The projection times its own scale on x and y, x4096; x is negative where it is mirrored.
    pub size: [i32; 2],
    /// Its `Wave Region` trigger (world box, Q16), None where that object starts switched off.
    pub wave: Option<[i32; 4]>,
}
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/grubfather.rs"));

/// One home's `GrubBGControl` coroutines: `Idle` (bouncing since `age`) or `Wave` (waving since `age`).
#[derive(Clone, Copy)]
struct HomeState {
    /// The Knight overlapped its wave region last tick: a trigger fires on entry only.
    inside: bool,
    waving: bool,
    idle_left: u16,
    age: u32,
}
/// The homes of one scene load.
pub struct Homes {
    started: bool,
    noise: u32,
    /// The homes `Start` left on: the first `shown` of `HOMES` (sorted by number).
    shown: usize,
    at: [HomeState; HOME_COUNT],
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}
impl Homes {
    pub const fn new() -> Self {
        Self { started: false, noise: 0x71309a35, shown: 0, at: [HomeState { inside: false, idle_left: 0, waving: false, age: 0 }; HOME_COUNT] }
    }
    /// One 60 Hz tick. `grubs` is `grubsCollected`, read once on the first tick as `Start` reads it; `body`
    /// is the Knight's box. Returns the waves started.
    #[cfg(test)]
    pub fn step(&mut self, grubs: i32, body: [i32; 4]) -> u32 {
        self.step_with_audio(grubs, body, |_, _| {})
    }
    // GrubBGControl.Idle waits 3..10 seconds, plays a random idle clip
    // and repeats. Wave stops that coroutine and restarts it on completion.
    #[inline(always)]
    fn step_with_audio(&mut self, grubs: i32, body: [i32; 4], mut sound: impl FnMut(usize, bool)) -> u32 {
        if !self.started {
            self.started = true;
            while self.shown < HOME_COUNT && i32::from(HOMES[self.shown].number) <= grubs {
                self.shown += 1;
            }
        }
        let mut waves = 0;
        for i in 0..self.shown {
            let s = &mut self.at[i];
            s.age = s.age.saturating_add(1);
            if s.waving && s.age >= u32::from(WAVE_TICKS) {
                // PlayAnimWait ends, `waveRoutine` clears and `Idle` plays `Home Bounce` from its start.
                s.waving = false;
                s.age = 0;
            }
            let inside = HOMES[i].wave.is_some_and(|w| overlap(w, body));
            if inside && !s.inside && !s.waving {
                s.waving = true;
                s.idle_left = 0;
                s.age = 0;
                waves += 1;
                sound(i, true);
            }
            if !s.waving {
                if s.idle_left == 0 {
                    // An independent stream keeps these waits out of reward and combat RNG.
                    self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
                    s.idle_left = 180 + (((self.noise >> 16) * 421) >> 16) as u16;
                }
                s.idle_left -= 1;
                if s.idle_left == 0 {
                    sound(i, false);
                }
            }
            s.inside = inside;
        }
        waves
    }
    pub fn shown(&self) -> usize {
        self.shown
    }
    /// Home `i`'s clip (0 `Home Bounce`, 1 `Home Wave`, the `HOME_CLIPS` index) and its age in ticks.
    pub fn pose(&self, i: usize) -> (usize, u32) {
        (usize::from(self.at[i].waving), self.at[i].age)
    }
}

/// `King Control`'s states, as numbers so the step is a few compares and two
/// small tables rather than a `match` (a jump table, which a room module cannot
/// carry: host/code_modules.py rule 2). 0 is out of his room.
pub const PAUSE: u8 = 1;
pub const ALONE: u8 = 2;
pub const ALL_GIVEN: u8 = 3;
pub const BECKON: u8 = 4;
/// `Cheer?` playing `Cheer` to its end.
pub const CHEER: u8 = 5;
pub const CHEER_PAUSE: u8 = 6;
/// `Gift Anim` until the `Gift` trigger frame.
pub const GIFT: u8 = 7;
/// `Recover`: the rest of `Gift`.
pub const RECOVER: u8 = 8;
pub const RECOVER_PAUSE: u8 = 9;
/// `Final Reward?` at the last reward: nothing leaves it.
pub const DONE: u8 = 10;
/// His drawn slots, in host/npc_sources.py `DRAWN` order.
pub const SLOT_CRY: u8 = 0;
pub const SLOT_IDLE: u8 = 1;
pub const SLOT_BECKON: u8 = 2;
pub const SLOT_CHEER: u8 = 3;
pub const SLOT_GIFT: u8 = 4;
/// The slot each state plays, by state number (0, out of his room, is the default `Cry`).
const SLOTS: [u8; 11] = [
    SLOT_CRY, SLOT_CRY, SLOT_CRY, SLOT_IDLE, SLOT_BECKON, SLOT_CHEER, SLOT_IDLE, SLOT_GIFT, SLOT_GIFT,
    SLOT_IDLE, SLOT_GIFT,
];
/// Whether entering this state starts its clip again: `Recover` only watches `Gift` end and
/// `Final Reward?` plays nothing, so both let `Gift` run on.
const fn restarts(state: u8) -> bool {
    state != RECOVER && state != DONE
}
/// Each state's length in ticks; 0 is untimed.
const TICKS: [u16; 11] =
    [0, 0, 0, 0, 0, CHEER_TICKS, CHEER_PAUSE_TICKS, GIFT_TRIGGER_TICKS, GIFT_REST_TICKS, RECOVER_PAUSE_TICKS, 0];
/// Where a timed state goes when it runs out, for the ones that only move on.
const NEXT: [u8; 11] = [0, 0, 0, 0, 0, CHEER_PAUSE, GIFT, 0, RECOVER_PAUSE, 0, 0];

/// The PlayerData the FSM reads and writes, so the state machine runs on the
/// host against plain values.
pub trait Player {
    /// `grubsCollected`.
    fn grubs(&self) -> i32;
    /// `grubRewards`.
    fn rewards(&self) -> i32;
    fn set_rewards(&mut self, value: i32);
    /// `finalGrubRewardCollected`.
    fn set_final(&mut self);
}

pub struct King {
    pub state: u8,
    /// Ticks left in a timed state.
    ticks: u16,
    /// `Given`: an FSM variable, so it lasts while the scene does.
    given: bool,
}
impl King {
    pub const fn new() -> Self {
        Self { state: PAUSE, ticks: 0, given: false }
    }
    #[inline(always)]
    fn go(&mut self, state: u8) {
        self.state = state;
        self.ticks = TICKS[state as usize];
    }
    /// `Init Check` and `Recheck`'s two counts: no grub, every grub paid, or
    /// `otherwise`. `Recheck`'s ALONE has no target, so it stays where it is.
    #[inline(always)]
    fn check(pd: &impl Player, alone: u8, otherwise: u8) -> u8 {
        let grubs = pd.grubs();
        if grubs == 0 {
            alone
        } else if grubs == pd.rewards() {
            ALL_GIVEN
        } else {
            otherwise
        }
    }
    /// One 60 Hz tick. `hero_x` is the Knight's x (Q16 world units); `at_cap`
    /// is CheckGeoCap, the coin pool full. Returns the reward to pay, 1-based,
    /// on the tick `Activate Reward` runs.
    #[inline(always)]
    pub fn step(&mut self, pd: &mut impl Player, hero_x: i32, at_cap: bool) -> Option<usize> {
        if self.ticks > 1 {
            self.ticks -= 1;
            return None;
        }
        let state = self.state;
        if self.ticks == 0 {
            // The untimed states: Pause's frame, then Init Check; Beckon's range.
            if state == PAUSE {
                self.go(Self::check(pd, ALONE, BECKON));
            } else if state == BECKON && (hero_x < 0 || (BECKON_X[0] <= hero_x && hero_x <= BECKON_X[1])) {
                // Cheer?: the cheer once a scene load, then Cheer Pause.
                self.go(if self.given { CHEER_PAUSE } else { CHEER });
                self.given = true;
            }
            return None;
        }
        if state == GIFT {
            // Activate Reward, then Final Reward?.
            let given = pd.rewards() + 1;
            pd.set_rewards(given);
            if given < REWARDS.len() as i32 {
                self.go(RECOVER);
            } else {
                pd.set_final();
                self.go(DONE);
            }
            return usize::try_from(given).ok().filter(|&n| n >= 1 && n <= REWARDS.len());
        }
        if state == RECOVER_PAUSE {
            // Recheck, then At cap?: a full coin pool waits another Recover Pause.
            let next = Self::check(pd, RECOVER_PAUSE, GIFT);
            self.go(if next == GIFT && at_cap { RECOVER_PAUSE } else { next });
        } else {
            self.go(NEXT[state as usize]);
        }
        None
    }
}

/// `Remaining?` to `End`: how many of each coin (small, medium, large) a Geo
/// reward flings. `seed` drives the draws.
pub fn coins(mut geo: u16, mut seed: u32) -> [u16; 3] {
    let mut counts = [0u16; 3];
    while geo > 0 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let roll = ((seed >> 16) % 100) as u8;
        let mut kind = if roll < DRAW_PERCENT[0] {
            0
        } else if roll < DRAW_PERCENT[0] + DRAW_PERCENT[1] {
            1
        } else {
            2
        };
        // Large and Med fall through to the smaller coin on LESS.
        while geo < COIN_VALUES[kind] {
            kind -= 1;
        }
        geo -= COIN_VALUES[kind];
        counts[kind] += 1;
    }
    counts
}

/// The guest half: the one King, his telemetry and the reward's payout. Out of
/// the host test build, which runs `King` against a plain `Player`.
#[cfg(not(test))]
mod live {
    use super::*;
    use crate::player_data::{self as pd, Field};
    const GRUB_REWARDS: Field = pd::GRUB_REWARDS;
    const FINAL_GRUB_REWARD: Field = pd::FINAL_GRUB_REWARD_COLLECTED;
    const _: () = {
        let mut i = 0;
        while i < 3 {
            assert!(COIN_VALUES[i] as u32 == crate::geo::GEO_PARAMS.coins[i].value);
            i += 1;
        }
    };
    struct Store;
    impl Player for Store {
        fn grubs(&self) -> i32 {
            crate::persist::count(crate::persist::Kind::Grub) as i32
        }
        fn rewards(&self) -> i32 {
            pd::store().get(GRUB_REWARDS)
        }
        fn set_rewards(&mut self, value: i32) {
            pd::store().set(GRUB_REWARDS, value);
        }
        fn set_final(&mut self) {
            pd::store().put(FINAL_GRUB_REWARD, true);
        }
    }
    static mut KING: King = King::new();
    /// Ticks since his clip started (`restarts`), for `pose`.
    static mut CLIP_AGE: u32 = 0;
    /// The clip slot he plays and its age, for drawing him. Resident: the drawing does not
    /// need the room module.
    pub fn pose() -> (u8, u32) {
        let slot = unsafe { SLOTS[KING.state as usize] };
        unsafe {
            HK_GRUBFATHER_CLIP = u32::from(slot) + 1;
            HK_GRUBFATHER_DRAWS = HK_GRUBFATHER_DRAWS.wrapping_add(1);
        }
        (slot, unsafe { CLIP_AGE })
    }
    /// The slot plus one he was last drawn in (`SLOT_CRY` is 1), and the frames he has been
    /// drawn, for routes.
    #[no_mangle]
    pub static mut HK_GRUBFATHER_CLIP: u32 = 0;
    #[no_mangle]
    pub static mut HK_GRUBFATHER_DRAWS: u32 = 0;
    /// Rewards paid this session, for routes.
    #[no_mangle]
    pub static mut HK_GRUB_REWARDS_PAID: u32 = 0;
    /// The King's state (`PAUSE` to `DONE`), 0 out of his room.
    #[no_mangle]
    pub static mut HK_GRUBFATHER_PHASE: u32 = 0;
    /// Out of his room: the next entry is a fresh scene load, `Given` and all.
    pub fn idle() {
        unsafe {
            KING = King::new();
            CLIP_AGE = 0;
            HK_GRUBFATHER_PHASE = 0;
            HOMES_NOW = Homes::new();
            HK_GRUB_HOMES_SHOWN = 0;
        }
    }
    static mut HOMES_NOW: Homes = Homes::new();
    /// The grub homes shown this scene load, for routes.
    #[no_mangle]
    pub static mut HK_GRUB_HOMES_SHOWN: u32 = 0;
    /// Grub home frames drawn, summed over frames.
    #[no_mangle]
    pub static mut HK_GRUB_HOMES_DRAWN: u32 = 0;
    /// Waves started (`Wave`), this session.
    #[no_mangle]
    pub static mut HK_GRUB_WAVES: u32 = 0;
    /// The most distinct grub frames one frame binds: a bounce frame or four, and the waves.
    const MAX_HOME_FRAMES: usize = 6;
    /// This frame's grub homes: (room frame, home index).
    pub struct HomeDraws {
        list: [(u16, u8); HOME_COUNT],
        len: usize,
    }
    /// The shown homes on screen, their frames bound into the working set where it has room (a home whose
    /// frame does not fit is left out of the frame). Run in his room only (`modules::loaded(GRUBFATHER)`).
    #[inline(never)]
    pub fn homes_prepare(room: &hk_format::Room, camera: (i32, i32), needed: &mut [u16], len: &mut usize) -> HomeDraws {
        let homes = unsafe { &*(&raw const HOMES_NOW) };
        let mut out = HomeDraws { list: [(0, 0); HOME_COUNT], len: 0 };
        let mut frames = [0usize; MAX_HOME_FRAMES];
        let mut distinct = 0;
        for i in 0..homes.shown() {
            let h = &HOMES[i];
            // On screen at all: a grub is well under 64 pixels across.
            let x = 160 + ((((h.position[0] - camera.0) >> 8).clamp(-16384, 16384) * h.scale) >> 20);
            let y = 120 - ((((h.position[1] - camera.1) >> 8).clamp(-16384, 16384) * h.scale) >> 20);
            if x < -64 || x > 384 || y < -64 || y > 304 {
                continue;
            }
            let (clip, age) = homes.pose(i);
            let frame = crate::clip_frame(room, usize::from(HOME_CLIPS[clip]), age);
            if !frames[..distinct].contains(&frame) {
                let (_, cols, rows) = room.frame_grid(frame);
                if distinct == MAX_HOME_FRAMES || *len + cols * rows > needed.len() {
                    continue;
                }
                crate::render::append_frame_keys(room, frame, needed, len);
                frames[distinct] = frame;
                distinct += 1;
            }
            out.list[out.len] = (frame as u16, i as u8);
            out.len += 1;
        }
        out
    }
    impl HomeDraws {
        #[inline(never)]
        pub fn draw(&self, room: &hk_format::Room, camera: (i32, i32)) -> u32 {
            let mut prims = 0;
            for &(frame, i) in &self.list[..self.len] {
                let h = &HOMES[usize::from(i)];
                prims += crate::pickups::draw_projected(room, usize::from(frame), h.position, h.scale, h.size, camera);
            }
            unsafe { HK_GRUB_HOMES_DRAWN = HK_GRUB_HOMES_DRAWN.wrapping_add(self.len as u32) };
            prims
        }
    }
    /// One tick in his room. `body` is the Knight's box, for the grub homes' wave regions.
    #[inline(never)]
    pub fn tick(hero_x: i32, body: [i32; 4], geo: &mut crate::geo::World) {
        let homes = unsafe { &mut *(&raw mut HOMES_NOW) };
        let waves = homes.step_with_audio(Store.grubs(), body, |i, wave| {
            use crate::scene_sfx::*;
            let choices: &[u16] = if wave {
                &[GRUB_WAVE, GRUB_WAVE_01, GRUB_WAVE_02, GRUB_WAVE_03, GRUB_WAVE_04, GRUB_WAVE_05]
            } else {
                &[GRUB_IDLE_01, GRUB_IDLE_02, GRUB_IDLE_03, GRUB_IDLE_04, GRUB_IDLE_06]
            };
            play_held_at(choices, HOMES[i].position);
        });
        unsafe {
            HK_GRUB_WAVES = HK_GRUB_WAVES.wrapping_add(waves);
            HK_GRUB_HOMES_SHOWN = homes.shown() as u32;
        }
        let king = unsafe { &mut *(&raw mut KING) };
        let at_cap = geo.active() >= crate::geo::MAX_COINS;
        let before = king.state;
        let paid = king.step(&mut Store, hero_x, at_cap);
        unsafe {
            CLIP_AGE = if king.state != before && restarts(king.state) { 0 } else { CLIP_AGE + 1 };
        }
        {
            use crate::scene_sfx as sfx;
            // `Beckon` waves, `Cheer?` cheers, `Gift Anim` plays one of two cheers; his belly loop plays from the
            // start of the scene (volume 0.75).
            if king.state != before {
                let table: &[sfx::Sfx] = if king.state == BECKON {
                    &[sfx::GRUB_KING_WAVE]
                } else if king.state == CHEER {
                    &[sfx::GRUB_KING_CHEER_01]
                } else if king.state == GIFT {
                    &[sfx::GRUB_KING_CHEER_03, sfx::GRUB_KING_CHEER_02]
                } else {
                    &[]
                };
                sfx::voice(table);
            }
            if king.state == ALONE {
                sfx::loop_offer(sfx::GRUB_KING_CRY, 4096, 4096);
            }
        }
        if let Some(n) = paid {
            match REWARDS[n - 1] {
                Reward::Geo(value, y) => {
                    let fling = crate::geo::Fling { speed: REWARD_SPEED, angle: REWARD_ANGLE, spread: [0, 0] };
                    let counts = coins(value, (n as u32).wrapping_mul(0x9e37_79b9));
                    geo.spawn_chest(GRUBFATHER_SCENE, 0x4000_0000 | n as u32, [REWARD_X, y], fling, counts);
                }
                // Reward 5 issues the loose Heart Piece. Its own persistent
                // activation and grant belong to the pickup, not King Control.
                Reward::Item(Grant::MaskShard, _) if n == 5 => {}
                Reward::Item(Grant::Charm(3), _) if n == 10 => {}
                Reward::Item(grant, name) => crate::grant_item(grant, name, grant == Grant::MaskShard),
            }
            crate::persist::publish();
            unsafe { HK_GRUB_REWARDS_PAID += 1 };
        }
        unsafe { HK_GRUBFATHER_PHASE = u32::from(king.state) };
    }
}
#[cfg(not(test))]
pub use live::*;

#[cfg(test)]
mod tests {
    use super::*;
    struct Pd {
        grubs: i32,
        rewards: i32,
        last: bool,
    }
    impl Player for Pd {
        fn grubs(&self) -> i32 {
            self.grubs
        }
        fn rewards(&self) -> i32 {
            self.rewards
        }
        fn set_rewards(&mut self, value: i32) {
            self.rewards = value;
        }
        fn set_final(&mut self) {
            self.last = true;
        }
    }
    const NEAR: i32 = 36 << 16;
    const FAR: i32 = 10 << 16;
    /// Ticks until the next reward, or None within `limit`.
    fn until_paid(k: &mut King, pd: &mut Pd, x: i32, limit: u32) -> Option<(u32, usize)> {
        (1..=limit).find_map(|t| k.step(pd, x, false).map(|n| (t, n)))
    }
    #[test]
    fn no_grub_cries_and_every_grub_paid_idles() {
        let mut pd = Pd { grubs: 0, rewards: 0, last: false };
        let mut k = King::new();
        k.step(&mut pd, NEAR, false);
        assert_eq!(k.state, ALONE);
        pd = Pd { grubs: 3, rewards: 3, last: false };
        k = King::new();
        k.step(&mut pd, NEAR, false);
        assert_eq!(k.state, ALL_GIVEN);
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), None);
    }
    #[test]
    fn he_beckons_until_the_knight_comes_then_pays_each_grub_in_turn() {
        let mut pd = Pd { grubs: 2, rewards: 0, last: false };
        let mut k = King::new();
        assert_eq!(until_paid(&mut k, &mut pd, FAR, 1000), None);
        assert_eq!(k.state, BECKON);
        // Pause is spent; Cheer, Cheer Pause, then the Gift trigger.
        let first = CHEER_TICKS + CHEER_PAUSE_TICKS + GIFT_TRIGGER_TICKS + 1;
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), Some((first as u32, 1)));
        assert_eq!(pd.rewards, 1);
        // The rest of Gift, Recover Pause, Recheck, then the next Gift: the
        // Knight walking away no longer matters.
        let next = GIFT_REST_TICKS + RECOVER_PAUSE_TICKS + GIFT_TRIGGER_TICKS;
        assert_eq!(until_paid(&mut k, &mut pd, FAR, 1000), Some((next as u32, 2)));
        assert_eq!(until_paid(&mut k, &mut pd, FAR, 1000), None);
        assert_eq!(k.state, ALL_GIVEN);
        assert!(!pd.last);
    }
    #[test]
    fn the_cheer_is_once_a_scene_load() {
        let mut pd = Pd { grubs: 1, rewards: 0, last: false };
        let mut k = King::new();
        until_paid(&mut k, &mut pd, NEAR, 1000).unwrap();
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), None);
        assert_eq!(k.state, ALL_GIVEN);
        // Another grub freed once he idles is not seen until the next load.
        pd.grubs = 2;
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), None);
        k = King { state: PAUSE, ticks: 0, given: k.given };
        let quick = CHEER_PAUSE_TICKS + GIFT_TRIGGER_TICKS + 1;
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), Some((quick as u32 + 1, 2)));
    }
    #[test]
    fn a_full_coin_pool_holds_the_next_gift() {
        let mut pd = Pd { grubs: 3, rewards: 0, last: false };
        let mut k = King::new();
        until_paid(&mut k, &mut pd, NEAR, 1000).unwrap();
        for _ in 0..1000 {
            assert_eq!(k.step(&mut pd, NEAR, true), None);
        }
        assert_eq!(k.state, RECOVER_PAUSE);
        assert!(until_paid(&mut k, &mut pd, NEAR, 1000).is_some());
    }
    #[test]
    fn the_last_reward_sets_the_final_flag_and_stops() {
        let n = REWARDS.len() as i32;
        let mut pd = Pd { grubs: n, rewards: n - 1, last: false };
        let mut k = King::new();
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000).map(|p| p.1), Some(REWARDS.len()));
        assert!(pd.last);
        assert_eq!(k.state, DONE);
        assert_eq!(until_paid(&mut k, &mut pd, NEAR, 1000), None);
    }
    #[test]
    fn the_rewards_are_the_originals() {
        assert_eq!(REWARDS.len(), 46);
        assert_eq!(REWARDS[0], Reward::Geo(10, REWARDS_Y0));
        assert_eq!(REWARDS[4], Reward::Item(Grant::MaskShard, ""));
        assert_eq!(REWARDS[9], Reward::Item(Grant::Charm(3), "Grubsong"));
        assert_eq!(REWARDS[15], Reward::Item(Grant::RancidEgg, "Rancid Egg"));
        assert_eq!(REWARDS[22], Reward::Item(Grant::Trinket(2), "Hallownest Seal"));
        assert_eq!(REWARDS[30], Reward::Item(Grant::Trinket(14), "Pale Ore"));
        assert_eq!(REWARDS[37], Reward::Item(Grant::Trinket(3), "King's Idol"));
        assert_eq!(REWARDS[45], Reward::Item(Grant::Charm(35), "Grubberfly's Elegy"));
    }
    const NOWHERE: [i32; 4] = [-900 << 16, -900 << 16, -899 << 16, -899 << 16];
    #[test]
    fn grubs_wait_three_to_ten_seconds_and_restart_only_after_the_wave() {
        let i = HOMES.iter().position(|h| h.wave.is_some()).unwrap();
        let mut h = Homes::new();
        let mut calls = Vec::new();
        for tick in 1..=1200 {
            h.step_with_audio(99, NOWHERE, |home, wave| {
                if home == i {
                    assert!(!wave);
                    calls.push(tick);
                }
            });
        }
        assert!(calls.len() >= 2);
        assert!((180..=600).contains(&calls[0]));
        assert!(calls.windows(2).all(|w| (180..=600).contains(&(w[1] - w[0]))));
        let inside = HOMES[i].wave.unwrap();
        calls.clear();
        for tick in 0..u32::from(WAVE_TICKS) + 600 {
            h.step_with_audio(99, inside, |home, wave| {
                if home == i {
                    assert_eq!(wave, tick == 0);
                    calls.push(tick);
                }
            });
        }
        assert_eq!(calls[0], 0);
        assert!((179..=599).contains(&(calls[1] - u32::from(WAVE_TICKS))));
    }
    #[test]
    fn the_homes_shown_are_the_grubs_saved_at_the_load() {
        let mut h = Homes::new();
        h.step(2, NOWHERE);
        assert_eq!(h.shown(), HOMES.iter().filter(|home| home.number <= 2).count());
        assert!(HOMES.windows(2).all(|w| w[0].number < w[1].number));
        // `Start` read the count once: a grub saved later shows on the next load.
        h.step(40, NOWHERE);
        assert_eq!(h.shown(), HOMES.iter().filter(|home| home.number <= 2).count());
        let mut none = Homes::new();
        none.step(0, NOWHERE);
        assert_eq!(none.shown(), 0);
    }
    #[test]
    fn a_home_waves_on_entry_then_bounces_from_the_start() {
        let Some(i) = HOMES.iter().position(|home| home.wave.is_some()) else {
            return;
        };
        let w = HOMES[i].wave.unwrap();
        let inside = [w[0], w[1], w[0] + 65536, w[1] + 65536];
        let mut h = Homes::new();
        assert_eq!(h.step(99, NOWHERE), 0);
        assert_eq!(h.pose(i).0, 0, "bouncing");
        let waves: u32 = (0..WAVE_TICKS as u32 * 2).map(|_| h.step(99, inside)).sum();
        // Entering once waves once however long the Knight stays.
        assert!(waves >= 1);
        assert_eq!(h.pose(i).0, 0, "back to Home Bounce after Home Wave");
        assert!(h.pose(i).1 < WAVE_TICKS as u32 + 1);
        let mut again = Homes::new();
        again.step(99, inside);
        assert_eq!(again.pose(i), (1, 0));
        for _ in 1..WAVE_TICKS {
            again.step(99, inside);
        }
        assert_eq!(again.pose(i).0, 1, "still waving");
        again.step(99, inside);
        assert_eq!(again.pose(i), (0, 0), "Idle again, from its first frame");
        // Leaving and coming back is a new entry.
        again.step(99, NOWHERE);
        let before = again.pose(i);
        assert_eq!(before.0, 0);
        assert!(again.step(99, inside) >= 1);
        assert_eq!(again.pose(i), (1, 0));
    }
    #[test]
    fn a_home_without_its_wave_region_never_waves() {
        let Some(i) = HOMES.iter().position(|home| home.wave.is_none()) else {
            return;
        };
        let mut h = Homes::new();
        let everywhere = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];
        for _ in 0..10 {
            h.step(99, everywhere);
        }
        assert_eq!(h.pose(i).0, 0);
    }
    const REWARDS_Y0: i32 = match REWARDS[0] {
        Reward::Geo(_, y) => y,
        _ => 0,
    };
    #[test]
    fn a_geo_reward_pays_its_geo_exactly() {
        for (i, r) in REWARDS.iter().enumerate() {
            if let Reward::Geo(value, _) = *r {
                let c = coins(value, (i as u32 + 1).wrapping_mul(0x9e37_79b9));
                let sum: u32 = c.iter().zip(COIN_VALUES).map(|(&n, v)| n as u32 * v as u32).sum();
                assert_eq!(sum, value as u32);
                // Every draw is one coin, so a reward never asks for more than its Geo in coins.
                assert!(c.iter().sum::<u16>() <= value);
            }
        }
    }
}
