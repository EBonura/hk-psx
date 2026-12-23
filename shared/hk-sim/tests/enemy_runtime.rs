#![allow(dead_code)] // includes game modules by path and exercises part of each
//! Native compile/execution of the guest enemy module with hardware-only drawing
//! stubbed. Fixtures exercise gameplay rather than mirroring GPU internals.
use hk_sim::*;
// cheats asks the board what a hit costs and charges, and reconciles
// the all-charms grant. The real module links the cooked catalogue this harness
// has no manifest directory for, and an empty board composes to the base
// anyway, so the contract is stubbed here; tests/charms_runtime.rs exercises
// the real one.
mod charms {
    pub const NAIL_PIVOTS: [[i32; 2]; 4] = [[-655, -26870], [5243, -28574], [0, 45220], [10486, -104202]];
    pub fn grant_all(_: bool) {}
    pub fn on_damage(_: &mut hk_sim::Vitals, _: hk_sim::VitalParams) {}
    pub fn damage_taken(damage: u16) -> u16 {
        damage
    }
}
// The cached live parameters `cheats::params` reads: the cooked base, the
// shop, the charms, then the cheats. The real module (game/src/hero_params.rs)
// composes the shop and the board, which are not linked here, and an empty
// board in a shop nobody visited composes to the base anyway, so only the
// cheats are applied; tests/charms_runtime.rs exercises the real one.
mod hero_params {
    pub fn vitals(cheats: crate::cheats::Settings) -> hk_sim::VitalParams {
        let mut p = crate::VITAL_PARAMS;
        cheats.override_vitals(&mut p);
        p
    }
    pub fn nail_response() -> hk_sim::NailResponseParams {
        crate::NAIL_RESPONSE_PARAMS
    }
    /// No charms here: the nail's `magnitudeMult` is 1.
    pub struct Params {
        pub nail_magnitude: i32,
        pub slash_scale: i32,
    }
    pub fn get(_cheats: crate::cheats::Settings) -> &'static Params {
        &Params { nail_magnitude: hk_sim::ONE, slash_scale: hk_sim::ONE }
    }
    // No reserve vessels here: SoulGain into the vessel alone.
    pub fn soul_gain(v: &mut hk_sim::Vitals, cheats: crate::cheats::Settings) {
        v.gain_soul_on_nail_hit(vitals(cheats));
    }
}
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/cheats.rs"]
mod cheats;
const NAIL_RESPONSE_PARAMS: NailResponseParams = NailResponseParams {
    recoil_ticks: 11,
    recoil_speed: 245760,
    bounce_ticks: 15,
    high_bounce_ticks: 17,
    bounce_speed: 786432,
    down_speed: 0,
};
const KNIGHT_SCALE: i32 = 60693;
const DREAM_NAIL_POLYGON: &[[i32; 2]] = &[[0, 0], [0, 0], [0, 0]];
const PARAMS: Params = Params {
    speed: 8 * ONE,
    jump: 16 * ONE,
    gravity: 48 * ONE,
    fall: 20 * ONE,
    hold_ticks: 12,
    min_ticks: 5,
    half_width: ONE / 4,
    bottom: -ONE,
    ..Params::ZERO
};
const VITAL_PARAMS: VitalParams = VitalParams {
    max_health: 5,
    max_soul: 99,
    nail_damage: 5,
    soul_per_hit: 11,
    invulnerable_ticks: 79,
    hazard_invulnerable_ticks: 40,
    recoil_ticks: 12,
    freeze_ticks: 19,
    death_ticks: 171,
    recoil_speed: 15 * ONE,
};
mod render {
    type Quad = (usize, [(i16, i16); 4]);
    type Flash = (usize, (u8, u8, u8));
    std::thread_local! {
        /// Submitted quads, so a frame drawn as several tiles can be checked
        /// tile by tile instead of only counted.
        pub static QUADS: std::cell::RefCell<Vec<Quad>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn texture(id: usize, verts: [(i16, i16); 4], _: (u8, u8, u8)) {
        QUADS.with(|q| q.borrow_mut().push((id, verts)));
    }
    std::thread_local! {
        /// Hit-flash overlays, with the tint each was modulated by.
        pub static FLASHES: std::cell::RefCell<Vec<Flash>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn texture_flash(id: usize, _: [(i16, i16); 4], tint: (u8, u8, u8)) {
        FLASHES.with(|q| q.borrow_mut().push((id, tint)));
    }
    /// Every fixture texture streams, so the key budget is what it always was.
    pub fn streamed(_: usize) -> bool {
        true
    }
}
/// The False Knight's cooked bank, in place of the real table
/// (`game/src/fk_art.rs` includes it from `data/`). Each art clip stands on
/// the fixture clip the six-clip port used to substitute for it, so `boss_room`
/// draws texture 4 for the open armour exactly as it did; the Head, the Death
/// Head and the floor are sprites with no parts here.
/// `game/src/boss_art.rs`'s `Bank`, answered by each fixture module's own
/// functions: the False Knight's sprites stand on fixture clips as above, and
/// the Mawlek's bank has no art in these fixtures.
mod boss_art {
    use hk_format::Room;
    pub struct Bank {
        pub mawlek: bool,
    }
    impl Bank {
        pub fn frame(&self, clip: usize, tick: u32) -> Option<usize> {
            if self.mawlek {
                None
            } else {
                Some(crate::fk_art::sprite(clip, tick))
            }
        }
        pub fn sprite(&self, clip: usize, tick: u32) -> usize {
            crate::fk_art::sprite(clip, tick)
        }
        pub fn parts(&self, sprite: usize) -> usize {
            if self.mawlek {
                0
            } else {
                crate::fk_art::parts(sprite)
            }
        }
        pub fn part(&self, room: &Room, sprite: usize, index: usize) -> (u16, [i32; 4]) {
            crate::fk_art::part(room, sprite, index)
        }
    }
}
/// Brooding Mawlek's cooked geometry, as data/mawlek_art.rs carries it for
/// Crossroads_09; no fixture here seats a Mawlek.
mod mawlek_art {
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: true };
    pub const MW_SCENE: usize = 10;
    pub const SHOT: usize = 20;
    pub const SHOT_IMPACT: usize = 21;
    pub const SPIT: usize = 22;
    pub const CORPSE: usize = 23;
    pub const MW_ART_CLIPS: [(u16, u8, u32, u8, u8); 24] = [(0, 0, 65536, 2, 0); 24];
    pub const MW_DUMMY_OFFSET: [i32; 2] = [0, 17467];
    pub const MW_ARM_OFFSET: [[i32; 2]; 2] = [[201327, 5046], [-209977, 5046]];
    pub const MW_HEAD_OFFSET: [i32; 2] = [-3932, 120390];
    pub const MW_SPIT_OFFSET: [i32; 2] = [14942, 258081];
    pub const MW_HEAD_BOX: [i32; 4] = [-70287, 71954, 56279, 127148];
    pub const MW_ARM_RANGE: [[i32; 4]; 2] = [
        [6685, -201797, 318189, 146668],
        [-326839, -201797, -15335, 146668],
    ];
    pub const MW_ARM_HITBOX: [[i32; 4]; 2] = [
        [87663, -156029, 334037, 143593],
        [-342688, -156029, -96313, 143593],
    ];
    pub const MW_CORPSE_BOX: [i32; 4] = [-98959, -148767, 98959, 50463];
    pub const MW_CORPSE_FLING: i32 = 655360;
}
/// The Moss Knight's cooked bank and child geometry, as data/moss_knight_art.rs carries it (host/moss_knight.py);
/// no art here, and the ranges are the cook's values for the knight's own frame.
mod moss_knight_art {
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: true };
    pub static MK_SPRITE_BOX: [[i32; 4]; 96] = [[0; 4]; 96];
    pub static MK_ATTACK_RANGE: [i32; 4] = [-328276, -132711, 328276, 330612];
    pub static MK_EVADE_RANGE: [i32; 4] = [-151388, 78315, 151388, 283914];
    pub static MK_SPIT_RANGE: [i32; 4] = [-899871, -162567, -738549, 258083];
    pub static MK_WAKE_BOX: [i32; 4] = [-59469, -164367, 84263, 345];
    pub static MK_SLASH_HITBOX: [[i32; 2]; 6] = [[-21754, 79379], [-70172, -132025], [-277898, -92572], [-374941, -18118], [-314398, 52783], [-160220, 84524]];
    pub static MK_SLASH2_HITBOX: [[i32; 2]; 8] = [[-161399, 56174], [17924, 52671], [-74174, -125100], [-160343, -139064], [-262812, -122972], [-328644, -75005], [-336863, -32287], [-290054, 22206]];
    pub static MK_WAKE_RANGE: [i32; 4] = [-230187, -164367, 311888, 409033];
    pub static MK_LAKE_RANGE: [i32; 4] = [-393158, -180605, 48379, 123209];
    pub static MK_WAKE_TRIGGER: [i32; 4] = [-542966, -176485, 542966, 605116];
    pub static MK_LOCK_TRIGGER: [i32; 4] = [2964849, -371505, 3174963, 1149437];
}
/// The Vengefly King's cooked bank and scene geometry, as data/vengefly_king_art.rs carries it
/// (host/vengefly_king.py): no art; `Buzzer Range`, the markers and Zote's box are Fungus1_20_v02's.
mod vengefly_king_art {
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: true };
    pub static VK_RANGE: [i32; 4] = [2419589, 783155, 3805217, 1513185];
    pub static VK_MARKERS: [[i32; 2]; 2] = [[3734241, 1228144], [3153920, 1014497]];
    pub static VK_ZOTE_BOX: [i32; 4] = [-29696, -89088, 61440, -40960];
    pub static VK_SPRITE_BOX: [[i32; 4]; 80] = [[0; 4]; 80];
}
/// Gruz Mother's cooked geometry, as data/gruz_art.rs carries it for
/// Crossroads_04 (host/false_knight_art.py's Gruz Mother section); no art.
/// The Massive Moss Charger's bank, as data/mega_moss_charger_art.rs carries it (no cooked data here).
mod mega_moss_charger_art {
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: true };
}
mod gruz_art {
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: true };
    pub const GZ_DAMAGER_BOX: [i32; 4] = [-75520, -61440, 90880, 61440];
    pub const GZ_RANGE: [[i32; 2]; 8] = [
        [-844233, 139318],
        [-839924, 424814],
        [-961761, 527197],
        [-1006723, 733500],
        [192706, 690271],
        [194037, -154763],
        [-949781, -161938],
        [-924533, 89887],
    ];
    pub const GZ_BURSTER_BOX: [i32; 4] = [-96000, -122880, 103680, 16640];
    pub const GZ_SPRITE_BOX: [[i32; 4]; 0] = [];
}
mod fk_art {
    use hk_format::Room;
    pub const BANK: crate::boss_art::Bank = crate::boss_art::Bank { mawlek: false };
    pub const BODY: usize = hk_sim::false_knight::CLIP_TICKS.len();
    pub const HEAD_IDLE: usize = BODY + 1;
    pub const HEAD_HIT: usize = BODY + 2;
    pub const HEAD_SPAZ: usize = BODY + 3;
    pub const DEATH_HEAD_1: usize = BODY + 4;
    pub const DEATH_HEAD_2: usize = BODY + 5;
    const NOTHING: usize = 99;
    pub const FK_FLOOR_CRACKED: [u16; 0] = [];
    pub const FK_FLOOR_BROKEN: [u16; 0] = [];
    pub const FK_FLOOR_ANCHOR: [i32; 2] = [0, 0];
    pub const FK_DEATH_HEAD_OFFSET: [i32; 2] = [0, 0];
    pub const FK_DEATH_HEAD_SPEED: i32 = 4 * hk_sim::ONE;
    pub const SPURT: usize = BODY + 6;
    // The wave's cooked constants, as host/false_knight_art.py reads them from
    // `Shockwave Wave` and `Shockwave Spurt` (sharedassets48.assets:63, :68).
    pub const FK_WAVE_ORIGIN_Y: i32 = -380109;
    pub const FK_WAVE_START_SPEED: i32 = 36045;
    pub const FK_WAVE_ACCEL: i32 = 44 * hk_sim::ONE;
    pub const FK_WAVE_BOX: [i32; 4] = [-37090, 21182, 5971, 115753];
    pub const FK_WAVE_GROUND_RAY: i32 = 104858;
    pub const FK_SPURT_BOX: [i32; 4] = [-16352, -118, 10151, 114151];
    pub const FK_SPURT_DAMAGE_FROM: u16 = 3;
    pub const FK_SPURT_DAMAGE_TO: u16 = 6;
    pub const FK_SPURT_DAMAGE: u16 = 1;
    pub const FK_SPURT_TICKS: u16 = 18;
    pub const FK_FLOOR_BREAK_SILENCE_TICKS: u16 = 120;
    pub const WAVE: hk_sim::shockwave::Params = hk_sim::shockwave::Params {
        start_speed: FK_WAVE_START_SPEED,
        accel: FK_WAVE_ACCEL,
        wave_box: FK_WAVE_BOX,
        ground_ray: FK_WAVE_GROUND_RAY,
        spurt_box: FK_SPURT_BOX,
        damage_from: FK_SPURT_DAMAGE_FROM,
        damage_to: FK_SPURT_DAMAGE_TO,
        damage: FK_SPURT_DAMAGE,
        spurt_ticks: FK_SPURT_TICKS,
    };
    pub fn sprite(clip: usize, _tick: u32) -> usize {
        use hk_sim::false_knight::Clip::*;
        const CLIPS: [hk_sim::false_knight::Clip; 25] = [
            Idle,
            Turn,
            JumpAntic,
            Jump,
            Land,
            Run,
            RunAntic,
            JumpAttackUp,
            JumpAttackHit1,
            JumpAttackHit2,
            JumpAttackHit3,
            AttackAntic,
            Attack,
            AttackRecover,
            Rage,
            StunRoll,
            StunRollEnd,
            StunOpen,
            StunOpened,
            StunHit,
            StunRecover,
            DeathFall,
            DeathLand,
            DeathSpaz,
            Blank,
        ];
        if clip >= CLIPS.len() {
            return NOTHING;
        }
        match CLIPS[clip] {
            Turn => 1,
            JumpAntic | Jump | JumpAttackUp => 2,
            Land | JumpAttackHit1 | JumpAttackHit2 | JumpAttackHit3 | StunRoll | StunRollEnd
            | StunRecover | DeathFall | DeathLand => 3,
            StunOpen | StunOpened | StunHit => 4,
            Attack | AttackAntic | AttackRecover | Rage => 5,
            Blank => NOTHING,
            _ => 0,
        }
    }
    pub fn last_sprite(_clip: usize) -> usize {
        NOTHING
    }
    pub fn parts(sprite: usize) -> usize {
        if sprite == NOTHING {
            0
        } else {
            1
        }
    }
    pub fn part(room: &Room, sprite: usize, _index: usize) -> (u16, [i32; 4]) {
        let f = room.frame(room.clip(sprite)[0] as usize);
        let word = |at: usize| u32::from_le_bytes([f[at], f[at + 1], f[at + 2], f[at + 3]]);
        (
            word(0) as u16,
            core::array::from_fn(|k| word(4 + k * 4) as i32),
        )
    }
}
mod world {
    #[derive(Clone, Copy)]
    pub struct Region {
        pub scene: usize,
        pub bounds: [i32; 4],
        pub collision_bounds: [i32; 4],
        /// One entry per placement: where it stands, and the scene-shared
        /// `ActorSpec` type it is a placement of.
        pub actors: &'static [(hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)],
    }
    pub fn region_actors(
        region: &Region,
    ) -> impl Iterator<Item = (hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
        region.actors.iter().copied()
    }
    pub fn region_actors_indexed(
        region: &Region,
    ) -> impl Iterator<Item = (usize, hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
        region
            .actors
            .iter()
            .enumerate()
            .map(|(i, &(p, s))| (i, p, s))
    }
    pub fn region_actor(
        region: &Region,
        index: usize,
    ) -> Option<(hk_sim::ActorPlacement, &'static hk_sim::ActorSpec)> {
        region.actors.get(index).copied()
    }
    pub fn region_actor_count(region: &Region) -> usize { region.actors.len() }
    /// A fixture region is its placement list: the same list is the same region.
    pub fn actors_key(region: &Region) -> Option<usize> {
        Some(region.actors.as_ptr() as usize ^ region.actors.len() << 20 ^ region.scene << 28)
    }
    /// One fixture spike: a down-slash-only target owned by breakable 0.
    pub struct PogoTarget;
    impl PogoTarget {
        pub fn bounds(&self) -> [i32; 4] {
            [-hk_sim::ONE, -hk_sim::ONE, hk_sim::ONE, 0]
        }
        pub fn breakable(&self) -> Option<usize> {
            Some(0)
        }
        pub fn horizontal_and_up(&self) -> bool {
            false
        }
        pub fn hit_by(&self, polygon: &[[i32; 2]]) -> bool {
            let one = hk_sim::ONE;
            polygons_overlap(polygon, &[[-one, -one], [one, -one], [one, 0], [-one, 0]])
        }
    }
    pub fn pogo_targets(_: &Region) -> impl Iterator<Item = PogoTarget> {
        core::iter::once(PogoTarget)
    }
    pub mod debris {
        include!("../../../game/src/debris_rotation.rs");
    }
    pub struct State;
    #[derive(Clone, Copy, Debug)]
    pub struct SecretEvent;
    std::thread_local! {pub static DEATHS:std::cell::RefCell<Vec<(u32,[i32;3])>>=const{std::cell::RefCell::new(Vec::new())};}
    impl State {
        // These actor fixtures have no breakable walls. The world tests
        // exercise live Swipe polygons against the exported secret wall.
        pub fn guard_swipe(&mut self, _: &Region, _: i32, _: [i32; 2], _: u16) -> Option<SecretEvent> {
            None
        }
        pub fn enemy_death_particles(&mut self, _: &Region, source: u32, position: [i32; 3]) {
            DEATHS.with(|v| v.borrow_mut().push((source, position)));
        }
        pub fn broken(&self, _: usize) -> bool {
            false
        }
    }
    include!("../../../game/src/world_polygons.rs");
    impl State {
        pub fn fill_edges_in_view(
            &self,
            _: &Region,
            _: &hk_format::Room,
            _: &Region,
            r: &hk_format::Room,
            edges: &mut [[i32; 4]],
        ) {
            for (i, edge) in edges.iter_mut().enumerate() {
                *edge = r.edge(i);
            }
        }
        pub fn edge_in_view(
            &self,
            _: &Region,
            _: &hk_format::Room,
            _: &Region,
            r: &hk_format::Room,
            i: usize,
        ) -> [i32; 4] {
            r.edge(i)
        }
        pub fn edge(&self, _: &Region, r: &hk_format::Room, i: usize) -> [i32; 4] {
            r.edge(i)
        }
        pub fn edge_reader<'a>(
            &'a self,
            _: &Region,
            r: &'a hk_format::Room<'a>,
        ) -> impl Fn(usize) -> [i32; 4] + 'a {
            move |i| r.edge(i)
        }
    }
    pub const EDGE_CACHE: usize = 144;
    pub fn terrain(table: &[[i32; 4]]) -> impl Fn(usize) -> [i32; 4] + '_ {
        move |i| table[i]
    }
    pub fn contains(b: [i32; 4], x: i32, y: i32) -> bool {
        x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]
    }
}
/// The port's SceneData and PlayerData, which the arena's `Activated` bool and
/// `falseKnightFirstPlop` ride. The real store is `game/src/persist.rs`'s
/// `Store`, path-included here so the arena reads and writes the same type the
/// guest does; only the guest's one global becomes a per-thread one, which
/// keeps the parallel cases apart.
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/persist.rs"]
#[allow(dead_code)]
mod persist_store;
/// PlayerData (`game/src/player_data.rs`), where `persist::player` reads and
/// writes since HKS6.
#[allow(clippy::all, unexpected_cfgs)]
#[path = "../../../game/src/player_data.rs"]
#[allow(dead_code)]
mod player_data;
mod persist {
    pub use super::persist_store::*;
    use super::player_data::PlayerData;
    std::thread_local! {
        pub static STORE: std::cell::RefCell<Store> = const { std::cell::RefCell::new(Store::new()) };
        pub static PLAYER: std::cell::RefCell<PlayerData> = const { std::cell::RefCell::new(PlayerData::new()) };
    }
    pub fn get(kind: Kind, scene: usize, local: usize) -> Option<u8> {
        STORE.with(|s| s.borrow().get(kind, scene, local))
    }
    pub fn set(kind: Kind, scene: usize, local: usize, value: u8) {
        STORE.with(|s| {
            s.borrow_mut().set(kind, scene, local, value);
        })
    }
    pub fn clear_semi_actor_deaths() {
        STORE.with(|s| s.borrow_mut().clear_semi_actor_deaths());
    }
    pub fn publish() {}
    pub fn player(bit: u32) -> bool {
        PLAYER.with(|p| p.borrow().flag(bit as usize))
    }
    pub fn set_player(bit: u32) {
        PLAYER.with(|p| p.borrow_mut().put(bit as usize, true))
    }
    pub fn int(field: usize) -> i32 {
        PLAYER.with(|p| p.borrow().get(field))
    }
    pub fn set_int(field: usize, value: i32) {
        PLAYER.with(|p| p.borrow_mut().set(field, value))
    }
}
/// The arena gates. The real module links the cooked `(slot, gate, edges)`
/// table, which `tests/battle_gates_runtime.rs` drives directly; what this
/// harness has to see is that every broadcast leaves the boss with the room it
/// names, so they are recorded in order.
mod battle_gates {
    std::thread_local! {
        pub static EVENTS: std::cell::RefCell<Vec<(&'static str, usize)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    fn record(event: &'static str, scene: usize) {
        EVENTS.with(|e| e.borrow_mut().push((event, scene)));
    }
    pub fn arena_entry(scene: usize, activated: bool) {
        record(if activated { "quick open" } else { "placement" }, scene);
    }
    pub fn close(scene: usize) {
        record("close", scene);
    }
    pub fn open(scene: usize) {
        record("open", scene);
    }
    /// The scene's gates back to placement (tests/battle_gates_runtime.rs covers it); not an
    /// arena event the runtime tests read.
    pub fn leave_scene(_scene: usize) {}
    pub const FLOOR_WHOLE: u8 = 0;
    pub const FLOOR_CRACKED: u8 = 1;
    pub const FLOOR_BROKEN: u8 = 2;
    std::thread_local! { static FLOOR: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
    pub fn floor_crack() {
        record("crack", 0);
        FLOOR.with(|f| f.set(FLOOR_CRACKED));
    }
    pub fn floor_break() {
        record("break", 0);
        FLOOR.with(|f| f.set(FLOOR_BROKEN));
    }
    pub fn floor() -> u8 {
        FLOOR.with(|f| f.get())
    }
    pub fn armour_tinger(_: [i32; 4]) -> Option<bool> {
        None
    }
}
/// The camera and the SPU, which the boss reaches through two global modules
/// the real guest keeps in `static mut`. A shared static cannot be asserted
/// against while the other cases in this file run beside it, so both record
/// into one per-thread log here. One log rather than two, because the order is
/// the interesting part: `S Attack` swings and then `Slam` shakes, where the
/// jump attack's `JA Slam` shakes and then `JA Hit 2` swings.
mod boss_effects {
    std::thread_local! {
        pub static LOG: std::cell::RefCell<Vec<&'static str>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn record(what: &'static str) {
        LOG.with(|l| l.borrow_mut().push(what));
    }
    pub fn take() -> Vec<&'static str> {
        LOG.with(|l| l.borrow_mut().drain(..).collect())
    }
}
mod boss_fx {
    pub const BLEED: i32 = 1;
    pub const BURST: i32 = 2;
    pub const HIT: i32 = 3;
    pub fn request(_: i32, _: i32, _: i32, _: usize) {}
}
/// game/src/main.rs `nail_parry` over the stubs here: `NailParry`'s parryInvulnTimer
/// (INVUL_TIME_PARRY 0.25 s, 15 ticks), EnemyKillShake and the parry sound.
pub fn nail_parry(player: &mut hk_sim::Player) {
    player.quake_invuln = 15;
    camera::request(camera::Shake::Kill);
    scene_sfx::play(scene_sfx::HERO_PARRY);
}
mod camera {
    /// `game/src/camera.rs` declares these; `tests/camera_shake_runtime.rs`
    /// drives the real module over the serialized `CameraShake` table.
    #[allow(dead_code)]
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Shake {
        Small,
        Kill,
        Average,
        Big,
    }
    pub fn frame_x(_: i32) {}
    pub fn rumble_small() { crate::boss_effects::record("rumble small"); }
    pub fn rumble_medium() { crate::boss_effects::record("rumble medium"); }
    pub fn request(kind: Shake) {
        crate::boss_effects::record(match kind {
            Shake::Small => "shake small",
            Shake::Kill => "shake kill",
            Shake::Average => "shake average",
            Shake::Big => "shake big",
        });
    }
}
mod audio {
    pub fn boss_land() {
        crate::boss_effects::record("land voice");
    }
    pub fn boss_swing() {
        crate::boss_effects::record("swing voice");
    }
}
/// An infected enemy's hit effects (game/src/hit_fx.rs): drawn only.
mod hit_fx {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Death {
        Infected,
        Small,
        Large,
    }
    pub fn blow(_cardinal: u8) {}
    pub fn infected(_at: [i32; 2], _direction: i32) {}
    pub fn died(_at: [i32; 2], _death: Death) {}
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Gush {
        ArmourDeath,
        MawlekRoar,
        KingRight,
        KingLeft,
    }
    pub fn gush(_at: [i32; 2], _what: Gush) {}
    pub fn spit(_at: [i32; 2], _velocity: [i32; 2]) {}
    pub fn roar(_at: [i32; 2], _blood: Option<Gush>) {}
    std::thread_local! { pub static SMASH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
    pub fn smash(_at: [i32; 2], hatcher: bool) {
        if !hatcher {
            SMASH.with(|n| n.set(n.get() + 1));
        }
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum MoteKind {
        Blade,
        Rock,
        Dust,
        Cloud,
    }
    #[allow(dead_code)]
    pub struct Grains {
        pub kind: MoteKind,
        pub count: u8,
        pub life: (u8, u8),
        pub speed: (u8, u8),
        pub size: (u8, u8),
        pub angle: (i16, i16),
        pub at: (i8, i8),
        pub half: u8,
        pub fall: i8,
        pub drag: u8,
    }
    thread_local! {
        /// What the enemies threw and kept going: kind, count and whether it was a stream.
        pub static THROWN: core::cell::RefCell<Vec<(MoteKind, u8, bool)>> = const { core::cell::RefCell::new(Vec::new()) };
    }
    pub fn throw(g: &Grains, _at: [i32; 2], _facing: i32, _quarter: i32) {
        THROWN.with_borrow_mut(|t| t.push((g.kind, g.count, false)));
    }
    pub fn stream(g: &Grains, _at: [i32; 2], _facing: i32, _quarter: i32) {
        THROWN.with_borrow_mut(|t| t.push((g.kind, g.count, true)));
    }
}
/// The scene emitters (game/src/fx.rs) and the Hornet crossing's cooked path (game/src/scene_triggers.rs): drawn only.
mod fx {
    pub const FK_BARREL: usize = 0xD05A;
    pub const SPIKE_BALL: usize = 0xD05B;
    pub const SPIKE_STRIKE: usize = 0xD05C;
    pub const SPIKE_BITS: usize = 0xD05D;
    pub const SPIKE_TRAIL: usize = 0xD05E;
    pub const GULKA_STEAM: usize = 0xD062;
    pub const GULKA_POP: usize = 0xD063;
    pub const GULKA_SPLASH: usize = 0xD066;
    pub fn gulka_clouds(_: usize, _: [i32; 2], _: i32, tick: u8) {
        assert!(tick < 90);
    }
    pub fn gulka_splash(scene: usize, at: [i32; 2], _angle: i32) {
        raise(scene, GULKA_SPLASH, at);
    }
    std::thread_local! {
        pub static SPURT: std::cell::RefCell<Vec<(usize, [i32; 2])>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn spit_flash(_scene: usize, _at: [i32; 2], _heading: i32) {}
    std::thread_local! {pub static MOTES: std::cell::Cell<u32> = const {std::cell::Cell::new(0)};}
    pub fn spike_bits(_scene: usize, _at: [i32; 2], _vx: i32, _vy: i32) {
        SPIKES.with_borrow_mut(|v| v.push(SPIKE_BITS));
    }
    std::thread_local! {pub static SPIKES: std::cell::RefCell<Vec<usize>> = const {std::cell::RefCell::new(Vec::new())};}
    std::thread_local! {pub static BARRELS: std::cell::Cell<u32> = const {std::cell::Cell::new(0)};}
    pub const GP1_GRASS: usize = 0;
    pub const TINK: usize = 0x70;
    pub const SLAM: usize = 0x74;
    pub const STUN: usize = 0x4A;
    pub fn raise(_scene: usize, owner: usize, _at: [i32; 2]) {
        if matches!(owner, GULKA_STEAM | GULKA_POP | GULKA_SPLASH) {
            SPURT.with_borrow_mut(|v| v.push((owner, _at)));
        }
        if owner == FK_BARREL { BARRELS.with(|v| v.set(v.get() + 1)); }
        if owner == SPIKE_TRAIL { MOTES.with(|v| v.set(v.get() + 1)); }
        if matches!(owner, SPIKE_BALL | SPIKE_STRIKE) { SPIKES.with_borrow_mut(|v| v.push(owner)); }
    }
}
mod scene_triggers {
    pub const CROSSING_PATH: &[[i16; 2]] = &[];
}
/// Glowing Womb's target list: no hatchlings in these fixtures.
mod womb {
    pub fn note_target(_slot: usize, _source_id: u32, _origin: [i32; 2], _bounds: [i32; 4]) {}
}
/// The boss name cards; only the two titles the bosses ask for.
mod title_card {
    pub const FALSE_KNIGHT: u8 = 0;
    pub const MAWLEK: u8 = 1;
    pub const BIGFLY: u8 = 2;
    pub const MEGA_MOSS: u8 = 3;
    pub fn show_boss(_title: u8, _delay: u16) {}
}
/// Each actor carries the off-view resolver's cached answer; these fixtures
/// resolve through their own closures, which ignore it. The stand-in has the
/// real one's size (three u16 and a four-word box), so the size ceiling
/// below measures what the guest pays.
mod music {
    pub const MAWLEK_TRACK: u8 = 4;
    pub const BOSS_DEFEAT_TRACK: u8 = 5;
    pub fn boss(_active: bool) {}
    pub fn boss_track(_track: u8) {}
    pub fn sting(_track: u8) {}
    pub fn boss_silence(_ticks: u16) {}
}
/// The Blockers' Terrain Block table, which `game/src/blocker_terrain.rs` joins
/// against the cooked regions; here only its two calls, recorded.
/// The per-scene one-shot banks; only the event ids the actors name.
mod scene_sfx {
    // The guest's event type (u16 since the catalogue passed 256), from the file scene_sfx.rs includes.
    include!("../../../game/src/scene_sfx_event.rs");
    pub const ASPID_SPIT: Sfx = 0;
    pub const FALSE_KNIGHT_STRIKE_GROUND: Sfx = 1;
    pub const FALSE_KNIGHT_RAGE: Sfx = 2;
    pub const BOSS_FINAL_HIT: Sfx = 3;
    pub const FALSE_KNIGHT_JUMP: Sfx = 4;
    pub const FALSE_KNIGHT_LAND_1ST_TIME: Sfx = 5;
    pub const FALSE_KNIGHT_DAMAGE_ARMOUR_FINAL: Sfx = 6;
    pub const FALSE_KNIGHT_ROLL: Sfx = 7;
    pub const FALSE_KNIGHT_DEATH: Sfx = 8;
    pub const FALSE_KNIGHT_CEILING_BREAK: Sfx = 9;
    pub const WAGON_DEATH: Sfx = 233;
    pub const MOSS_KNIGHT_PROJECTILE_BREAK: Sfx = 234;
    pub const PLANT_TURRET_PROJECTILE_BREAK: Sfx = 235;
    pub const FUNGUS_BALLOON_DEATH_3: Sfx = 236;
    pub const FUNGUS_BALLOON_DEATH_FINAL_POP: Sfx = 237;
    pub const ACID_SPLASH: Sfx = 238;
    pub const MUSHROOM_WALK_THROUGH_1: Sfx = 239;
    pub const MUSHROOM_WALK_THROUGH_2: Sfx = 240;
    pub const GULKA_ACID_BOXES: [(u8, [i32; 4]); 1] = [(73, [-4 << 16, -1 << 16, 36 << 16, 167_287])];
    pub const ZOMBIE_SHIELD_RAISE: Sfx = 10;
    pub const ZOMBIE_GUARD_CLUB: Sfx = 11;
    pub const MAWLEK_JUMP: Sfx = 12;
    pub const MAWLEK_SPIT: Sfx = 13;
    pub const MAWLEK_WHIP: Sfx = 14;
    pub const MAWLEK_CALL: Sfx = 15;
    pub const MAWLEK_BIG_SPIT: Sfx = 16;
    pub const MAWLEK_SCREAM: Sfx = 17;
    pub const HERO_PARRY: Sfx = 18;
    pub const BOSS_EXPLODE: Sfx = 19;
    pub const BOSS_GUSHING: Sfx = 20;
    pub const MAWLEK_JUMP_OFFSCREEN: Sfx = 21;
    pub const MAWLEK_SPIT_B: Sfx = 22;
    pub const ZOMBIE_SHIELD_MOVE: Sfx = 23;
    pub const ZOMBIE_GUARD_FOOTSTEP: Sfx = 24;
    pub const BIG_FLY_WALL_HIT: Sfx = 25;
    pub const BIG_FLY_SNORE_STARTLE: Sfx = 26;
    pub const BIG_FLY_STOMACHE_PROBLEMS_1: Sfx = 27;
    pub const BIG_FLY_STOMACHE_PROBLEMS_2: Sfx = 26;
    pub const BIG_FLY_STOMACHE_PROBLEMS_FINAL_AND_EXPLODE: Sfx = 27;
    pub const GRUZ_FINAL_HIT: Sfx = 28;
    pub const GRUZ_EXPLODE: Sfx = 29;
    pub const GRUZ_GUSHING: Sfx = 30;
    pub const BIG_BUZZER_FLYING_LOOP: Sfx = 72;
    pub const BIG_BUZZER_SCREAM: Sfx = 73;
    pub const BIG_BUZZER_SWOOP: Sfx = 74;
    pub const VK_FINAL_HIT: Sfx = 75;
    pub const VK_GUSHING: Sfx = 76;
    pub const ZOTE_LAND: Sfx = 77;
    pub const ZOTE_BATTLE_WOUND_02: Sfx = 78;
    pub const ZOTE_GET_UP: Sfx = 214;
    pub const ZOMBIE_GUARD_AWAKE: Sfx = 31;
    pub const ZOMBIE_GUARD_CLUB_PREPARE: Sfx = 32;
    pub const ZOMBIE_GUARD_CLUB_PREPARE_2: Sfx = 33;
    pub const ZOMBIE_GUARD_CLUB_PREPARE_3: Sfx = 34;
    pub const ZOMBIE_GUARD_DEATH: Sfx = 35;
    pub const ZOMBIE_GUARD_RUN_LOOP: Sfx = 36;
    pub fn play_pitched(_event: Sfx, _scale: u32) {
        crate::boss_effects::record("scene voice");
    }
    // The families' own clips and looped AudioSources (game/src/scene_sfx.rs): silent here.
    pub const BUZZER_STARTLE_01: Sfx = 37;
    pub const BUZZER_STARTLE_02: Sfx = 38;
    pub const BUZZER_STARTLE_03: Sfx = 39;
    pub const HATCHER_GIVE_BIRTH: Sfx = 40;
    pub const ROLLER_CURL: Sfx = 41;
    pub const ROLLER_HIT_WALL: Sfx = 42;
    pub const MOSS_FLYER_WALKER_EMERGE: Sfx = 43;
    pub const CEILING_DROPPER_LOOK_2: Sfx = 44;
    pub const CEILING_DROPPER_LOOK_4: Sfx = 45;
    pub const CEILING_DROPPER_LOOK_5: Sfx = 46;
    pub const SPITTING_ZOMBIE_SPIT: Sfx = 47;
    pub const MOSS_CHARGER_EMERGE: Sfx = 48;
    pub const MOSS_CHARGER_LEAFY_EXPLODE: Sfx = 49;
    pub const MOSS_CHARGER_RETURN: Sfx = 50;
    pub const GRUB_BURROW: Sfx = 51;
    pub const FLUKE_FAIRY_CALL: Sfx = 52;
    pub const MOSQUITO_CHARGE_PREPARE: Sfx = 53;
    pub const MOSQUITO_CHARGE_CHARGE: Sfx = 54;
    pub const MOSQUITO_WALL_HIT: Sfx = 55;
    pub const BUZZER_FLY: Sfx = 56;
    pub const FLY_FLYING: Sfx = 57;
    pub const CLIMER: Sfx = 58;
    pub const CRAWLER: Sfx = 59;
    pub const SPITTER_FLY_LOOP: Sfx = 60;
    pub const HATCHER_FLY_LOOP: Sfx = 61;
    pub const ROLLER_ROLLING: Sfx = 62;
    pub const MOSS_WALKER_FOOTSTEP_LOOP: Sfx = 63;
    pub const MOSQUITO_FLY_LOOP: Sfx = 64;
    pub const MOSS_CHARGER_CHARGING: Sfx = 65;
    pub const MOSS_CHARGER_SMALL_RUN: Sfx = 66;
    pub const MOSSY_VAGABONDS_INFECTED_THROB: Sfx = 67;
    pub const HORNET_YELL_03: Sfx = 79;
    pub const HORNET_JUMP: Sfx = 80;
    pub const HORNET_LAND: Sfx = 81;
    pub const BLOCKER_OPEN: Sfx = 68;
    pub const BLOCKER_CLOSE: Sfx = 69;
    pub const BLOCKER_SPIT: Sfx = 70;
    pub const BLOCKER_SPIT_B: Sfx = 71;
    pub const BIG_FLY_FLYING: Sfx = 82;
    pub const BIG_FLY_CHARGE_LOOP: Sfx = 83;
    pub const PLANT_TRAP_BITE_NEW: Sfx = 84;
    pub const PLANT_TURRET_EMERGE: Sfx = 85;
    pub const PLANT_TURRET_SPIT: Sfx = 86;
    pub const ACID_WALKER_WALK_LOOP: Sfx = 87;
    pub const MOSSMAN_SHAKER_EXPLODE_PREPARE: Sfx = 215;
    pub const ZOMBIE_FUNGUS_A_EXPLODE: Sfx = 216;
    pub const MOSSMAN_ROLL_ATTACK: Sfx = 217;
    pub const GRASS_HOPPER_JUMP: Sfx = 218;
    pub const SWORD_1: Sfx = 219;
    pub const SWORD_5: Sfx = 220;
    pub const MOSS_KNIGHT_SWORD: Sfx = 221;
    pub const MOSS_KNIGHT_RUSTLE: Sfx = 222;
    pub const MOSS_KNIGHT_SPIT: Sfx = 223;
    pub const MOSS_KNIGHT_ATTACK_01: Sfx = 224;
    pub const MOSS_KNIGHT_ATTACK_04: Sfx = 225;
    pub const MOSS_KNIGHT_ATTACK_02: Sfx = 226;
    pub const MOSS_KNIGHT_ATTACK_03: Sfx = 227;
    pub const MOSS_KNIGHT_JUMP: Sfx = 228;
    pub const MOSS_KNIGHT_LAND: Sfx = 229;
    pub const MOSS_KNIGHT_ATTACK_05: Sfx = 230;
    pub const MOSS_KNIGHT_ATTACK_06: Sfx = 231;
    pub const MIMIC_SPIDER_LAND: Sfx = 232;
    pub fn resident(_event: Sfx) -> bool {
        false
    }
    pub fn loop_offer(_event: Sfx, _level: i32, _scale: u32) {}
    pub fn loop_near(_event: Sfx, _at: [i32; 2], _volume: i32, _scale: u32) {}
    pub fn fight_begin(_: bool) {}
    pub fn fight_go() {}
    pub fn fight_end() {}
    pub fn start_spurt(at: [i32; 2]) -> [i32; 2] {
        play_at(FUNGUS_BALLOON_DEATH_3, at);
        [11, -427]
    }
    pub fn stop_spurt(player: [i32; 2]) {
        GULKA_CUES.with_borrow_mut(|v| v.push((u16::MAX, player)));
    }
    pub fn play_at(event: Sfx, _at: [i32; 2]) {
        if matches!(event, FUNGUS_BALLOON_DEATH_3 | FUNGUS_BALLOON_DEATH_FINAL_POP | ACID_SPLASH) {
            GULKA_CUES.with_borrow_mut(|v| v.push((event, _at)));
        }
        if matches!(event, MOSS_KNIGHT_PROJECTILE_BREAK | PLANT_TURRET_PROJECTILE_BREAK) {
            SPIKE_SOUNDS.with_borrow_mut(|v| v.push(event));
        }
    }
    std::thread_local! {
        pub static SPIKE_SOUNDS: std::cell::RefCell<Vec<Sfx>> = const {std::cell::RefCell::new(Vec::new())};
        pub static GULKA_CUES: std::cell::RefCell<Vec<(Sfx, [i32; 2])>> = const {std::cell::RefCell::new(Vec::new())};
        pub static BARREL_BREAKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        pub static RUSTLES: std::cell::RefCell<Vec<([i32; 2], u32, u32)>> =
            const { std::cell::RefCell::new(Vec::new()) };
        pub static SHIELDS: std::cell::RefCell<Vec<(Sfx, u32, u32)>> =
            const { std::cell::RefCell::new(Vec::new()) };
        pub static SWORDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    pub fn warrior_sword(_: [i32; 2]) {
        SWORDS.with(|count| count.set(count.get() + 1));
    }
    pub fn play_at_pitch(event: Sfx, at: [i32; 2], low: u32, high: u32) {
        if matches!(event, MUSHROOM_WALK_THROUGH_1 | MUSHROOM_WALK_THROUGH_2) {
            assert_eq!((low, high), (3277, 4096));
            GULKA_CUES.with_borrow_mut(|v| v.push((event, at)));
        }
        if event == WAGON_DEATH {
            assert_eq!((low, high), (3482, 4710));
            BARREL_BREAKS.with(|n| n.set(n.get() + 1));
        }
        if matches!(event, ZOMBIE_SHIELD_RAISE | ZOMBIE_SHIELD_MOVE) {
            SHIELDS.with(|log| log.borrow_mut().push((event, low, high)));
        }
        if event == MOSS_KNIGHT_RUSTLE {
            RUSTLES.with(|log| log.borrow_mut().push((at, low, high)));
        }
    }
    pub fn play_any_at(_table: &[Sfx], _at: [i32; 2]) {}
    pub fn loop_stop(_event: Sfx) {}
    pub fn corpse_smash(_at: [i32; 2]) {}
    pub fn nail_reject(_at: [i32; 2]) {}
    pub fn tink() {}
    pub fn play(event: Sfx) {
        if event != ASPID_SPIT {
            crate::boss_effects::record("scene voice");
        }
    }
    // The False Knight's head-hit and attack cries (one clip of a table, no rolloff): silent here, as before
    // they played.
    pub fn false_knight_head_hit() {}
    pub fn false_knight_attack() {}
    pub fn pigeon_takeoff(_at: [i32; 2]) {}
    pub fn play_shared(_event: Sfx) {
        crate::boss_effects::record("scene clip, shared voice");
    }
}
// A held corpse's `Burst` frees the shiny parked on it; no harness case holds one.
mod pickups {
    pub fn release(_source_id: u32) {}
}
// The spat Roller needs the spell, which no enemy harness case has.
mod blocker_roller {
    pub fn can_spawn() -> bool {
        false
    }
}
mod blocker_terrain {
    pub const BLOCKERS: usize = 2;
    std::thread_local! {
        pub static KILLED: std::cell::RefCell<Vec<(usize, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn dead(_scene: usize, _source_id: u32) -> bool {
        false
    }
    pub fn killed(scene: usize, source_id: u32) {
        KILLED.with(|k| k.borrow_mut().push((scene, source_id)));
    }
}
mod actor_persistence_table {
    // Hardware-free world's fixture placements. The shipping table comes from
    // the original source and is validated by the cooker independently.
    pub const PERSISTENT_ACTORS: &[hk_sim::PersistentActor] = &[
        (0, 62546, 16 | hk_sim::SEMI_PERSISTENT),
        (0, 62547, 16 | hk_sim::SEMI_PERSISTENT),
        (1, 62546, 17),
    ];
}
#[path = "../../../game/src/actor_persistence.rs"]
mod actor_persistence;
/// A waves arena with one fixture scene (30): the real module links the cooked
/// table, so this holds the table's own shape with a small arena in it. Two
/// waves, of one member and of two, and one removed enemy among the standing.
mod battle_waves {
    pub struct Arena {
        pub scene: u16,
        pub trigger: [i32; 4],
        pub sizes: &'static [u8],
    }
    pub const REMOVED: u8 = 0x80;
    pub const ARENAS: &[Arena] = &[Arena {
        scene: 30,
        trigger: [
            8 * hk_sim::ONE,
            -2 * hk_sim::ONE,
            20 * hk_sim::ONE,
            6 * hk_sim::ONE,
        ],
        sizes: &[1, 2],
    }];
    pub const MEMBERS: &[(u16, u32, u8)] = &[
        (30, 9001, REMOVED),
        (30, 9003, 1),
        (30, 9004, 2),
        (30, 9005, 2),
    ];
    pub fn arena(scene: usize) -> Option<&'static Arena> {
        ARENAS.iter().find(|a| a.scene as usize == scene)
    }
    pub fn members(scene: usize) -> &'static [(u16, u32, u8)] {
        let first = MEMBERS.partition_point(|m| (m.0 as usize) < scene);
        let len = MEMBERS[first..]
            .iter()
            .take_while(|m| m.0 as usize == scene)
            .count();
        &MEMBERS[first..first + len]
    }
    fn word(scene: usize, source_id: u32) -> u8 {
        members(scene)
            .iter()
            .find(|m| m.1 == source_id)
            .map_or(0, |m| m.2)
    }
    pub fn wave_of(scene: usize, source_id: u32) -> u8 {
        word(scene, source_id) & 7
    }
    pub fn removed(scene: usize, source_id: u32) -> bool {
        word(scene, source_id) & REMOVED != 0
    }
}
mod modules {
    pub const FALSE_KNIGHT: usize = 0;
    pub const MAWLEK: usize = 1;
    pub const HUSKS: usize = 2;
    pub const VENGEFLY: usize = 3;
    pub const GRUZZER: usize = 4;
    pub const FSM3_CRAWLER3: psx_math::Mask64 = psx_math::Mask64::EMPTY;
    pub const FSM3_GRUZZER3: psx_math::Mask64 = psx_math::Mask64::EMPTY;
    pub const FSM3_VENGEFLY3: psx_math::Mask64 = psx_math::Mask64::EMPTY;
    pub const ACTOR_FSM: usize = 15;
    pub const FSM_FAMILY_TREES: [psx_math::Mask64; 1] = [psx_math::Mask64::EMPTY];
    pub const CRAWLER: usize = 17;
    pub const ART_FSM_STATE: usize = 16;
    pub fn fsm_state_block() -> Option<*mut u8> {
        None
    }
    pub const BALDUR: usize = 5;
    pub const ASPID: usize = 6;
    pub const HATCHER: usize = 7;
    pub const BLOCKER: usize = 8;
    pub const PIGEON: usize = 9;
    pub const FSM3_AIM: usize = 28;
    pub const CLIMBER: usize = 10;
    pub const GRUZ_MOTHER: usize = 11;
    pub const ACID_FLYER: usize = 12;
    pub const MOSQUITO: usize = 13;
    pub const MOSS_WALKER: usize = 14;
    pub const MOSS_CHARGER: usize = 18;
    pub const FAT_FLY: usize = 19;
    pub const MOSS_KNIGHT: usize = 20;
    pub const MEGA_MOSS_CHARGER: usize = 21;
    pub const MEGA_MOSS_CORPSE: usize = 29;
    std::thread_local! {
        pub static HUSKS_MISSING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
        pub static AIM_MISSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub fn require(k: usize) -> bool {
        if k == FSM3_AIM {
            return !AIM_MISSING.with(|missing| missing.get());
        }
        if k == HUSKS {
            return HUSKS_MISSING.with(|missing| match missing.get() {
                None => true,
                Some(n) => {
                    missing.set(Some(n + 1));
                    false
                }
            });
        }
        true
    }
    pub fn require_all(_m: psx_math::Mask64) -> bool {
        true
    }
}
/// `game/src/actor_bank.rs` without a bank: no frame carries the marker, and no draw key is a bank part.
mod actor_bank {
    pub const KEY_BASE: u16 = u16::MAX;
    pub fn marker() -> u16 {
        u16::MAX
    }
    pub fn frame_sprite(b: [i32; 4]) -> (usize, [i32; 4]) {
        (0, b)
    }
    pub struct Piece {
        pub key: u16,
        pub clut: u16,
        pub width: u8,
        pub height: u8,
        pub bounds: [i32; 4],
    }
    pub fn pieces(_: usize, _: impl FnMut(Piece)) -> bool {
        false
    }
    pub fn draw_piece(_: u16, _: u16, _: u8, _: u8, _: [(i16, i16); 4], _: u8, _: u8) {}
}
mod disc {
    #[derive(Clone, Copy)]
    pub struct Located {
        _key: [u16; 3],
        _rect: [i32; 4],
    }
    impl Located {
        pub const NONE: Self = Located {
            _key: [0; 3],
            _rect: [0; 4],
        };
    }
}
#[allow(clippy::all, unexpected_cfgs)] // game source, linted with the game
#[path = "../../../game/src/clash.rs"]
mod clash;
#[path = "../../../game/src/enemies.rs"]
mod enemies;
/// The one placement every fixture that does not need its own stands at.
// Main damage polygons from data/params.rs. Tink is a child of each nail.
const NAIL_POLYGONS: [&[[i32; 2]]; 4] = [
    &[[-134010, 53067], [-201635, 9815], [-214901, -45742], [-176280, -74695], [-8494, -96083], [170, 77543]],
    &[[-95027, 62842], [-191630, 24618], [-212760, -35961], [-169699, -78717], [-25009, -93190], [-14810, 73048]],
    &[[-35461, 177569], [35539, 179486], [81530, 107043], [86556, -36474], [-96875, -34235], [-80812, 102004]],
    &[[104733, -53318], [92992, -177737], [53804, -240240], [-22486, -242287], [-68375, -165546], [-91410, -50758]],
];
const PLACEMENT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 12546,
    x: 0,
    y: ONE,
    initial_direction: -1,
    random_start_direction: false,
    start_alert: false,
    start_right: false,
    rotation_q16: 0,
    state: 0,
    journal: hk_sim::NO_JOURNAL,
};
const SPEC: ActorSpec = ActorSpec {
    controller: ActorController::Crawler { recoil_steps: 8 },
    bounds: [-ONE / 2, -ONE, ONE / 2, 0],
    health: EnemyParams {
        health: 8,
        contact_damage: 1,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 4 * ONE,
        turn_ticks: 10,
        turn_cooldown_ticks: 60,
    },
    walk_clip: 0,
    turn_clip: 0,
    corpse: None,
    recoil_speed: 15 * ONE,
    recoil_ticks: 10,
    dream_soul: 0,
    infected: true,
};
fn region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-20 * ONE, -5 * ONE, 20 * ONE, 20 * ONE],
        collision_bounds: [-23 * ONE, -10 * ONE, 23 * ONE, 25 * ONE],
        actors: &[(PLACEMENT, &SPEC)],
    }
}
fn room() -> Vec<u8> {
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, 1, 1, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for n in [0i32, -ONE / 2, -ONE, ONE / 2, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u32, 1, 12 * 65536, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [-20 * ONE, 0, 20 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
/// The same actor frame spread over a 2x2 rectangle of 64x64 animation slots,
/// sized like Crossroads_47's Stag: 91x89 pixels is 64+27 across by 64+25 down.
/// Its world box is the one `room()` gives the single-slot frame, so the two
/// fixtures have to project to the same rectangle.
fn tiled_room() -> Vec<u8> {
    let tiles = [(64u16, 64u16), (27, 64), (64, 25), (27, 25)];
    let mut offsets = Vec::new();
    let mut stream = 0usize;
    for &(w, h) in tiles.iter() {
        offsets.push(stream);
        // Atlas.pack pads each streamed row to a word and each texture to four.
        stream += ((((w as usize + 3) & !3) / 2) * h as usize).next_multiple_of(4);
    }
    let mut b = Vec::from(*b"HKROOM02");
    for n in [0u32, tiles.len() as u32, 0, 1, 1, 1, stream as u32, 0] {
        b.extend(n.to_le_bytes());
    }
    for (i, &(w, h)) in tiles.iter().enumerate() {
        // Only the frame's first tile carries the grid, in the two fields a
        // streamed texture never uses for a VRAM origin.
        let (u, v) = if i == 0 { (2u16, 2) } else { (0, 0) };
        for n in [hk_format::STREAMED_PAGE, u, v, w, h, i as u16] {
            b.extend(n.to_le_bytes());
        }
        b.extend((offsets[i] as u32).to_le_bytes());
    }
    for n in [0i32, -ONE / 2, -ONE, ONE / 2, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u32, 1, 12 * 65536, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [-20 * ONE, 0, 20 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 * tiles.len() + stream, 0);
    b
}
fn submitted(
    w: &enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
) -> Vec<(usize, [(i16, i16); 4])> {
    render::QUADS.with(|q| q.borrow_mut().clear());
    w.prepare_draws(r, room, (0, 0)).draw();
    render::QUADS.with(|q| q.borrow().clone())
}
fn span(quad: &[(i16, i16); 4]) -> (i16, i16, i16, i16) {
    (
        quad.iter().map(|v| v.0).min().unwrap(),
        quad.iter().map(|v| v.1).min().unwrap(),
        quad.iter().map(|v| v.0).max().unwrap(),
        quad.iter().map(|v| v.1).max().unwrap(),
    )
}
#[test]
fn an_actor_frame_past_one_slot_draws_and_keys_every_tile() {
    let plain = room();
    let tiled = tiled_room();
    let one = hk_format::Room::parse(&plain).unwrap();
    let many = hk_format::Room::parse(&tiled).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    w.sync_region(&r);
    // Every tile is its own animation key, in the consecutive order the cooker
    // emits, so the cache is asked for all four rather than the first.
    let mut needed = [0u16; 8];
    let mut len = 0;
    w.prepare_draws(&r, &many, (0, 0))
        .append_needed(&mut needed, &mut len);
    assert_eq!(len, 4);
    assert_eq!(&needed[..4], &[0, 1, 2, 3]);
    let whole = submitted(&w, &r, &one);
    let tiles = submitted(&w, &r, &many);
    assert_eq!(whole.len(), 1);
    assert_eq!(tiles.len(), 4);
    assert_eq!(tiles.iter().map(|t| t.0).collect::<Vec<_>>(), [0, 1, 2, 3]);
    let (x0, y0, x1, y1) = span(&whole[0].1);
    let spans: Vec<_> = tiles.iter().map(|t| span(&t.1)).collect();
    // The union is the quad the single-slot frame draws: a tiled actor covers
    // the same rectangle, not only its top-left corner.
    assert_eq!(spans.iter().map(|s| s.0).min(), Some(x0));
    assert_eq!(spans.iter().map(|s| s.1).min(), Some(y0));
    assert_eq!(spans.iter().map(|s| s.2).max(), Some(x1));
    assert_eq!(spans.iter().map(|s| s.3).max(), Some(y1));
    // Neighbours meet on one coordinate, so no seam gaps or overdraws. Art row
    // 0 is the top of the box, and the atlas faces left, so tile 0 is the
    // screen's top-left for this actor's facing.
    assert_eq!(spans[0].2, spans[1].0);
    assert_eq!(spans[2].2, spans[3].0);
    assert_eq!(spans[0].3, spans[2].1);
    assert_eq!(spans[1].3, spans[3].1);
    // The split follows the texels, 64 of 91 across and 64 of 89 down, to
    // within the pixel the projection rounds: this fixture's box is only about
    // fourteen screen pixels wide, so the cut lands on a rounding boundary.
    // hk-format's own tests hold the world-box split exactly.
    assert!((spans[0].2 - x0 - (x1 - x0) * 64 / 91).abs() <= 1);
    assert!((spans[0].3 - y0 - (y1 - y0) * 64 / 89).abs() <= 1);
    for s in spans.iter() {
        assert!(s.2 > s.0 && s.3 > s.1, "degenerate tile quad {s:?}");
    }
}
#[test]
fn a_tile_outside_the_view_costs_neither_a_quad_nor_a_key() {
    let tiled = tiled_room();
    let many = hk_format::Room::parse(&tiled).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    w.sync_region(&r);
    let mut whole = w.prepare_draws(&r, &many, (0, 0));
    let mut needed = [0u16; 8];
    let mut len = 0;
    whole.append_needed(&mut needed, &mut len);
    assert_eq!(len, 4);
    // A frame whose slots are all taken leaves the tiles that found none out, and goes on.
    let (mut full, mut taken) = ([0xfff0u16, 0xfff1, 0], 2);
    let mut crowded = w.prepare_draws(&r, &many, (0, 0));
    crowded.append_needed(&mut full, &mut taken);
    render::QUADS.with(|q| q.borrow_mut().clear());
    crowded.draw();
    assert_eq!((taken, render::QUADS.with(|q| q.borrow().len())), (3, 1));
    // Far enough that the actor leaves the view entirely: no tile survives, so
    // a distant tiled actor holds none of the twenty slots.
    let mut gone = w.prepare_draws(&r, &many, (300 * ONE, 0));
    let mut needed = [0u16; 8];
    let mut len = 0;
    gone.append_needed(&mut needed, &mut len);
    assert_eq!(len, 0);
    assert_eq!(gone.draw(), 0);
}
/// The tick's attack list as the guest gathers it (`hero_attacks` in main.rs),
/// with the nail as its only possible entry, at the live damage.
fn slash(n: &Nail, polygons: [&[[i32; 2]]; 4], p: &Player, settings: cheats::Settings) -> HeroAttacks {
    let mut attacks = HeroAttacks::new();
    let damage = settings.params().nail_damage;
    if let Some(hit) = HeroHit::nail(n, no_attack(), polygons, p, damage) {
        attacks.push(hit);
    }
    attacks
}
fn no_attack() -> AttackParams {
    AttackParams {
        duration: 20,
        cooldown: 24,
        alternate_reset: 30,
        hit_start: 1,
        hit_end: 8,
        ..AttackParams::ZERO
    }
}
fn tick(
    w: &mut enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
    p: &mut Player,
    v: &mut Vitals,
    n: &Nail,
) -> enemies::Events {
    let attacks = slash(n, [&[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, ONE], [-ONE, ONE]]; 4], p, cheats::Settings::new());
    w.tick(
        r,
        room,
        &mut world::State,
        p,
        v,
        &attacks,
        &mut NailResponse::new(),
        cheats::Settings::new(),
        [0, 0, -2496922],
        |_| panic!("Crawler emitted Runner event"),
        |_, _, _, _| None,
    )
}
#[test]
fn walk_probes_keep_unloaded_values_and_match_cross_scene_lookups() {
    const CLIMBER: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        source_id: 5145,
        x: 3 * ONE,
        ..PLACEMENT
    };
    let mut w = enemies::EnemyWorld::new();
    w.sync_region(&region());
    w.sync_region(&world::Region {
        scene: 2,
        actors: &[(CLIMBER, &SPEC)],
        ..region()
    });
    let expected = [w.actor_state(0, 12546).unwrap(), w.actor_state(2, 5145).unwrap()];
    let read = || unsafe {
        [
            (enemies::HK_CRAWLER_X, enemies::HK_CRAWLER_Y, enemies::HK_CRAWLER_HP as i16),
            (enemies::HK_CLIMBER_X, enemies::HK_CLIMBER_Y, enemies::HK_CLIMBER_HP as i16),
        ]
    };
    w.publish_walk_words(2, 0, 0);
    assert_eq!(read(), expected);
    w.reset_scene(0);
    w.reset_scene(2);
    w.publish_walk_words(3, 0, 0);
    assert_eq!(read(), expected);
}

#[test]
fn grid_swap_keeps_position_and_dead_health_until_scene_reset() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    let moved = w.actor_state(0, 12546).unwrap();
    assert!(moved.0 < 0);
    let empty = world::Region {
        scene: 0,
        bounds: r.bounds,
        collision_bounds: r.collision_bounds,
        actors: &[],
    };
    w.sync_region(&empty);
    w.sync_region(&r);
    assert_eq!(w.actor_state(0, 12546).unwrap(), moved);
    p.x = moved.0;
    p.y = ONE;
    n.active = true;
    n.age = 1;
    assert_eq!(tick(&mut w, &r, &room, &mut p, &mut v, &n).hits, 1);
    w.take_geo_deaths(0, |_, _, _| panic!("Living actor paid Geo"));
    n.active = false;
    for _ in 0..12 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    p.x = w.actor_state(0, 12546).unwrap().0;
    n.active = true;
    assert_eq!(tick(&mut w, &r, &room, &mut p, &mut v, &n).kills, 1);
    assert_eq!(v.soul, 22);
    let mut payouts = Vec::new();
    w.take_geo_deaths(1, |_, _, _| panic!("Wrong scene paid Geo"));
    w.take_geo_deaths(0, |_, _, _| false); // A full emitter must remain retryable.
    w.take_geo_deaths(0, |id, x, y| {
        payouts.push((id, x, y));
        true
    });
    assert_eq!(payouts.len(), 1);
    assert_eq!(payouts[0].0, PLACEMENT.source_id);
    w.sync_region(&r);
    w.take_geo_deaths(0, |_, _, _| panic!("Grid swap paid the same death twice"));
    assert!(w.actor_state(0, 12546).unwrap().2 <= 0);
    w.reset_scene(0);
    w.sync_region(&r);
    assert_eq!(w.actor_state(0, 12546), Some((PLACEMENT.x, PLACEMENT.y, 8)));
    w.take_geo_deaths(0, |_, _, _| panic!("New living actor paid Geo"));
}
#[test]
fn contact_is_debounced_and_unloaded_collision_freezes_position() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    assert_eq!(
        tick(&mut w, &r, &room, &mut p, &mut v, &n).hurt,
        Hurt::Recoiling
    );
    assert_eq!(
        tick(&mut w, &r, &room, &mut p, &mut v, &n).hurt,
        Hurt::Ignored
    );
    assert_eq!(v.health, 4);
    let before = w.actor_state(0, 12546);
    let remote = world::Region {
        scene: 0,
        bounds: [100 * ONE, 0, 120 * ONE, 20 * ONE],
        collision_bounds: [97 * ONE, -5 * ONE, 123 * ONE, 25 * ONE],
        actors: &[(PLACEMENT, &SPEC)],
    };
    for _ in 0..60 {
        tick(&mut w, &remote, &room, &mut p, &mut v, &n);
    }
    assert_eq!(w.actor_state(0, 12546), before);
}
#[test]
fn visible_working_set_culls_remote_actor_without_fixed_point_overflow() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    w.sync_region(&r);
    let mut needed = [0u16; 8];
    let mut len = 1;
    let mut batch = w.prepare_draws(&r, &room, (0, 0));
    batch.append_needed(&mut needed, &mut len);
    assert_eq!(len, 1);
    assert_eq!(batch.draw(), 1);
    let remote = w.prepare_draws(&r, &room, (300 * ONE, 0));
    assert_eq!(remote.draw(), 0);
}

#[test]
fn static_spike_accepts_downslash_only_with_active_source_polygon() {
    let r = region();
    let mut p = Player::spawn(0, ONE);
    let mut n = Nail::new();
    let mut response = NailResponse::new();
    let poly: &[[i32; 2]] = &[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, 0], [-ONE, 0]];
    n.active = true;
    n.age = 1;
    n.kind = 0;
    let attacks = slash(&n, [poly; 4], &p, cheats::Settings::new());
    assert!(!enemies::pogo_contact(&r, &world::State, &mut p, &attacks, &mut response));
    n.kind = 3;
    let attacks = slash(&n, [poly; 4], &p, cheats::Settings::new());
    assert!(enemies::pogo_contact(&r, &world::State, &mut p, &attacks, &mut response));
    assert_eq!(response.bounce_left, 15);
    n.age = 9;
    let attacks = slash(&n, [poly; 4], &p, cheats::Settings::new());
    assert!(!enemies::pogo_contact(&r, &world::State, &mut p, &attacks, &mut response));
}

#[test]
fn actor_outside_activation_grid_still_moves_and_contacts_in_collision_apron() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region();
    r.bounds = [ONE, -5 * ONE, 20 * ONE, 20 * ONE];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    assert_eq!(
        tick(&mut w, &r, &room, &mut p, &mut v, &Nail::new()).hurt,
        Hurt::Recoiling
    );
    assert!(w.actor_state(0, 12546).unwrap().0 < 0);
    assert_eq!(v.health, 4);
}

#[test]
fn spawn_overlap_waits_for_resident_terrain_and_never_repeats_on_grid_swap() {
    const OVERLAPPING_SPEC: ActorSpec = ActorSpec {
        dream_soul: 0,
        infected: true,
        ..SPEC
    };
    const OVERLAPPING: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        y: ONE - ONE / 8,
        ..PLACEMENT
    };
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region();
    r.actors = &[(OVERLAPPING, &OVERLAPPING_SPEC)];
    let remote = world::Region {
        collision_bounds: [97 * ONE, -5 * ONE, 123 * ONE, 25 * ONE],
        ..r
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    tick(&mut w, &remote, &floor, &mut p, &mut v, &n);
    assert_eq!(
        w.actor_state(0, PLACEMENT.source_id).unwrap().1,
        OVERLAPPING.y
    );
    tick(&mut w, &r, &floor, &mut p, &mut v, &n);
    assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().1, ONE + 983);
    // A new grid's intersecting edge must not trigger the initial placement
    // correction again. Ordinary movement retains the existing sweep rules.
    let mut changed = room();
    let edge_offset = 40 + 16 + 20 + 16;
    for offset in [4, 12] {
        changed[edge_offset + offset..edge_offset + offset + 4]
            .copy_from_slice(&(ONE / 4).to_le_bytes());
    }
    let changed = hk_format::Room::parse(&changed).unwrap();
    w.sync_region(&remote);
    w.sync_region(&r);
    tick(&mut w, &r, &changed, &mut p, &mut v, &n);
    assert!(w.actor_state(0, PLACEMENT.source_id).unwrap().1 < ONE);
}

#[test]
fn crawler_only_scene_never_requires_the_husks_module() {
    modules::HUSKS_MISSING.with(|missing| {
        missing.set(Some(0));
        falling_crawler_keeps_contact_clearance_while_patrolling_a_level_floor();
        assert_eq!(missing.take(), Some(0));
    });
}

#[test]
fn falling_crawler_keeps_contact_clearance_while_patrolling_a_level_floor() {
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    for _ in 0..60 {
        tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
        assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().1, ONE + 983);
    }
    assert!(w.actor_state(0, PLACEMENT.source_id).unwrap().0 < -ONE);
    assert_eq!(v.health, 5);
}

#[test]
fn source_death_is_seated_dead_without_second_loot_and_rest_restores_only_semi() {
    actor_persistence::killed(0, 62546);
    assert!(actor_persistence::dead(0, 62547), "original identity aliases share a death");
    actor_persistence::killed(1, 62546);
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    const SAVED: hk_sim::ActorPlacement = hk_sim::ActorPlacement { source_id: 62546, ..PLACEMENT };
    let mut r = region(); r.actors = &[(SAVED, &SPEC)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    for _ in 0..30 {
        let e = tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
        assert_eq!((e.hurt, e.kills), (Hurt::Ignored, 0));
    }
    assert_eq!(w.actor_state(0, 62546).unwrap().2, 0);
    w.take_geo_deaths(0, |_, _, _| panic!("restored death paid Geo twice"));
    persist::clear_semi_actor_deaths();
    assert!(!actor_persistence::dead(0, 62546));
    assert!(actor_persistence::dead(1, 62546));
    w.reset_scene(0);
    w.sync_region(&r);
    assert_eq!(w.actor_state(0, 62546).unwrap().2, 8);
}

#[test]
fn crawler_recoil_uses_eight_authored_fixed_sweeps_at_each_display_phase() {
    const STILL: ActorSpec = ActorSpec { walk: WalkParams { speed: 0, ..SPEC.walk }, ..SPEC };
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    for phase in 0..6 {
        let mut r = region(); r.actors = &[(PLACEMENT, &STILL)];
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(10 * ONE, ONE);
        let mut v = Vitals::new(VITAL_PARAMS);
        for _ in 0..phase { tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new()); }
        p.x = 0; p.facing = 1;
        let mut nail = Nail::new(); nail.active = true; nail.age = 1;
        assert_eq!(tick(&mut w, &r, &floor, &mut p, &mut v, &nail).hits, 1);
        p.x = 10 * ONE;
        let mut previous = w.actor_state(0, PLACEMENT.source_id).unwrap().0;
        let start = previous;
        let mut sweeps = 0;
        for _ in 0..12 {
            tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
            let x = w.actor_state(0, PLACEMENT.source_id).unwrap().0;
            let dx = x - previous;
            assert!(dx == 0 || dx == 15 * ONE / 50, "unexpected recoil displacement {dx}, display phase {phase}");
            sweeps += usize::from(dx != 0);
            previous = x;
        }
        assert_eq!(sweeps, 8, "phase {phase}");
        assert_eq!(previous - start, 8 * (15 * ONE / 50));
    }
}

#[test]
fn crawler_fixed_recoil_sweeps_stop_at_original_terrain_instead_of_crossing_it() {
    const STILL: ActorSpec = ActorSpec { walk: WalkParams { speed: 0, ..SPEC.walk }, ..SPEC };
    let mut bytes = room();
    bytes[28..32].copy_from_slice(&2u32.to_le_bytes());
    let wall: Vec<_> = [ONE, 2 * ONE, ONE, 0].into_iter().flat_map(i32::to_le_bytes).collect();
    bytes.splice(108..108, wall);
    let terrain = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region(); r.actors = &[(PLACEMENT, &STILL)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE); p.facing = 1;
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut nail = Nail::new(); nail.active = true; nail.age = 1;
    assert_eq!(tick(&mut w, &r, &terrain, &mut p, &mut v, &nail).hits, 1);
    p.x = 10 * ONE;
    for _ in 0..12 {
        tick(&mut w, &r, &terrain, &mut p, &mut v, &Nail::new());
        let x = w.actor_state(0, PLACEMENT.source_id).unwrap().0;
        assert!((0..=ONE / 2).contains(&x), "recoil crossed authored wall: {x}");
    }
    assert!(w.actor_state(0, PLACEMENT.source_id).unwrap().0 > 0);
}

#[test]
fn ordinary_nail_kill_is_restored_dead_after_leaving_and_reentering() {
    const SAVED: hk_sim::ActorPlacement = hk_sim::ActorPlacement { source_id: 62546, ..PLACEMENT };
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region(); r.actors = &[(SAVED, &SPEC)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    tick(&mut w, &r, &floor, &mut p, &mut v, &n);
    let mut kills = 0;
    for _ in 0..8 {
        p.x = w.actor_state(0, SAVED.source_id).unwrap().0;
        p.y = ONE;
        n.active = true; n.age = 1;
        kills += tick(&mut w, &r, &floor, &mut p, &mut v, &n).kills;
        n.active = false;
        for _ in 0..12 { tick(&mut w, &r, &floor, &mut p, &mut v, &n); }
        if kills != 0 { break; }
    }
    assert_eq!(kills, 1);
    assert!(actor_persistence::dead(0, SAVED.source_id));
    w.reset_scene(0);
    w.sync_region(&r);
    assert_eq!(w.actor_state(0, SAVED.source_id).unwrap().2, 0);
    w.take_geo_deaths(0, |_, _, _| panic!("reentry duplicated a paid kill"));
}

#[test]
fn unresolved_initial_geometry_suspends_without_retry_until_scene_reset() {
    const EMBEDDED: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
        // Keep the nearest correction upward with the contact clearance too;
        // half-height was a tie that depended on a zero-clearance body.
        y: ONE * 3 / 4,
        ..PLACEMENT
    };
    let mut bytes = room();
    bytes[28..32].copy_from_slice(&40u32.to_le_bytes());
    let edge_offset = 40 + 16 + 20 + 16;
    let mut edges = Vec::new();
    for y in -20..20 {
        for n in [-20 * ONE, y * ONE / 4, 20 * ONE, y * ONE / 4] {
            edges.extend(n.to_le_bytes());
        }
    }
    bytes.splice(edge_offset..edge_offset + 16, edges);
    let dense = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region();
    r.actors = &[(EMBEDDED, &SPEC)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    tick(&mut w, &r, &dense, &mut p, &mut v, &n);
    assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().1, EMBEDDED.y);
    let clear = room();
    let clear = hk_format::Room::parse(&clear).unwrap();
    for _ in 0..5 {
        tick(&mut w, &r, &clear, &mut p, &mut v, &n);
    }
    assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().1, EMBEDDED.y);
    w.reset_scene(0);
    tick(&mut w, &r, &clear, &mut p, &mut v, &n);
    assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().1, ONE + 983);
}

#[test]
fn lethal_hit_replaces_live_actor_with_persistent_nondamaging_source_corpse() {
    const WITH_CORPSE: ActorSpec = ActorSpec {
        health: EnemyParams {
            health: 5,
            ..SPEC.health
        },
        corpse: Some(&CorpseSpec {
            air_clip: 0,
            land_clip: 0,
            bounds: SPEC.bounds,
            spawn_offset: [0, ONE / 2],
            bounce_factor: 19661,
            fling_speed: 15 * hk_sim::ONE,
            gravity: 48 * hk_sim::ONE,
            breaker: false,
            smash_bounces: 0,
            remove_after_land: 0,
            hold_ticks: 0,
        }),
        ..SPEC
    };
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = world::Region {
        actors: &[(PLACEMENT, &WITH_CORPSE)],
        ..region()
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    n.active = true;
    n.age = 1;
    let hit = tick(&mut w, &r, &room, &mut p, &mut v, &n);
    assert_eq!((hit.hits, hit.kills), (1, 1));
    assert_eq!(hit.hurt, Hurt::Ignored);
    assert_eq!(world::DEATHS.with(|v| v.borrow().len()), 1);
    assert_eq!(world::DEATHS.with(|v| v.borrow()[0].0), 12546);
    assert_eq!(w.prepare_draws(&r, &room, (0, 2 * ONE)).draw(), 1);
    n.active = false;
    for _ in 0..300 {
        assert_eq!(
            tick(&mut w, &r, &room, &mut p, &mut v, &n).hurt,
            Hurt::Ignored
        );
    }
    assert_eq!(world::DEATHS.with(|v| v.borrow().len()), 1);
    w.sync_region(&world::Region {
        bounds: [0, 0, ONE, ONE],
        ..r
    });
    assert_eq!(w.prepare_draws(&r, &room, (0, 2 * ONE)).draw(), 1);
    assert_eq!(v.soul, 11);
    assert_eq!(v.health, 5);
    w.reset_scene(0);
    w.sync_region(&r);
    assert_eq!(w.actor_state(0, 12546).unwrap().2, 5);
}

/// `HealthManager.TakeDamage` does not ask what landed: a fireball's kill leaves the corpse and the particles a slash's
/// does, its hit throws a survivor back along its flight, and only the nail fills the SOUL.
#[test]
fn a_fireball_throws_back_what_it_hurts_and_leaves_the_corpse_of_what_it_kills() {
    const WITH_CORPSE: ActorSpec = ActorSpec {
        health: EnemyParams {
            health: 25,
            ..SPEC.health
        },
        corpse: Some(&CorpseSpec {
            air_clip: 0,
            land_clip: 0,
            bounds: SPEC.bounds,
            spawn_offset: [0, 0],
            bounce_factor: 0,
            fling_speed: 15 * ONE,
            gravity: 48 * ONE,
            breaker: false,
            smash_bounces: 0,
            remove_after_land: 0,
            hold_ticks: 0,
        }),
        ..SPEC
    };
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = world::Region {
        actors: &[(PLACEMENT, &WITH_CORPSE)],
        ..region()
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut step = |w: &mut enemies::EnemyWorld, ball: bool| {
        let mut attacks = slash(&Nail::new(), [&[[0; 2]; 3]; 4], &p, cheats::Settings::new());
        if ball {
            let everywhere = [-50 * ONE, -50 * ONE, 50 * ONE, 50 * ONE];
            attacks.push(HeroHit::spell_box(hk_sim::hero_attack::Source::Fireball, everywhere, 15, -1));
        }
        w.tick(
            &r,
            &room,
            &mut world::State,
            &mut p,
            &mut v,
            &attacks,
            &mut NailResponse::new(),
            cheats::Settings::new(),
            [0, 2 * ONE, -2496922],
            |_| {},
            |_, _, _, _| None,
        )
    };
    let e = step(&mut w, true);
    assert_eq!((e.hits, e.kills), (1, 0));
    let before = w.actor_state(0, 12546).unwrap().0;
    step(&mut w, false);
    let after = w.actor_state(0, 12546).unwrap().0;
    assert!(after < before, "thrown to the left, {before} to {after}");
    for _ in 0..60 {
        step(&mut w, false);
    }
    let e = step(&mut w, true);
    assert_eq!((e.hits, e.kills), (1, 1));
    assert_eq!(world::DEATHS.with(|v| v.borrow().len()), 1);
    assert_eq!(w.prepare_draws(&r, &room, (0, 2 * ONE)).draw(), 1, "the corpse shows");
    assert_eq!(v.soul, 0);
}

/// Source Egg Sac (level81:4050): hp 20, no Rigidbody2D, no DamageHero and no
/// Recoil, so it holds its authored transform above the floor and answers only
/// the nail. Its corpse holds one clip for 84 ticks, then plays the other.
const EGG_SAC_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 4050,
    x: 3 * ONE,
    y: 5 * ONE,
    ..PLACEMENT
};
const EGG_SAC: ActorSpec = ActorSpec {
    controller: ActorController::Static { idle_clip: 0 },
    health: EnemyParams {
        health: 20,
        contact_damage: 0,
        ..SPEC.health
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    corpse: Some(&CorpseSpec {
        air_clip: 0,
        land_clip: 0,
        bounds: [0; 4],
        spawn_offset: [0, 0],
        bounce_factor: 0,
        fling_speed: 0,
        gravity: 0,
        breaker: false,
        smash_bounces: 0,
        remove_after_land: 14,
        hold_ticks: 84,
    }),
    recoil_speed: 0,
    recoil_ticks: 0,
    ..SPEC
};
#[test]
fn a_nail_hit_flashes_the_actor_and_the_flash_fades_out() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = world::Region {
        actors: &[(EGG_SAC_AT, &EGG_SAC)],
        ..region()
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(EGG_SAC_AT.x, EGG_SAC_AT.y);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    for _ in 0..30 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    let flashes = || render::FLASHES.with(|f| core::mem::take(&mut *f.borrow_mut()));
    w.prepare_draws(&r, &room, (0, 0)).draw();
    assert!(flashes().is_empty(), "no flash before a hit");
    n.active = true;
    n.age = 1;
    assert_eq!(tick(&mut w, &r, &room, &mut p, &mut v, &n).hits, 1);
    n.active = false;
    w.prepare_draws(&r, &room, (0, 0)).draw();
    // SpriteFlash.flashInfected: 0.9 * (1, 0.31, 0) at full strength.
    assert_eq!(
        flashes().iter().map(|f| f.1).collect::<Vec<_>>(),
        [(115, 36, 0)]
    );
    let mut last = (115, 36, 0);
    for _ in 0..15 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
        w.prepare_draws(&r, &room, (0, 0)).draw();
        let tint = flashes()[0].1;
        assert!(tint.0 < last.0, "the flash fades every tick");
        last = tint;
    }
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    w.prepare_draws(&r, &room, (0, 0)).draw();
    assert!(flashes().is_empty(), "the flash is over after 16 ticks");
}

#[test]
fn static_actor_never_falls_or_hurts_and_its_corpse_bursts_where_it_stood() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = world::Region {
        actors: &[(EGG_SAC_AT, &EGG_SAC)],
        ..region()
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(EGG_SAC_AT.x, EGG_SAC_AT.y);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    for _ in 0..120 {
        assert_eq!(
            tick(&mut w, &r, &room, &mut p, &mut v, &n).hurt,
            Hurt::Ignored
        );
    }
    // Four units above the fixture floor, overlapping the Knight the whole time.
    assert_eq!(
        w.actor_state(0, EGG_SAC_AT.source_id),
        Some((EGG_SAC_AT.x, EGG_SAC_AT.y, 20))
    );
    assert_eq!(v.health, 5);
    assert_eq!(w.prepare_draws(&r, &room, (0, 0)).draw(), 1);
    for round in 0..4 {
        n.active = true;
        n.age = 1;
        let events = tick(&mut w, &r, &room, &mut p, &mut v, &n);
        assert_eq!((events.hits, events.kills), (1, u16::from(round == 3)));
        n.active = false;
        if round < 3 {
            for _ in 0..12 {
                tick(&mut w, &r, &room, &mut p, &mut v, &n);
            }
        }
    }
    assert_eq!(w.actor_state(0, EGG_SAC_AT.source_id).unwrap().2, 0);
    assert_eq!(world::DEATHS.with(|v| v.borrow().len()), 1);
    for _ in 0..97 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
        assert_eq!(w.prepare_draws(&r, &room, (0, 0)).draw(), 1);
    }
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    assert_eq!(w.prepare_draws(&r, &room, (0, 0)).draw(), 0);
}

#[test]
fn cheat_nail_and_contact_protection_use_actual_enemy_runtime() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    for enabled in [false, true] {
        let settings = cheats::Settings {
            invincible: enabled,
            max_nail: enabled,
            ..cheats::Settings::new()
        };
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(0, ONE);
        let mut v = Vitals::new(VITAL_PARAMS);
        let mut n = Nail::new();
        let polygons = [&[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, ONE], [-ONE, ONE]][..]; 4];
        let attacks = slash(&n, polygons, &p, settings);
        let hit = w.tick(
            &r,
            &room,
            &mut world::State,
            &mut p,
            &mut v,
            &attacks,
            &mut NailResponse::new(),
            settings,
            [0, 0, -2496922],
            |_| panic!("Crawler event"),
            |_, _, _, _| None,
        );
        assert_eq!(
            hit.hurt,
            if enabled {
                Hurt::Ignored
            } else {
                Hurt::Recoiling
            }
        );
        assert_eq!(v.health, if enabled { 5 } else { 4 });
        p.x = w.actor_state(0, PLACEMENT.source_id).unwrap().0;
        n.active = true;
        n.age = 1;
        let attacks = slash(&n, polygons, &p, settings);
        let hit = w.tick(
            &r,
            &room,
            &mut world::State,
            &mut p,
            &mut v,
            &attacks,
            &mut NailResponse::new(),
            settings,
            [0, 0, -2496922],
            |_| panic!("Crawler event"),
            |_, _, _, _| None,
        );
        assert_eq!(hit.hits, 1);
        assert_eq!(hit.kills, u16::from(enabled));
        assert_eq!(
            w.actor_state(0, PLACEMENT.source_id).unwrap().2,
            if enabled { -13 } else { 3 }
        );
    }
}

#[test]
fn resident_actor_view_matches_unpartitioned_patrol_across_knight_apron() {
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let complete = region();
    let narrow = world::Region {
        bounds: [-ONE, -5 * ONE, ONE, 20 * ONE],
        collision_bounds: [-2 * ONE, -10 * ONE, 2 * ONE, 25 * ONE],
        ..region()
    };
    let mut expected = enemies::EnemyWorld::new();
    let mut actual = enemies::EnemyWorld::new();
    let mut p = Player::spawn(15 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut farthest = 0;
    for _ in 0..600 {
        tick(
            &mut expected,
            &complete,
            &floor,
            &mut p,
            &mut v,
            &Nail::new(),
        );
        actual.tick(
            &narrow,
            &floor,
            &mut world::State,
            &mut p,
            &mut v,
            &HeroAttacks::new(),
            &mut NailResponse::new(),
            cheats::Settings::new(),
            [0, 0, -2496922],
            |_| panic!("Crawler event"),
            |scene, x, y, _| {
                assert_eq!(scene, 0);
                assert!(world::contains(complete.collision_bounds, x, y));
                Some((complete, hk_format::Room::parse(&bytes).unwrap()))
            },
        );
        assert_eq!(
            actual.actor_state(0, PLACEMENT.source_id),
            expected.actor_state(0, PLACEMENT.source_id)
        );
        farthest = farthest.max(actual.actor_state(0, PLACEMENT.source_id).unwrap().0.abs());
    }
    assert!(farthest > 10 * ONE);
}

#[test]
fn unrelated_scene_view_cannot_activate_suspended_actor() {
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let foreign = world::Region {
        scene: 1,
        ..region()
    };
    let mut current = region();
    current.bounds = [100 * ONE, 0, 120 * ONE, 20 * ONE];
    current.collision_bounds = current.bounds;
    let mut actors = enemies::EnemyWorld::new();
    actors.tick(
        &current,
        &floor,
        &mut world::State,
        &mut Player::spawn(10 * ONE, ONE),
        &mut Vitals::new(VITAL_PARAMS),
        &HeroAttacks::new(),
        &mut NailResponse::new(),
        cheats::Settings::new(),
        [0, 0, -2496922],
        |_| panic!("Crawler event"),
        |_, _, _, _| Some((foreign, hk_format::Room::parse(&bytes).unwrap())),
    );
    assert_eq!(
        actors.actor_state(0, PLACEMENT.source_id),
        Some((PLACEMENT.x, PLACEMENT.y, 8))
    );
}

#[test]
fn oversized_actor_terrain_retains_exact_direct_fallback() {
    let bytes = room();
    let small = hk_format::Room::parse(&bytes).unwrap();
    let mut large = bytes.clone();
    large[28..32].copy_from_slice(&129u32.to_le_bytes());
    let edge: Vec<u8> = small.edge(0).iter().flat_map(|v| v.to_le_bytes()).collect();
    large.splice(92..108, edge.repeat(129));
    let big = hk_format::Room::parse(&large).unwrap();
    let r = region();
    let mut a = enemies::EnemyWorld::new();
    let mut b = enemies::EnemyWorld::new();
    let mut p = Player::spawn(15 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    for _ in 0..600 {
        tick(&mut a, &r, &small, &mut p, &mut v, &Nail::new());
        tick(&mut b, &r, &big, &mut p, &mut v, &Nail::new());
        assert_eq!(
            a.actor_state(0, PLACEMENT.source_id),
            b.actor_state(0, PLACEMENT.source_id)
        );
    }
}

/// Source False Knight (`level48:40`) and the `Battle Scene` trigger that starts
/// its fight. The authored transform hangs it inside the ceiling slab above the
/// arena, so the fixture places it in the air and expects nothing to happen to
/// it until the hero crosses the trigger.
const FALSE_KNIGHT: ActorSpec = ActorSpec {
    controller: ActorController::FalseKnight {
        jump_antic_clip: 2,
        land_clip: 3,
        stun_opened_clip: 4,
        attack_clip: 5,
        trigger: [-2 * ONE, -ONE, 2 * ONE, 10 * ONE],
        // `FK Barrel Summon` hangs well above the arena floor in the source, so
        // the fixture drops barrels from above the boss's own spawn height.
        barrel_clip: 6,
        barrel_spawn_y: 22 * ONE,
    },
    // Asymmetric on purpose: a symmetric box would hide which way it faces.
    bounds: [-ONE, -2 * ONE, ONE / 2, 0],
    health: EnemyParams {
        health: 65,
        contact_damage: 1,
        evasion_ticks: 15,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 10,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 1,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 0,
    ..SPEC
};
/// `Turn L` writes the source scale -1.3, which the cook takes the absolute of,
/// so the one authored placement, which faces left, starts at +1 here.
const FALSE_KNIGHT_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 100040,
    x: 0,
    y: 8 * ONE,
    initial_direction: 1,
    ..PLACEMENT
};
/// Wide enough that the fight's own jumps stay inside one collision view: the
/// slam leaps up to eighteen units past the hero.
fn boss_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-60 * ONE, -5 * ONE, 60 * ONE, 40 * ONE],
        collision_bounds: [-64 * ONE, -10 * ONE, 64 * ONE, 44 * ONE],
        actors: &[(FALSE_KNIGHT_AT, &FALSE_KNIGHT)],
    }
}
/// The six cooked clips over six textures, plus the barrel's own one-frame
/// clip, so which one is playing is read off what was submitted rather than
/// guessed from a quad count.
const BOSS_CLIPS: u32 = 7;
fn boss_room() -> Vec<u8> {
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, BOSS_CLIPS, 0, BOSS_CLIPS, BOSS_CLIPS, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for texture in 0..BOSS_CLIPS as u16 {
        for n in [0u16, texture * 8, 0, 8, 8, texture] {
            b.extend(n.to_le_bytes());
        }
        b.extend(0u32.to_le_bytes());
    }
    for texture in 0..BOSS_CLIPS as i32 {
        for n in [texture, -ONE, -2 * ONE, ONE / 2, 0] {
            b.extend(n.to_le_bytes());
        }
    }
    // Idle loops (wrap 0); the other five play once (wrap 2), as the source
    // library declares them. One frame each names the clip in a draw.
    for start in 0..BOSS_CLIPS {
        for n in [start, 1, 12 * 65536, if start == 0 { 0 } else { 2 }] {
            b.extend(n.to_le_bytes());
        }
    }
    for n in [-60 * ONE, 0, 60 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 * BOSS_CLIPS as usize + 32768, 0);
    b
}
/// One swing and its recovery frame, with the hero parked on the boss so that
/// both the body box and the exposed Head box are inside the nail polygon. A
/// fresh `Vitals` each tick because the Hitter would otherwise kill the
/// five-mask harness hero long before the fight ends; the fight is what is
/// under test, not how survivable it is.
fn swing(
    w: &mut enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
    p: &mut Player,
    n: &mut Nail,
) -> enemies::Events {
    let (x, y, _) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
    p.x = x;
    p.y = y + ONE;
    n.active = true;
    n.age = 1;
    let events = tick(w, r, room, p, &mut Vitals::new(VITAL_PARAMS), n);
    n.active = false;
    tick(w, r, room, p, &mut Vitals::new(VITAL_PARAMS), n);
    events
}
#[test]
fn nothing_of_the_boss_runs_until_the_hero_crosses_the_battle_trigger() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = boss_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    // `Dormant` runs no solver: the body holds the authored transform, and it
    // is not drawn either, because the source hides it inside the ceiling slab.
    assert_eq!(
        w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap(),
        (0, 8 * ONE, 65)
    );
    assert!(submitted(&w, &r, &room).is_empty());
    // `Detect` -> `Start`: BATTLE START, and `Start Fall` drops it.
    p.x = 0;
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    // Body bottom is two units below the transform, so a boss standing on the
    // fixture floor at y 0 rests at y 2.
    let (_, y, health) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
    assert_eq!(y, 2 * ONE);
    assert_eq!(health, 65);
    assert_eq!(
        submitted(&w, &r, &room).len(),
        1,
        "it is drawn once it has dropped"
    );
}
#[test]
fn the_body_staggers_at_zero_instead_of_dying_and_opens_its_armour() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = boss_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    // Thirteen five-damage hits empty a 65 hp body. `Check Health` answers zero
    // with SetHP 65 and STUN, so it never dies and never stops being drawn.
    let mut opened = false;
    for _ in 0..500 {
        let events = swing(&mut w, &r, &room, &mut p, &mut n);
        assert_eq!(events.kills, 0, "the body is not killable");
        assert!(w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap().2 > 0);
        if submitted(&w, &r, &room).iter().any(|(id, _)| *id == 4) {
            opened = true;
            break;
        }
    }
    assert!(
        opened,
        "the stagger reaches `Opened` and shows the exposed head"
    );
}
#[test]
fn three_conversions_take_it_through_the_death_sequence() {
    complete_false_knight(false);
}

#[test]
fn crossing_views_during_all_three_conversions_never_rearms_the_gates() {
    complete_false_knight(true);
}

fn complete_false_knight(cross_views: bool) {
    boss_effects::take();
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let mut r = boss_region();
    // Two banks carry the same source placement. The fixture's view key
    // includes the list address. Keep them in one array so an optimized
    // build cannot coalesce the two identical constants.
    static BANKS: [[(hk_sim::ActorPlacement, &ActorSpec); 1]; 2] = [[(FALSE_KNIGHT_AT, &FALSE_KNIGHT)]; 2];
    if cross_views {
        r.actors = &BANKS[0];
    }
    let cross = |step: usize, r: &mut world::Region, w: &mut enemies::EnemyWorld| {
        if cross_views && step % 47 == 0 {
            let key = world::actors_key(r);
            let before = w.actor_state(0, FALSE_KNIGHT_AT.source_id);
            r.actors = if std::ptr::eq(&BANKS[0][..], r.actors) { &BANKS[1] } else { &BANKS[0] };
            assert_ne!(world::actors_key(r), key);
            w.sync_region(r);
            assert_eq!(w.actor_state(0, FALSE_KNIGHT_AT.source_id), before);
        }
    };
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    // A player who punishes the stagger and then backs off, rather than the
    // impossible one that swings every other tick forever: the armour closing
    // holds fire for the 700 ticks a rage takes. That is not politeness, it is
    // what makes the fight finish at all. The source body is damageable during
    // its rage, so a hero who can stand inside the boss and keep hitting it
    // empties the 65 hp again before the eighth slam, `Check Health` staggers it
    // out of `Rage Check`, and the branch that reads `Stunned Amount >= 3` is
    // never reached however many conversions the player wins.
    let mut hits = 0u32;
    let mut died = false;
    let mut was_open = false;
    let mut hold = 0u32;
    for step in 0..30000 {
        cross(step, &mut r, &mut w);
        let (x, y, _) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
        // The camera follows the boss so the open-armour clip is never culled.
        render::QUADS.with(|q| q.borrow_mut().clear());
        w.prepare_draws(&r, &room, (x, y)).draw();
        let open = render::QUADS.with(|q| q.borrow().iter().any(|(id, _)| *id == 4));
        if was_open && !open {
            hold = 700;
        }
        was_open = open;
        if hold == 0 {
            p.x = x;
            p.y = y + ONE;
            n.active = true;
            n.age = 1;
        }
        hold = hold.saturating_sub(1);
        let events = tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        n.active = false;
        assert_eq!(events.kills, 0, "neither HealthManager reports a kill");
        hits += events.hits as u32;
        // `Decrement Battle Enemies` and then the HealthManager death event the
        // arena has been waiting on. The boss pays no Geo, but this drain is
        // where a dead actor's death event surfaces.
        w.take_geo_deaths(0, |_, _, _| {
            died = true;
            true
        });
        if died {
            break;
        }
    }
    assert!(died, "the fight never reached the death event");
    let effects = boss_effects::take();
    let steam = effects.split(|&event| event != "rumble medium").map(|run| run.len()).max();
    assert_eq!(steam, Some(240), "180 steam ticks and 60 ready ticks");
    // Three staggers converted: 13 body hits and 8 head hits each, at least.
    assert!(
        hits >= 63,
        "the fight took {hits} nail hits, which is too few to have run"
    );
    // The route counters are one process-wide set and the other boss cases in
    // this file run beside this one, so what holds here is what interference
    // can only add to, plus the relation between two of them. Their exact
    // values belong to a replay, which is the whole reason they exist.
    unsafe {
        assert!(enemies::HK_FK_TRIGGERED >= 1 && enemies::HK_FK_DROPPED >= 1);
        assert!(
            enemies::HK_FK_CONVERSIONS >= 3,
            "three phases, from three emptied Heads"
        );
        // The last exposure empties the Head too, and only the 450-tick tail
        // after it counts as a death, so a route can tell the two apart.
        assert!(enemies::HK_FK_DEATHS >= 1);
        assert!(
            enemies::HK_FK_STAGGERS >= enemies::HK_FK_CONVERSIONS,
            "every converted phase cost a stagger first"
        );
    }
    // `End Wait` writes `Activated` before its two-second wait and then sends
    // BG OPEN. Both have to have happened by the time the gates reopen.
    for step in 0..hk_sim::boss::END_WAIT_TICKS + 2 {
        cross(step as usize, &mut r, &mut w);
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
    }
    assert_eq!(
        persist::get(persist::Kind::BattleScene, 0, 0),
        Some(1),
        "a won arena has to persist, or a reload re-arms it"
    );
    assert!(
        persist::player(persist::FALSE_KNIGHT_DEFEATED),
        "and the boss's own death writes falseKnightDefeated"
    );
    let events = battle_gates::EVENTS.with(|e| e.borrow().clone());
    assert_eq!(events.first(), Some(&("placement", 0)));
    assert!(events.contains(&("close", 0)), "the trigger shuts the room");
    assert_eq!(events.last(), Some(&("open", 0)), "and the win reopens it");
    // Floor Crack? on the final slam and Floor Break on the death jump
    // belong to this gate log too. Neither transition may be repeated.
    assert_eq!(events, [("placement", 0), ("close", 0), ("crack", 0), ("break", 0), ("open", 0)]);
}

/// The reload the whole of `Battle Control`'s `Init` branch exists for: the same
/// room, entered with the persisted bool set, must place its gates open and
/// never fight again however long the hero stands in the trigger.
#[test]
fn a_persisted_arena_quick_opens_its_gates_and_refuses_to_fight() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = boss_region();
    persist::set(persist::Kind::BattleScene, 0, 0, 1);
    persist::set_player(persist::FALSE_KNIGHT_FIRST_PLOP);
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    // Standing in the trigger from the first tick, which is the worst case: a
    // hero who reloads inside the curtain must not re-arm the fight.
    for _ in 0..600 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(
        battle_gates::EVENTS.with(|e| e.borrow().clone()),
        vec![("quick open", 0)]
    );
    // Still hanging in the ceiling slab at its authored transform, undrawn.
    assert_eq!(
        w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap(),
        (0, 8 * ONE, 65)
    );
    assert!(submitted(&w, &r, &room).is_empty());
}

/// The one thing that proves the shake and the two voices are wired rather than
/// merely present: `camera::request`, `audio::boss_land` and `audio::boss_swing`
/// have no other caller in the guest, so if this arm is dropped the guest still
/// builds, every other case here still passes, and the fight goes silent.
#[test]
fn the_fight_reaches_the_camera_and_the_spu() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = boss_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert!(
        boss_effects::take().is_empty(),
        "`Dormant` sends nothing at all"
    );
    // `Start Fall` shakes as the body is released from the ceiling slab, with
    // the ceiling breaking on the scene voice, and `State 2` lands it with
    // AverageShake over the landing voice and `Rubble End`'s heavy landing.
    p.x = 0;
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(
        boss_effects::take(),
        vec![
            "shake big",
            "scene voice",
            "shake average",
            "land voice",
            "scene voice"
        ]
    );
    let mut log: Vec<&'static str> = Vec::new();
    let slam = |log: &[&'static str]| {
        log.windows(2)
            .any(|pair| pair == ["swing voice", "shake big"])
    };
    for _ in 0..4000 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        log.extend(boss_effects::take());
        if slam(&log) {
            break;
        }
    }
    assert!(
        log.contains(&"shake kill"),
        "a launch sends EnemyKillShake: {log:?}"
    );
    assert!(
        log.contains(&"land voice"),
        "and a landing plays its own voice: {log:?}"
    );
    // `S Attack` swings and `Slam` shakes eight ticks later. The jump attack
    // fires the same two the other way round, so this order is the slam's.
    assert!(slam(&log), "the slam has to reach the camera: {log:?}");
}

/// `FK Barrel Summon`, end to end: the boss sends SUMMON, the summoner spaces
/// the burst out, and each `Falling Barrel` falls from the summoner's own y
/// until terrain or the hero ends it.
///
/// Driven through a real fight rather than by poking the pool, because the
/// thing worth proving is that the phase tables reach the summoner at all: in
/// phase one both barrel tables are [0, 0] and nothing may fall, and the rage
/// that follows the first conversion asks for the whole pool.
#[test]
fn the_fight_drops_barrels_the_hero_can_be_hit_by() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = boss_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut n = Nail::new();
    // The barrel's own clip, which is the only way to tell one from the boss in
    // a submitted frame: boss_room gives clip k the texture k.
    let barrel_texture = 6usize;
    let barrels = |w: &enemies::EnemyWorld, x: i32, y: i32| {
        render::QUADS.with(|q| q.borrow_mut().clear());
        w.prepare_draws(&r, &room, (x, y)).draw();
        render::QUADS.with(|q| {
            q.borrow()
                .iter()
                .filter(|(id, _)| *id == barrel_texture)
                .map(|(_, quad)| span(quad).1)
                .collect::<Vec<_>>()
        })
    };
    for _ in 0..120 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
    }
    assert!(barrels(&w, 0, 0).is_empty(), "the entrance summons nothing");

    let mut was_open = false;
    let mut hold = 0u32;
    let mut fell = Vec::new();
    let mut hurt_in_the_air = 0u32;
    let mut phase_one_barrels = 0u32;
    let mut conversions = 0u32;
    for _ in 0..30000 {
        let (x, y, _) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
        render::QUADS.with(|q| q.borrow_mut().clear());
        w.prepare_draws(&r, &room, (x, y)).draw();
        let open = render::QUADS.with(|q| q.borrow().iter().any(|(id, _)| *id == 4));
        if was_open && !open {
            hold = 700;
            conversions += 1;
        }
        was_open = open;
        if hold == 0 {
            p.x = x;
            p.y = y + ONE;
            n.active = true;
            n.age = 1;
        } else {
            // Ten units above the arena floor and in the middle of the summon
            // span, which is out of reach of the body box and of the Hitter's
            // eight units and leaves a falling barrel as the only thing that
            // can touch the hero.
            p.x = hk_sim::false_knight::RAGE_POINT_X;
            p.y = 12 * ONE;
        }
        hold = hold.saturating_sub(1);
        let events = tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        n.active = false;
        let seen = barrels(&w, x, y);
        if conversions == 0 {
            phase_one_barrels += seen.len() as u32;
        }
        if !seen.is_empty() {
            fell.push(seen);
        }
        if hold > 0 && events.hurt != Hurt::Ignored {
            hurt_in_the_air += 1;
        }
        if conversions >= 2 {
            break;
        }
    }
    assert_eq!(
        phase_one_barrels, 0,
        "JUMP_BARRELS[0] and SLAM_BARRELS[0] are both [0,0]: phase one drops nothing"
    );
    assert!(
        fell.len() > 60,
        "the rage asks for the whole pool; saw {} frames with a barrel",
        fell.len()
    );
    // `Falling Barrel` is a dynamic body under gravity 0.325 and nothing pushes
    // it sideways, so every barrel's screen y only ever increases.
    let highest = fell
        .iter()
        .map(|ys| *ys.iter().min().unwrap())
        .min()
        .unwrap();
    let lowest = fell
        .iter()
        .map(|ys| *ys.iter().max().unwrap())
        .max()
        .unwrap();
    assert!(
        lowest > highest,
        "the barrels never fell: {highest}..{lowest}"
    );
    assert!(
        hurt_in_the_air > 0,
        "no barrel reached a hero parked in the middle of the summon span"
    );
    // A barrel's box is a trigger, so terrain ends it rather than stopping it,
    // and the pool has to come back or the next burst evicts a live barrel.
    for _ in 0..600 {
        let (x, y, _) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
        p.x = x;
        p.y = y + ONE;
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        let _ = barrels(&w, x, y);
    }
    let (x, y, _) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
    assert!(
        barrels(&w, x, y).is_empty(),
        "every barrel of the burst reached the floor"
    );
}

/// What the barrel costs in static RAM, which is the budget this port is
/// tightest on: `.hkpsx/build.json` reports 11,556 unallocated bytes before the
/// reserved stack, and `game/src/audio.rs` `include_bytes!`s the sound bank out
/// of the same figure. Every field below is a fixed-width integer, so the
/// native layout here is the MIPS layout.
///
/// The barrel art is not in this: it rides the scene pack, which is read from
/// disc into the scene arena, and `pack_scenes::scene_arena_bytes` sizes that
/// arena from the largest scene, which is Tutorial_01 rather than Crossroads_10.
#[test]
fn the_barrel_pool_is_paid_for_in_padding_and_twenty_bytes() {
    use core::mem::size_of;
    // `Shot` before the barrel rode the same pool, field for field, and after.
    #[allow(dead_code)]
    struct ShotBefore {
        scene: u8,
        x: i32,
        y: i32,
        vx: i32,
        vy: i32,
        animation_tick: u32,
        impact: bool,
        shot_clip: u16,
        impact_clip: u16,
    }
    #[allow(dead_code)]
    struct ShotAfter {
        scene: u8,
        x: i32,
        y: i32,
        vx: i32,
        vy: i32,
        animation_tick: u32,
        impact: bool,
        barrel: bool,
        shot_clip: u16,
        impact_clip: u16,
    }
    // The pool costs nothing: `barrel` is a second bool beside `impact`, and
    // `Option` still has a bool's niche to put its discriminant in.
    assert_eq!(size_of::<ShotAfter>(), size_of::<ShotBefore>());
    assert_eq!(
        size_of::<[Option<ShotAfter>; 8]>(),
        size_of::<[Option<ShotBefore>; 8]>()
    );
    // The held SUMMON costs four bytes on the boss runtime and none in
    // `EnemyWorld`, because `Runtime` is sized by a larger variant than the
    // False Knight's. Measured rather than argued: without this pair a later
    // field would grow the boss runtime past that variant in silence.
    #[allow(dead_code)]
    struct BossBefore {
        controller: hk_sim::false_knight::FalseKnight,
        arena: hk_sim::boss::Arena,
        head: ActorHealth,
        animation_tick: u32,
        clip: hk_sim::false_knight::Clip,
        vx: i32,
        gravity: i32,
        kinematic: bool,
        hitter: bool,
        contact_damage: u16,
        separated: bool,
    }
    #[allow(dead_code)]
    struct BossAfter {
        controller: hk_sim::false_knight::FalseKnight,
        arena: hk_sim::boss::Arena,
        head: ActorHealth,
        animation_tick: u32,
        clip: hk_sim::false_knight::Clip,
        vx: i32,
        gravity: i32,
        kinematic: bool,
        hitter: bool,
        contact_damage: u16,
        summon: u8,
        separated: bool,
    }
    assert!(size_of::<BossAfter>() - size_of::<BossBefore>() <= 4);
    // What the summoner itself costs, once for the whole world rather than per
    // actor slot, which is why it lives on `EnemyWorld` and not on the boss.
    assert_eq!(
        size_of::<hk_sim::false_knight::Summon>() + size_of::<Option<(u8, i32, u16)>>(),
        20
    );
    // 5,856 with the standing Sentry, 6,112 with the whole fight, 6,136 with
    // the barrels. Asserted as a ceiling rather than an equality because other
    // controllers share this type; docs/FALSE_KNIGHT.md carries the reading.
    // 6,904 with each actor's cached view box (24 bytes a slot, which this
    // test did not see while the stand-in `disc::Located` was empty), 7,208
    // with the per-slot placement table (a u8 and a spec reference a slot; the
    // reference is 8 bytes here and 4 on the guest, which pays 168).
    // 7,464 with the Head's clip and the Death Head's slide on the boss runtime,
    // eight bytes on the widest variant and so eight a slot. 7,592 with the two
    // `Shockwave Wave` slots, 64 bytes each, once on the world. 8,264 with the
    // shot pool at 32 slots (28 bytes each) so Brooding Mawlek's 25-shot spit
    // is on screen whole; main.rs's frame grew by the same 672 on the guest.
    // 8,320 with the waves arena's `Battle Control` (56 bytes, once on the world):
    // the order of the fight, four seats for the wave's members and a word of rng.
    assert!(
        size_of::<enemies::EnemyWorld>() <= 8320,
        "EnemyWorld is {} bytes of the 11,556 unallocated in build.json",
        size_of::<enemies::EnemyWorld>()
    );
}

/// Source Crossroads_11_alt Blocker (`level50:4585`), which is the placement
/// that can sleep. It stands where the fixture's floor is, faces right because
/// its transform is mirrored, and deals no contact damage at all: the source
/// object carries no `DamageHero`, which is why the hero can stand on it.
const BLOCKER: ActorSpec = ActorSpec {
    controller: ActorController::Blocker {
        // Idle and Closed are the shared slots; these six are `Clip::slot`
        // order, and the last two belong to the pooled `Shot Mawlek`.
        clips: [2, 3, 4, 5, 6, 7],
        shot_clip: 8,
        impact_clip: 9,
        sleeps: true,
    },
    // The source body box, which is also its `Terrain Block`.
    bounds: [-128000, -145408, 54272, 61440],
    health: EnemyParams {
        health: 60,
        contact_damage: 0,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 1,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 0,
    ..SPEC
};
const BLOCKER_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 504585,
    x: 0,
    y: 4 * ONE,
    initial_direction: 1,
    ..PLACEMENT
};
fn blocker_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-20 * ONE, -5 * ONE, 20 * ONE, 20 * ONE],
        collision_bounds: [-23 * ONE, -10 * ONE, 23 * ONE, 25 * ONE],
        actors: &[(BLOCKER_AT, &BLOCKER)],
    }
}
/// A room carrying the Blocker's ten clips at their source frame counts and
/// rates, because the controller leaves five of its states on clip completion
/// and completion is measured off these numbers.
fn blocker_room() -> Vec<u8> {
    // (frames, fps, wrap): Idle and Closed loop, the rest play once, and the
    // last two are `Shot Mawlek`'s own Idle and Impact.
    let clips: [(u32, u32, u32); 10] = [
        (7, 12, 0),
        (1, 30, 0),
        (4, 15, 2),
        (2, 15, 2),
        (4, 15, 2),
        (3, 15, 2),
        (4, 15, 2),
        (7, 12, 2),
        (4, 20, 0),
        (6, 20, 2),
    ];
    clip_room(clips)
}

fn clip_room<const N: usize>(clips: [(u32, u32, u32); N]) -> Vec<u8> {
    let frames = clips.iter().map(|clip| clip.0).max().unwrap();
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, frames, clips.len() as u32, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for _ in 0..frames {
        for n in [0i32, -ONE / 2, -ONE, ONE / 2, 0] {
            b.extend(n.to_le_bytes());
        }
    }
    for (count, fps, wrap) in clips {
        for n in [0u32, count, fps * 65536, wrap] {
            b.extend(n.to_le_bytes());
        }
    }
    for n in [-20 * ONE, 0, 20 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
/// The whole Blocker cycle through the real runtime: the shell, the nail, the
/// shot and the fact that none of it ever moves the body.
///
/// The hero stands inside `Alert Range New` and outside `Attack Range`, which
/// is the only band where the Blocker opens and stays open. Those two boxes are
/// `hk_sim::blocker` constants, so this fixture is also what proves the
/// recognizer's geometry and the runtime's agree.
#[test]
fn a_blocker_opens_for_the_hero_shuts_underneath_and_lobs_one_goop() {
    let bytes = blocker_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = blocker_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    // Out of every box: the shell stays up, so the nail is blocked outright.
    let mut far = Player::spawn(-18 * ONE, 4 * ONE);
    n.active = true;
    n.age = 1;
    for _ in 0..3 {
        let events = tick(&mut w, &r, &room, &mut far, &mut v, &n);
        assert_eq!(
            events.hits, 0,
            "a shut Blocker takes no damage from anywhere"
        );
    }
    n.active = false;
    assert_eq!(w.actor_state(0, 504585), Some((0, 4 * ONE, 60)));
    // Inside the alert band and clear of the attack box underneath it.
    let mut hero = Player::spawn(10 * ONE, 4 * ONE);
    let mut fired = None;
    for t in 0..240u32 {
        tick(&mut w, &r, &room, &mut hero, &mut v, &n);
        let quads = submitted(&w, &r, &room);
        // The Blocker's own quad is always there; a second one is the shot.
        assert!(!quads.is_empty(), "the Blocker always draws");
        if quads.len() > 1 && fired.is_none() {
            fired = Some(t);
        }
    }
    let fired = fired.expect("the Blocker lobs a goop within four seconds");
    // `Open` is sixteen ticks and `Shoot Antic` twelve, with a WaitRandom of
    // 48..72 between them, so the first shot cannot beat this and the whole
    // chain has to have run for it to arrive at all.
    assert!((29..=101).contains(&fired), "first shot at tick {fired}");
    // Which gravity the pool gave it is `blocker_goop_arcs_over_where_an_aspid_shot_would_not`
    // in `enemies`; this fixture only proves one came out.
    // Nothing above moved the body.
    assert_eq!(
        w.actor_state(0, 504585).map(|s| (s.0, s.1)),
        Some((0, 4 * ONE))
    );
    let mut hit = Nail::new();
    hit.active = true;
    hit.age = 1;
    // Walk underneath: `Attack Range` reaches 6.5 units to its right, so the
    // shell comes up and the nail cannot touch it from that side at all.
    let mut under = Player::spawn(ONE, 4 * ONE);
    for _ in 0..40 {
        tick(&mut w, &r, &room, &mut under, &mut v, &n);
    }
    let mut blocked = 0;
    for _ in 0..3 {
        blocked += tick(&mut w, &r, &room, &mut under, &mut v, &hit).hits;
    }
    assert_eq!(
        blocked, 0,
        "a shut Blocker blocks every direction, the pogo included"
    );
    // Past it on the left, where `Attack Range` stops 2.475 units out. `Closed`
    // watches only that box, so it opens again even though the hero is now
    // behind `Alert Range New` as well, and there the nail reaches it. That
    // narrow left-hand window is the whole of the Blocker's melee surface.
    let mut behind = Player::spawn(-28 * ONE / 10, 4 * ONE);
    for _ in 0..40 {
        tick(&mut w, &r, &room, &mut behind, &mut v, &n);
    }
    let mut landed = 0;
    for _ in 0..3 {
        landed += tick(&mut w, &r, &room, &mut behind, &mut v, &hit).hits;
    }
    assert_eq!(landed, 1, "an opened Blocker answers the nail from behind");
    assert_eq!(w.actor_state(0, 504585), Some((0, 4 * ONE, 55)));
}

/// Source Fungus1_01 Pigeon (`level128:7965`). One hit point, no contact
/// damage, no corpse, and a collider that is a trigger rather than a body, so
/// the hero walks through it and it walks through the floor.
const PIGEON: ActorSpec = ActorSpec {
    // `Idle 01` and `Fly` are the shared slots; these two are `Clip::slot`
    // order, which is `Idle 02` then `Idle 03`.
    controller: ActorController::Pigeon { clips: [2, 3], spawn_range: 0 },
    // The source trigger box, measured off the placement at its 0.8 scale.
    bounds: [-11600, 10813, 23724, 58327],
    health: EnemyParams {
        health: 1,
        contact_damage: 0,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 1,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 0,
    dream_soul: 0,
    infected: true,
};
const PIGEON_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 1287965,
    x: 0,
    y: 4 * ONE,
    initial_direction: -1,
    ..PLACEMENT
};
fn pigeon_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-20 * ONE, -5 * ONE, 20 * ONE, 20 * ONE],
        collision_bounds: [-23 * ONE, -10 * ONE, 23 * ONE, 25 * ONE],
        actors: &[(PIGEON_AT, &PIGEON)],
    }
}
/// A room carrying the family's four clips at their source frame counts, all
/// looping at 12 fps. The counts matter because `Set Frame` seeks into them.
fn pigeon_room() -> Vec<u8> {
    let clips: [(u32, u32, u32); 4] = [(67, 12, 0), (4, 12, 0), (41, 12, 0), (61, 12, 0)];
    let frames = 67;
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, frames, clips.len() as u32, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for _ in 0..frames {
        // The frame's world box, which `prepare_draws` mirrors by the facing.
        for n in [0i32, -11600, 10813, 23724, 58327] {
            b.extend(n.to_le_bytes());
        }
    }
    for (count, fps, wrap) in clips {
        for n in [0u32, count, fps * 65536, wrap] {
            b.extend(n.to_le_bytes());
        }
    }
    for n in [-20 * ONE, 0, 20 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
#[test]
fn lakeside_pigeons_use_their_own_delayed_distance_check() {
    const FIVE: ActorSpec = ActorSpec {
        controller: ActorController::Pigeon { clips: [2, 3], spawn_range: 5 },
        ..PIGEON
    };
    const TEN: ActorSpec = ActorSpec {
        controller: ActorController::Pigeon { clips: [2, 3], spawn_range: 10 },
        ..PIGEON
    };
    let bytes = pigeon_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let n = Nail::new();
    for (actors, remaining) in [
        (&[(PIGEON_AT, &FIVE)][..], 1),
        (&[(PIGEON_AT, &TEN)][..], 0),
    ] {
        let r = world::Region { actors, ..pigeon_region() };
        let mut w = enemies::EnemyWorld::new();
        let mut v = Vitals::new(VITAL_PARAMS);
        let mut player = Player::spawn(8 * ONE, 4 * ONE);
        tick(&mut w, &r, &room, &mut player, &mut v, &n);
        assert_eq!(submitted(&w, &r, &room).len(), 1);
        tick(&mut w, &r, &room, &mut player, &mut v, &n);
        assert_eq!(submitted(&w, &r, &room).len(), remaining);
    }
}

/// The whole of a Pigeon through the real runtime: it sits, the hero walking up
/// lifts it away from him, and the floor never touches it on the way.
///
/// The hero stands eight units off, which is outside the 5.072-unit `Hero
/// Range` circle `hk_sim::pigeon` carries, and then closes to two, which is
/// inside it. That circle is the constant `host/pigeon.py` proves each
/// placement's own child against, so this fixture is also what keeps the
/// recognizer's geometry and the runtime's the same number.
#[test]
fn a_pigeon_sits_until_the_hero_is_close_and_then_leaves_the_other_way() {
    let bytes = pigeon_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = pigeon_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    let before = v.health;
    // Outside the circle: it perches, draws, and never moves.
    let mut far = Player::spawn(8 * ONE, 4 * ONE);
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut far, &mut v, &n);
    }
    assert_eq!(w.actor_state(0, 1287965), Some((0, 4 * ONE, 1)));
    let perched = submitted(&w, &r, &room);
    assert_eq!(perched.len(), 1, "a perched bird is one quad");
    let facing_left = span(&perched[0].1);
    // Contact costs the hero nothing: the source object has no `DamageHero`.
    assert_eq!(v.health, before, "a Pigeon cannot hurt the hero");
    // Close in on the right. `CheckTargetDirection` answers that with `Left`.
    let mut near = Player::spawn(2 * ONE, 4 * ONE);
    tick(&mut w, &r, &room, &mut near, &mut v, &n);
    let (x, y, _) = w.actor_state(0, 1287965).expect("the bird is still seated");
    assert!(x < 0, "it leaves away from the hero, not towards him");
    // `Fly`'s `Translate` lifts it half a unit before the force does anything.
    assert!(y >= 4 * ONE + ONE / 2, "the takeoff lift is missing");
    // The mirror follows the flight direction, which reaches the drawn box.
    let flying = submitted(&w, &r, &room);
    assert_eq!(flying.len(), 1);
    assert_ne!(
        span(&flying[0].1),
        facing_left,
        "the flight mirror never reached the draw"
    );
    // It accelerates the whole way out, and the floor at y=0 never stops it:
    // its one collider is a trigger, so there is no body to solve.
    let mut last = x;
    let mut held = 0;
    for _ in 0..90 {
        tick(&mut w, &r, &room, &mut near, &mut v, &n);
        let (x, y, _) = w
            .actor_state(0, 1287965)
            .expect("still seated while it flies");
        assert!(x <= last, "it never turns round");
        assert!(
            y >= 4 * ONE + ONE / 2,
            "it never falls back through the floor"
        );
        if x == last {
            held += 1;
        }
        last = x;
    }
    assert!(
        last < -20 * ONE,
        "a second and a half should clear the room, reached {last}"
    );
    // Flying birds have no terrain solve. The flight clock continues
    // outside the collision bounds, until the source's Destroy state.
    assert_eq!(held, 0, "the bird froze outside the room");
    for _ in 90..=hk_sim::pigeon::LIFE_TICKS {
        tick(&mut w, &r, &room, &mut near, &mut v, &n);
    }
    assert!(submitted(&w, &r, &room).is_empty());
    assert_eq!(v.health, before);
}

/// One nail hit is the whole fight, and nothing is left behind afterwards.
#[test]
fn a_pigeon_dies_to_one_hit_and_leaves_no_corpse() {
    let bytes = pigeon_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = pigeon_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    // Standing in it, which is where a trigger body lets the hero stand.
    let mut hero = Player::spawn(0, 4 * ONE);
    let quiet = Nail::new();
    tick(&mut w, &r, &room, &mut hero, &mut v, &quiet);
    assert_eq!(submitted(&w, &r, &room).len(), 1);
    let events = tick(&mut w, &r, &room, &mut hero, &mut v, &nail);
    assert_eq!(
        (events.hits, events.kills),
        (1, 1),
        "one hit point is one hit"
    );
    // `EnemyDeathEffectsNoEffect` names no corpse prefab, so the body goes.
    assert!(
        submitted(&w, &r, &room).is_empty(),
        "a dead Pigeon leaves nothing"
    );
    for _ in 0..60 {
        let events = tick(&mut w, &r, &room, &mut hero, &mut v, &nail);
        assert_eq!(events.hits, 0, "there is nothing left to hit");
    }
    assert!(submitted(&w, &r, &room).is_empty());
}

/// Hornet's GP2 sighting (Fungus1_10 `Hornet Encounter GP2`): no body collider, so the spec box
/// is the empty one at her origin; `walk_clip` is Idle and `turn_clip` Run, and the extra slots
/// repeat Idle (host/actors.py).
const HORNET_GP2: ActorSpec = ActorSpec {
    controller: ActorController::HornetEncounter { sighting: 1, clips: [0, 0, 0] },
    bounds: [0; 4],
    health: EnemyParams {
        health: 1,
        contact_damage: 0,
        evasion_ticks: 12,
        invincible: true,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 1,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 0,
    dream_soul: 0,
    infected: true,
};
/// Authored at scale -1, which the placement writes as +1.
const HORNET_GP2_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 1391108,
    x: 0,
    y: 4 * ONE,
    initial_direction: 1,
    ..PLACEMENT
};
/// GP3 (Fungus1_30): her solid box at the authored scale -1, standing on the fixture's floor.
const HORNET_GP3: ActorSpec = ActorSpec {
    controller: ActorController::HornetEncounter { sighting: 2, clips: [2, 3, 0] },
    bounds: [-36899, -101376, 33656, 25950],
    turn_clip: 1,
    ..HORNET_GP2
};
const HORNET_GP3_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 1573957,
    x: 0,
    y: 101377,
    initial_direction: 1,
    ..PLACEMENT
};
fn hornet_region(actors: &'static [(hk_sim::ActorPlacement, &'static ActorSpec)]) -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-20 * ONE, -5 * ONE, 20 * ONE, 20 * ONE],
        collision_bounds: [-23 * ONE, -10 * ONE, 23 * ONE, 25 * ONE],
        actors,
    }
}
/// A room carrying her clips at their source counts (12 fps; Idle 6 loop, Run 8 loop, then GP3's
/// Jump Full 10, Soft Land 3 and Jump 4), and the floor at y = 0.
fn hornet_room() -> Vec<u8> {
    let clips: [(u32, u32, u32); 5] = [(6, 12, 0), (8, 12, 0), (3, 12, 2), (4, 12, 2), (10, 12, 1)];
    let frames = 10;
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, frames, clips.len() as u32, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for _ in 0..frames {
        for n in [0i32, -ONE / 2, -ONE, ONE / 2, ONE] {
            b.extend(n.to_le_bytes());
        }
    }
    for (count, fps, wrap) in clips {
        for n in [0u32, count, fps * 65536, wrap] {
            b.extend(n.to_le_bytes());
        }
    }
    for n in [-20 * ONE, 0, 20 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
fn hornet_greenpath() -> i32 {
    persist::int(player_data::HORNET_GREENPATH)
}
fn set_hornet_greenpath(value: i32) {
    persist::set_int(player_data::HORNET_GREENPATH, value)
}

/// GP2 through the real runtime: she stands until the Knight enters `Evade Range`, then runs left
/// at ten units a second, counts the sighting, and neither hurts him nor answers his nail.
#[test]
fn hornet_gp2_waits_then_runs_off_and_counts_two() {
    set_hornet_greenpath(0);
    let bytes = hornet_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = hornet_region(&[(HORNET_GP2_AT, &HORNET_GP2)]);
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let quiet = Nail::new();
    let before = v.health;
    // Left of her: outside the box, which at scale -1 stands to her right.
    let mut far = Player::spawn(-8 * ONE, 4 * ONE);
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    assert_eq!(w.actor_state(0, 1391108), Some((0, 4 * ONE, 1)));
    assert_eq!(submitted(&w, &r, &room).len(), 1, "she stands and draws");
    assert_eq!(hornet_greenpath(), 0);
    // Into the box, swinging: she leaves, and the nail finds nothing.
    let mut near = Player::spawn(5 * ONE, 4 * ONE);
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    let events = tick(&mut w, &r, &room, &mut near, &mut v, &nail);
    assert_eq!((events.hits, events.kills), (0, 0), "the nail passes through her");
    assert_eq!(hornet_greenpath(), 2, "`Leave` counts the sighting");
    let (x, y, _) = w.actor_state(0, 1391108).unwrap();
    assert_eq!((x, y), (-hk_sim::hornet_encounter::GP2_LEAVE_VX.abs() / 60, 4 * ONE));
    // Standing in her as she goes costs nothing either.
    let mut inside = Player::spawn(x, 4 * ONE);
    for _ in 0..60 {
        tick(&mut w, &r, &room, &mut inside, &mut v, &quiet);
    }
    assert_eq!(v.health, before, "no DamageHero");
    let (x, _, _) = w.actor_state(0, 1391108).unwrap();
    assert!(x <= -10 * ONE + ONE, "a second of running at 10 a second, reached {x}");
    // A later load of the room seats her gone: `Init`'s gate sees 2 > 1.
    let mut w = enemies::EnemyWorld::new();
    tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    assert!(submitted(&w, &r, &room).is_empty(), "a counted sighting does not come back");
    set_hornet_greenpath(0);
}

/// GP3: the jump lifts her off the floor, gravity brings her down onto it, `Soft Land` plays, and
/// `Jump Out` takes her straight up at 28 a second whatever gravity does.
#[test]
fn hornet_gp3_jumps_lands_on_the_floor_and_leaves_upwards() {
    set_hornet_greenpath(2);
    let bytes = hornet_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = hornet_region(&[(HORNET_GP3_AT, &HORNET_GP3)]);
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let quiet = Nail::new();
    let mut far = Player::spawn(-10 * ONE, 4 * ONE);
    for _ in 0..30 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    assert_eq!(w.actor_state(0, 1573957), Some((0, 101377, 1)), "she rests where she is authored");
    let mut near = Player::spawn(3 * ONE, 4 * ONE);
    tick(&mut w, &r, &room, &mut near, &mut v, &quiet);
    assert_eq!(hornet_greenpath(), 3);
    let mut peak = 0;
    let mut landed_at = None;
    for t in 0..120 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
        let (x, y, _) = w.actor_state(0, 1573957).unwrap();
        peak = peak.max(y);
        if t > 5 && landed_at.is_none() && y <= 101377 + ONE / 8 {
            landed_at = Some((t, x));
        }
    }
    // (7, 28) under 60 of gravity: about 6.5 units up and 6.5 across before she lands.
    assert!(peak > 101377 + 6 * ONE, "the jump's apex {peak}");
    let (t, x) = landed_at.expect("she lands on the floor");
    assert!((50..62).contains(&t), "airborne for {t} ticks");
    assert!((6 * ONE..7 * ONE).contains(&x), "landed at {x}");
    // The landing stopped her, and `Jump Out` then carries her up at 28 a second.
    for _ in 0..40 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    let (x2, y2, _) = w.actor_state(0, 1573957).unwrap();
    assert!((x2 - x).abs() <= ONE / 4, "x held after the landing: {x} to {x2}");
    assert!(y2 > 101377 + 4 * ONE, "Jump Out lifts her: {y2}");
    set_hornet_greenpath(0);
}

/// Gruz Mother at its cooked body box (host/false_knight_art.py's Gruz Mother
/// section: 3.52 x 1.52 at offset (0.148, -0.805), scale 1.25), serialized
/// invincible as the source is, with no DamageHero of its own.
const GRUZ: ActorSpec = ActorSpec {
    controller: ActorController::GruzMother,
    bounds: [-131840, -128000, 156160, -3840],
    health: EnemyParams {
        health: 90,
        contact_damage: 0,
        evasion_ticks: 12,
        invincible: true,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 0,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 0,
    dream_soul: 0,
    infected: true,
};
const GRUZ_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 4991,
    x: 0,
    y: 4 * ONE,
    ..PLACEMENT
};
/// The seven reserve flies under `Fly Spawn` at (0, -30), each a unit's
/// fraction off it the way the source scatters them.
const RESERVE: ActorSpec = ActorSpec {
    controller: ActorController::GruzzerReserve {
        origin: [0, -30 * ONE],
    },
    bounds: [-26624, -29696, 31744, 25600],
    health: EnemyParams {
        health: 8,
        contact_damage: 1,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 0,
    corpse: None,
    recoil_speed: 15 * ONE,
    recoil_ticks: 9,
    dream_soul: 0,
    infected: true,
};
const fn reserve(source_id: u32, dx: i32, dy: i32) -> (hk_sim::ActorPlacement, &'static ActorSpec) {
    (
        hk_sim::ActorPlacement {
            source_id,
            x: dx,
            y: -30 * ONE + dy,
            ..PLACEMENT
        },
        &RESERVE,
    )
}
const GRUZ_ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 8] = [
    (GRUZ_AT, &GRUZ),
    reserve(124, 19708, 21160),
    reserve(338, -23114, -78748),
    reserve(407, -59421, 203680),
    reserve(558, -62777, 9365),
    reserve(744, 13769, 267367),
    reserve(846, -76408, 100046),
    reserve(960, 27310, 126963),
];
fn gruz_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-60 * ONE, -5 * ONE, 60 * ONE, 40 * ONE],
        collision_bounds: [-64 * ONE, -10 * ONE, 64 * ONE, 44 * ONE],
        actors: &GRUZ_ACTORS,
    }
}
/// A wide floor at y 0 and a ceiling at y 16, so a slam has both to bounce
/// between and the burster lands wherever it is flung.
fn gruz_room() -> Vec<u8> {
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, 1, 1, 2, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for n in [0i32, -ONE / 2, -ONE, ONE / 2, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u32, 1, 12 * 65536, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [
        -60 * ONE,
        0,
        60 * ONE,
        0,
        60 * ONE,
        16 * ONE,
        -60 * ONE,
        16 * ONE,
    ] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
/// The hero on the actor, one nail frame, then the evasion window out.
fn swing_at(
    w: &mut enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
    source_id: u32,
) -> enemies::Events {
    let (x, y, _) = w.actor_state(0, source_id).unwrap();
    let mut p = Player::spawn(x, y);
    let mut n = Nail::new();
    n.active = true;
    n.age = 1;
    let events = tick(w, r, room, &mut p, &mut Vitals::new(VITAL_PARAMS), &n);
    n.active = false;
    for _ in 0..16 {
        tick(w, r, room, &mut p, &mut Vitals::new(VITAL_PARAMS), &n);
    }
    events
}
#[test]
fn gruz_mother_sleeps_until_hit_in_range_and_wakes_into_a_sealed_arena() {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = gruz_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(40 * ONE, ONE);
    let n = Nail::new();
    for _ in 0..120 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
    }
    // Asleep: nothing moves it, the arena is untouched, the reserve is parked.
    assert_eq!(
        w.actor_state(0, GRUZ_AT.source_id).unwrap(),
        (0, 4 * ONE, 90)
    );
    assert_eq!(
        w.actor_state(0, 124).unwrap(),
        (19708, -30 * ONE + 21160, 8)
    );
    battle_gates::EVENTS.with(|e| assert_eq!(*e.borrow(), [("placement", 0)]));
    // The hero inside `Battle Range` hits it: damage, and the wake.
    let events = swing_at(&mut w, &r, &room, GRUZ_AT.source_id);
    assert_eq!(events.hits, 1);
    let (_, y, hp) = w.actor_state(0, GRUZ_AT.source_id).unwrap();
    assert_eq!(
        hp,
        90 - cheats::Settings::new().params().nail_damage as i16
    );
    assert!(y > 4 * ONE, "`Wake` lifts it at 2.5 a second");
    battle_gates::EVENTS.with(|e| {
        assert!(
            e.borrow().contains(&("close", 0)),
            "BATTLE START seals the arena"
        )
    });
    // Awake it flies: within a few seconds it has left where it slept.
    let mut moved = false;
    for _ in 0..240 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        let (x, y, _) = w.actor_state(0, GRUZ_AT.source_id).unwrap();
        assert!(
            (-60 * ONE..=60 * ONE).contains(&x) && (ONE..=17 * ONE).contains(&y),
            "inside the room: {x} {y}"
        );
        moved |= x.abs() > ONE;
    }
    assert!(moved);
    assert_eq!(
        w.actor_state(0, 124).unwrap(),
        (19708, -30 * ONE + 21160, 8),
        "the reserve waits for the burster"
    );
}
#[test]
fn the_burster_releases_the_reserve_whose_deaths_open_the_arena() {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = gruz_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(40 * ONE, ONE);
    let n = Nail::new();
    tick(
        &mut w,
        &r,
        &room,
        &mut p,
        &mut Vitals::new(VITAL_PARAMS),
        &n,
    );
    for _ in 0..40 {
        if w.actor_state(0, GRUZ_AT.source_id).unwrap().2 <= 0 {
            break;
        }
        swing_at(&mut w, &r, &room, GRUZ_AT.source_id);
    }
    let (dx, dy, hp) = w.actor_state(0, GRUZ_AT.source_id).unwrap();
    assert!(hp <= 0, "killed");
    persist::STORE.with(|s| {
        assert!(
            s.borrow().get(persist::Kind::BattleScene, 0, 0).is_some(),
            "the corpse's `Init` writes `Activated`"
        )
    });
    // Steam and Blow, then the burster lands and gurgles; every reserve fly
    // stays parked until `Spawn Flies 2`.
    let mut released = None;
    for t in 0..1400 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
        let (x, y, _) = w.actor_state(0, 124).unwrap();
        if y != -30 * ONE + 21160 {
            released = Some((t, x, y));
            break;
        }
    }
    let (t, x, y) = released.expect("the burster released the reserve");
    assert!(t > 270, "not before the corpse has blown ({t})");
    let (bx, by, _) = w.actor_state(0, GRUZ_AT.source_id).unwrap();
    assert!(
        (bx, by) != (dx, dy),
        "the burster was flung from where the body died"
    );
    assert!(by.abs() < 2 * ONE, "and came to rest on the floor: {by}");
    // The first tick after the release moved it at most one step from the
    // burster plus its own offset from `Fly Spawn`.
    assert!(
        (x - (bx + 19708)).abs() < ONE / 4 && (y - (by + 21160)).abs() < ONE / 4,
        "{x} {y} vs {bx} {by}"
    );
    battle_gates::EVENTS.with(|e| assert!(!e.borrow().contains(&("open", 0))));
    // Seven `Battle Enemies`: the gates open two seconds after the last.
    for &(placement, _) in &GRUZ_ACTORS[1..] {
        for _ in 0..4 {
            if w.actor_state(0, placement.source_id).unwrap().2 <= 0 {
                break;
            }
            swing_at(&mut w, &r, &room, placement.source_id);
        }
        assert!(w.actor_state(0, placement.source_id).unwrap().2 <= 0);
    }
    for _ in 0..130 {
        tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &mut Vitals::new(VITAL_PARAMS),
            &n,
        );
    }
    battle_gates::EVENTS
        .with(|e| assert!(e.borrow().contains(&("open", 0)), "BG OPEN after End Wait"));
}

/// Acid Flyer (4) of Fungus1_09: Move Vector -2 at Speed 4, so half a second
/// each way after the half-second wait. Boxes as host/vengefly.py cooks them:
/// the body (mirrors with facing) and the detached Shell (never mirrors).
const ACID: ActorSpec = ActorSpec {
    controller: ActorController::AcidFlyer {
        amount: 2 * ONE,
        speed: 4 * ONE,
        lead: [0, 0],
        shell: [-62317, -65502, 49247, 47390],
    },
    bounds: [-61643, -66571, -6121, 8729],
    health: EnemyParams {
        health: 30,
        contact_damage: 1,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 0,
    corpse: None,
    recoil_speed: 0,
    recoil_ticks: 9,
    dream_soul: 0,
    infected: true,
};
const ACID_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 1811,
    x: 0,
    y: 4 * ONE,
    ..PLACEMENT
};
const ACID_ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 1] = [(ACID_AT, &ACID)];
fn acid_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-30 * ONE, -5 * ONE, 30 * ONE, 30 * ONE],
        collision_bounds: [-34 * ONE, -10 * ONE, 34 * ONE, 34 * ONE],
        actors: &ACID_ACTORS,
    }
}
fn acid_tick(
    w: &mut enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
    p: &mut Player,
    n: &Nail,
    response: &mut NailResponse,
) -> enemies::Events {
    let attacks = slash(n, [&[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, ONE], [-ONE, ONE]]; 4], p, cheats::Settings::new());
    w.tick(
        r,
        room,
        &mut world::State,
        p,
        &mut Vitals::new(VITAL_PARAMS),
        &attacks,
        response,
        cheats::Settings::new(),
        [0, 0, -2496922],
        |_| panic!("Acid Flyer emitted a Runner event"),
        |_, _, _, _| None,
    )
}
#[test]
fn an_acid_flyer_waits_then_bobs_one_full_cycle() {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = acid_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(10 * ONE, 20 * ONE);
    let quiet = Nail::new();
    let mut highest = 0;
    // Wait 30, up 30, down 30: a full cycle back where it started.
    for t in 0..90 {
        acid_tick(&mut w, &r, &room, &mut p, &quiet, &mut NailResponse::new());
        let (x, y, _) = w.actor_state(0, ACID_AT.source_id).unwrap();
        assert_eq!(x, 0, "the tween is vertical");
        if t < 29 {
            assert_eq!(y, 4 * ONE, "Init's half-second wait");
        }
        highest = highest.max(y);
    }
    assert_eq!(
        highest,
        6 * ONE,
        "the full Move Vector at the top of the tween"
    );
    assert_eq!(
        w.actor_state(0, ACID_AT.source_id).unwrap().1,
        4 * ONE,
        "Reset Pos after a full cycle"
    );
}
#[test]
fn only_a_side_slash_hurts_it_and_a_pogo_off_the_body_bounces_high() {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = acid_region();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    for (kind, hits, bounce) in [(0u16, 1, 0), (2, 0, 0), (3, 0, 17)] {
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(0, 4 * ONE);
        acid_tick(
            &mut w,
            &r,
            &room,
            &mut p,
            &Nail::new(),
            &mut NailResponse::new(),
        );
        nail.kind = kind;
        let mut response = NailResponse::new();
        let mut p = Player::spawn(0, 4 * ONE);
        let events = acid_tick(&mut w, &r, &room, &mut p, &nail, &mut response);
        assert_eq!(events.hits, hits, "slash kind {kind}");
        assert_eq!(response.bounce_left, bounce, "slash kind {kind}");
    }
}
/// One Acid Flyer tick with `extra` added to the attack list (after the nail, if any), from a Knight standing beside it.
fn acid_tick_with(w: &mut enemies::EnemyWorld, nail: &Nail, extra: &[HeroHit]) -> enemies::Events {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = acid_region();
    let mut p = Player::spawn(0, 4 * ONE);
    let mut attacks = slash(nail, [&[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, ONE], [-ONE, ONE]]; 4], &p, cheats::Settings::new());
    for hit in extra {
        attacks.push(*hit);
    }
    w.tick(
        &r,
        &room,
        &mut world::State,
        &mut p,
        &mut Vitals::new(VITAL_PARAMS),
        &attacks,
        &mut NailResponse::new(),
        cheats::Settings::new(),
        [0, 0, -2496922],
        |_| panic!("Acid Flyer emitted a Runner event"),
        |_, _, _, _| None,
    )
}
/// Thorns of Agony's strike is attack type Generic: the Acid Flyer's `invincibleFromDirection` 7 refuses it from the up and
/// down wedges as it refuses the nail, where Vengeful Spirit (a Spell, and the flyer is `Spell Vulnerable`) always lands.
/// The strike's hits are counted apart from a nail hit on the same tick.
#[test]
fn thorns_is_refused_where_the_nail_is_and_counts_only_its_own_hits() {
    use hk_sim::hero_attack::Source;
    // The flyer's body is about (-0.5, 3.6): a strike centred well above it reaches it with Hit D, one beside it with Hit L.
    let above = HeroHit::spell_box(Source::Thorns, [-3 * ONE, 3 * ONE, 2 * ONE, 10 * ONE], 5, 1);
    let beside = HeroHit::spell_box(Source::Thorns, [-ONE, 2 * ONE, 6 * ONE, 6 * ONE], 5, 1);
    let ball = HeroHit::spell_box(Source::Fireball, [-3 * ONE, 3 * ONE, 2 * ONE, 10 * ONE], 15, 1);
    let fresh = || {
        let mut w = enemies::EnemyWorld::new();
        acid_tick_with(&mut w, &Nail::new(), &[]);
        w
    };
    let hp = |w: &enemies::EnemyWorld| w.actor_state(0, ACID_AT.source_id).unwrap().2;
    let mut w = fresh();
    let e = acid_tick_with(&mut w, &Nail::new(), &[above]);
    assert_eq!((e.hits, e.thorn_hits, hp(&w)), (0, 0, 30), "Hit D bounces off");
    let mut w = fresh();
    let e = acid_tick_with(&mut w, &Nail::new(), &[beside]);
    assert_eq!((e.hits, e.thorn_hits, hp(&w)), (1, 1, 25), "Hit L lands");
    let mut w = fresh();
    let e = acid_tick_with(&mut w, &Nail::new(), &[ball]);
    assert_eq!((e.hits, e.thorn_hits, hp(&w)), (1, 0, 15), "the ball is let through");
    // A side slash and a refused strike on one tick: one hit, and it is not the strike's.
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    let mut w = fresh();
    let e = acid_tick_with(&mut w, &nail, &[above]);
    assert_eq!((e.hits, e.thorn_hits), (1, 0));
}
#[test]
fn the_shell_above_the_body_takes_an_ordinary_pogo_and_no_damage() {
    let bytes = gruz_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = acid_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, 20 * ONE);
    acid_tick(
        &mut w,
        &r,
        &room,
        &mut p,
        &Nail::new(),
        &mut NailResponse::new(),
    );
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    nail.kind = 3;
    // The slash's bottom edge at y 4.4: inside the Shell (top 4.72), clear of
    // the body (top 4.13).
    let mut p = Player::spawn(0, 6 * ONE + 26214);
    let mut response = NailResponse::new();
    let events = acid_tick(&mut w, &r, &room, &mut p, &nail, &mut response);
    assert_eq!(events.hits, 0);
    assert_eq!(response.bounce_left, VITAL_BOUNCE_TICKS);
    assert_eq!(w.actor_state(0, ACID_AT.source_id).unwrap().2, 30);
}
const VITAL_BOUNCE_TICKS: u16 = NAIL_RESPONSE_PARAMS.bounce_ticks;

const fn arena_member(source_id: u32, x: i32) -> (hk_sim::ActorPlacement, &'static ActorSpec) {
    (
        hk_sim::ActorPlacement {
            source_id,
            x,
            y: ONE,
            initial_direction: -1,
            random_start_direction: false,
            start_alert: false,
            start_right: false,
            rotation_q16: 0,
            state: 0,
            journal: hk_sim::NO_JOURNAL,
        },
        &SPEC,
    )
}
/// Scene 30: a removed enemy (9001) and one that stays (9002), then waves of
/// one (9003) and of two (9004, 9005).
static ARENA_ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 5] = [
    arena_member(9001, -8 * ONE),
    arena_member(9002, -12 * ONE),
    arena_member(9003, 4 * ONE),
    arena_member(9004, 6 * ONE),
    arena_member(9005, -4 * ONE),
];
fn arena_region() -> world::Region {
    world::Region {
        scene: 30,
        bounds: [-20 * ONE, -5 * ONE, 20 * ONE, 20 * ONE],
        collision_bounds: [-23 * ONE, -10 * ONE, 23 * ONE, 25 * ONE],
        actors: &ARENA_ACTORS,
    }
}
fn arena_events() -> Vec<(&'static str, usize)> {
    battle_gates::EVENTS.with(|e| e.borrow().clone())
}
fn standing(w: &enemies::EnemyWorld) -> Vec<u32> {
    (9001..=9005)
        .filter(|&id| w.actor_state(30, id).is_some())
        .collect()
}
/// Hit `id` until it falls, standing the Knight on it each time.
fn arena_kill(
    w: &mut enemies::EnemyWorld,
    r: &world::Region,
    room: &hk_format::Room,
    p: &mut Player,
    id: u32,
) {
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut n = Nail::new();
    for _ in 0..8 {
        if w.actor_state(30, id).unwrap().2 <= 0 {
            return;
        }
        p.x = w.actor_state(30, id).unwrap().0;
        p.y = ONE;
        n.active = true;
        n.age = 1;
        tick(w, r, room, p, &mut v, &n);
        n.active = false;
        for _ in 0..12 {
            tick(w, r, room, p, &mut v, &n);
        }
    }
    assert!(w.actor_state(30, id).unwrap().2 <= 0, "{id} did not fall");
}
#[test]
fn a_waves_arena_summons_one_wave_at_a_time_into_the_slots_the_last_moment_freed() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = arena_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(0, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    // Before the fight only what stood in the room is seated.
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    assert_eq!(standing(&w), [9001, 9002]);
    assert_eq!(arena_events(), [("placement", 30)]);
    for _ in 0..300 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(
        standing(&w),
        [9001, 9002],
        "nothing is summoned before the trigger"
    );
    // The hero crosses the trigger: the gates shut, the removed enemy goes.
    p.x = 12 * ONE;
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    assert_eq!(arena_events().last(), Some(&("close", 30)));
    assert_eq!(standing(&w), [9002]);
    // Wave one lands within the summon's own 60 to 132 ticks, and wave two does not.
    for _ in 0..59 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(standing(&w), [9002], "the fly-in takes at least a second");
    for _ in 0..80 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(standing(&w), [9002, 9003]);
    // Killing it ends the wave; the next is summoned after the 0.75 s pause.
    arena_kill(&mut w, &r, &room, &mut p, 9003);
    p.x = 12 * ONE;
    for _ in 0..200 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(
        standing(&w),
        [9002, 9004, 9005],
        "wave one's body left the pool"
    );
    // Wave two's deaths win the arena: Activated is written at once, the gates
    // open three seconds later.
    arena_kill(&mut w, &r, &room, &mut p, 9004);
    arena_kill(&mut w, &r, &room, &mut p, 9005);
    p.x = 12 * ONE;
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    persist::STORE.with(|s| {
        assert!(s.borrow().get(persist::Kind::BattleScene, 30, 0).is_some());
    });
    assert!(!arena_events().contains(&("open", 30)));
    for _ in 0..200 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(arena_events().last(), Some(&("open", 30)));
}
#[test]
fn a_won_arena_reseats_what_stood_there_and_never_summons_again() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = arena_region();
    persist::STORE.with(|s| s.borrow_mut().set(persist::Kind::BattleScene, 30, 0, 1));
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(12 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    for _ in 0..400 {
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
    }
    assert_eq!(arena_events(), [("quick open", 30)]);
    assert_eq!(standing(&w), [9001, 9002]);
}

#[test]
fn region_reseating_preserves_live_wave_members_and_a_scene_exit_restarts_an_unwon_fight() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = arena_region();
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(12 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let n = Nail::new();
    for _ in 0..140 { tick(&mut w, &r, &room, &mut p, &mut v, &n); }
    let before = w.actor_state(30, 9003).expect("first wave has landed");
    let mut other_view = arena_region();
    other_view.actors = &[];
    w.sync_region(&other_view);
    assert_eq!(w.actor_state(30, 9003), Some(before), "a region table change cannot discard or revive a member");
    w.sync_region(&r);
    assert_eq!(w.actor_state(30, 9003), Some(before));
    assert_eq!(standing(&w), [9002, 9003]);
    arena_kill(&mut w, &r, &room, &mut p, 9003);
    w.sync_region(&other_view);
    w.sync_region(&r);
    assert!(w.actor_state(30, 9003).unwrap().2 <= 0, "reseating cannot revive a killed wave member");
    w.reset_scene(30);
    p.x = 0;
    tick(&mut w, &r, &room, &mut p, &mut v, &n);
    assert_eq!(standing(&w), [9001, 9002], "an unwon scene exit restarts the authored standing placements");
    persist::STORE.with(|s| assert_eq!(s.borrow().get(persist::Kind::BattleScene, 30, 0), None));
}

/// Fungus1_10's `Moss Charger (1)` (`level139:907`): 15 hp, 8 small Geo, contact damage 1, no collider
/// of its own, and the 28-wide `Attack Range` at scale 1.175 (offset 0, 0.48 down).
const MOSS_CHARGER: ActorSpec = ActorSpec {
    controller: ActorController::MossCharger {
        clips: [0, 1, 2, 3, 4, 5, 6],
        range: [-1078067, -141783, 1078067, -51235],
        scale_y: 65536,
    },
    bounds: [0; 4],
    health: EnemyParams {
        health: 15,
        contact_damage: 1,
        evasion_ticks: 12,
        invincible: true,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 1,
    turn_clip: 5,
    corpse: None,
    recoil_speed: 15 * ONE,
    recoil_ticks: 9,
    dream_soul: 33,
    infected: true,
};
/// The tuft stands 1.92 units above the floor, where the bottom of its frame box rests.
const CHARGER_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 907,
    x: 0,
    y: 125952,
    initial_direction: 1,
    ..PLACEMENT
};
fn charger_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-30 * ONE, -5 * ONE, 30 * ONE, 20 * ONE],
        collision_bounds: [-33 * ONE, -10 * ONE, 33 * ONE, 25 * ONE],
        actors: &[(CHARGER_AT, &MOSS_CHARGER)],
    }
}
/// The charger's seven clips at their source frame counts and rates, on a floor from -30 to 30.
fn charger_room() -> Vec<u8> {
    // (frames, fps, wrap): Appear, Charge, Disappear, Stun, Get Up, TurnRun, Escape.
    let clips: [(u32, u32, u32); 7] = [(6, 12, 2), (4, 15, 0), (12, 12, 2), (3, 12, 0), (4, 18, 2), (6, 12, 1), (14, 12, 2)];
    let frames: u32 = clips.iter().map(|c| c.0).sum();
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, frames, clips.len() as u32, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for _ in 0..frames {
        for n in [0i32, -102400, -125952, 123904, 12288] {
            b.extend(n.to_le_bytes());
        }
    }
    let mut first = 0;
    for (count, fps, wrap) in clips {
        for n in [first, count, fps * 65536, wrap] {
            b.extend(n.to_le_bytes());
        }
        first += count;
    }
    for n in [-30 * ONE, 0, 30 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
/// Hidden in its tuft it draws nothing and hurts nothing; the hero in its range brings it up beside him and it
/// charges; the first nail hit on the charge is blocked (no damage) and flings it out, after which the nail hurts.
#[test]
fn a_moss_charger_surfaces_charges_and_one_tink_bursts_it_out_of_the_grass() {
    let bytes = charger_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = charger_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let quiet = Nail::new();
    let before = v.health;
    // Outside the range box (it ends 16.45 out): nothing shows and the tuft is harmless to stand on.
    let mut far = Player::spawn(20 * ONE, 0);
    for _ in 0..120 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    assert!(submitted(&w, &r, &room).is_empty(), "a hidden tuft draws nothing");
    let mut over = Player::spawn(0, 0);
    tick(&mut w, &r, &room, &mut over, &mut v, &quiet);
    assert_eq!(v.health, before, "the tuft has no collider while hidden");
    // In range (the hero stands on the tuft): within 0.5 to 1 s plus the appear it is out and charging.
    let mut seen = None;
    for n in 0..120 {
        tick(&mut w, &r, &room, &mut over, &mut v, &quiet);
        // `Emerge`'s SetPosition moves it off the tuft (the view's edge culls the quad that far out).
        if w.actor_state(0, 907).unwrap().0 != 0 {
            seen = Some(n);
            break;
        }
    }
    let n = seen.expect("it surfaces beside the hero");
    assert!((28..=62).contains(&n), "Emerge Pause is 0.5 to 1 s: {n}");
    let (x, _, hp) = w.actor_state(0, 907).unwrap();
    // Fourteen units to one side of the hero, less the first frame of the quarter-speed approach.
    assert_eq!((x.abs() + 4096, hp), (14 * ONE, 15), "fourteen units to one side, at full health");
    // It charges at him and the charge reaches him: contact damage.
    let mut hurt = false;
    for _ in 0..90 {
        tick(&mut w, &r, &room, &mut over, &mut v, &quiet);
        if v.health < before {
            hurt = true;
            break;
        }
    }
    assert!(hurt, "the charge hurts");
    let (x, _, _) = w.actor_state(0, 907).unwrap();
    // A blocked hit costs it nothing and bursts it out: it leaves the ground line.
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    let mut hero = Player::spawn(x - x.signum() * ONE, ONE);
    let events = tick(&mut w, &r, &room, &mut hero, &mut v, &nail);
    assert_eq!(events.hits, 0, "the charge is invincible");
    assert_eq!(w.actor_state(0, 907).unwrap().2, 15);
    let start_y = w.actor_state(0, 907).unwrap().1;
    for _ in 0..6 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    assert!(w.actor_state(0, 907).unwrap().1 > start_y, "the burst flings it up");
    // Once in the air it takes damage.
    let (bx, by, _) = w.actor_state(0, 907).unwrap();
    let mut beside = Player::spawn(bx, by - ONE / 2);
    let mut landed = 0;
    for _ in 0..20 {
        landed += tick(&mut w, &r, &room, &mut beside, &mut v, &nail).hits;
        if landed > 0 {
            break;
        }
    }
    assert!(landed > 0, "a burst Moss Charger is vulnerable");
    assert!(w.actor_state(0, 907).unwrap().2 < 15);
}

/// Fungus1_19's `Fat Fly` (`level147:400`): 10 hp, 4 small Geo, contact damage 1, the 0.89 by 0.84 body.
const FAT_FLY: ActorSpec = ActorSpec {
    controller: ActorController::FatFly { attack_clip: 1, shot_clip: 2, impact_clip: 3 },
    bounds: [-26624, -29696, 31744, 25600],
    health: EnemyParams {
        health: 10,
        contact_damage: 1,
        evasion_ticks: 12,
        invincible: false,
        damage_override: false,
    },
    walk: WalkParams {
        speed: 0,
        turn_ticks: 0,
        turn_cooldown_ticks: 0,
    },
    walk_clip: 0,
    turn_clip: 0,
    corpse: None,
    recoil_speed: 15 * ONE,
    recoil_ticks: 9,
    dream_soul: 33,
    infected: true,
};
const FAT_FLY_AT: hk_sim::ActorPlacement = hk_sim::ActorPlacement {
    source_id: 400,
    x: 0,
    y: 6 * ONE,
    initial_direction: -1,
    ..PLACEMENT
};
fn fat_fly_region() -> world::Region {
    world::Region {
        scene: 0,
        bounds: [-30 * ONE, -5 * ONE, 30 * ONE, 20 * ONE],
        collision_bounds: [-33 * ONE, -10 * ONE, 33 * ONE, 25 * ONE],
        actors: &[(FAT_FLY_AT, &FAT_FLY)],
    }
}
/// Fly (8 at 12, loop), Attack (8 at 12, once), and the shot's Idle (4 at 20) and Impact (6 at 20, once).
fn fat_fly_room() -> Vec<u8> {
    let clips: [(u32, u32, u32); 4] = [(8, 12, 0), (8, 12, 2), (4, 20, 0), (6, 20, 2)];
    let frames: u32 = clips.iter().map(|c| c.0).sum();
    let mut b = Vec::from(*b"HKROOM02");
    for n in [1u32, 1, 0, frames, clips.len() as u32, 1, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    for n in [0u16, 0, 0, 4, 4, 0] {
        b.extend(n.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    for _ in 0..frames {
        for n in [0i32, -26624, -29696, 31744, 25600] {
            b.extend(n.to_le_bytes());
        }
    }
    let mut first = 0;
    for (count, fps, wrap) in clips {
        for n in [first, count, fps * 65536, wrap] {
            b.extend(n.to_le_bytes());
        }
        first += count;
    }
    for n in [-30 * ONE, 0, 30 * ONE, 0] {
        b.extend(n.to_le_bytes());
    }
    b.resize(b.len() + 32 + 32768, 0);
    b
}
/// The whole Obble through the guest runtime: it waits for the hero within 25 units, flies at him at four a
/// second, and a nail hit winds it up at once: it stops and throws four shots on the diagonals.
#[test]
fn a_fat_fly_floats_at_the_hero_and_a_hit_makes_it_throw_four_shots() {
    let bytes = fat_fly_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = fat_fly_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let quiet = Nail::new();
    let mut far = Player::spawn(28 * ONE, 0);
    for _ in 0..60 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    assert_eq!(w.actor_state(0, 400), Some((0, 6 * ONE, 10)), "asleep past 25 units");
    let mut near = Player::spawn(8 * ONE, 6 * ONE);
    for _ in 0..60 {
        tick(&mut w, &r, &room, &mut near, &mut v, &quiet);
    }
    let (x, y, _) = w.actor_state(0, 400).unwrap();
    // A second at four units a second toward the hero (to within a fixed step's rounding).
    assert!((35 * ONE / 10..=4 * ONE).contains(&x), "x {x}");
    assert!((y - 6 * ONE).abs() < ONE / 4, "y {y}");
    let quads = submitted(&w, &r, &room).len();
    // A nail hit: 10 hp less the nail, and `TAKE DAMAGE` starts the wind-up.
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    let mut beside = Player::spawn(x + ONE, 6 * ONE);
    let mut landed = 0;
    for _ in 0..5 {
        landed += tick(&mut w, &r, &room, &mut beside, &mut v, &nail).hits;
        if landed > 0 {
            break;
        }
    }
    assert_eq!(landed, 1);
    let mut away = Player::spawn(x + 20 * ONE, 6 * ONE);
    let mut fired = None;
    for n in 0..80 {
        tick(&mut w, &r, &room, &mut away, &mut v, &quiet);
        if submitted(&w, &r, &room).len() >= quads + 4 {
            fired = Some(n);
            break;
        }
    }
    let n = fired.expect("four shots leave on the volley");
    // `Attack Antic` 0.35 s and `Attack` to its trigger frame (25 ticks), give or take the hit tick.
    assert!((40..=48).contains(&n), "volley at {n}");
}

/// The Ancestral Mound's Baldur as the cook writes it (data/regions.rs, scene 44): Recoil speed 25 for nine ticks.
const BALDUR: ActorSpec = ActorSpec {
    controller: ActorController::Baldur { start_clip: 28, roll_clip: 29, stop_clip: 30 },
    bounds: [-34816, -43008, 36864, 28672],
    health: EnemyParams { health: 15, ..SPEC.health },
    walk: WalkParams { speed: 0, turn_ticks: 0, turn_cooldown_ticks: 0 },
    recoil_speed: 1638400,
    recoil_ticks: 9,
    ..SPEC
};
/// A Baldur dropped from twelve units up and struck once on the way down (`kind`: 0 a side slash, 2 an up slash;
/// `None`: the same fall with no swing). Its position on each of the twenty ticks after the swing.
fn baldur_fall(kind: Option<u16>) -> Vec<[i32; 2]> {
    const HIGH: hk_sim::ActorPlacement = hk_sim::ActorPlacement { y: 12 * ONE, ..PLACEMENT };
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region();
    r.actors = &[(HIGH, &BALDUR)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(15 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    for _ in 0..6 {
        tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
    }
    let (x, y, _) = w.actor_state(0, HIGH.source_id).unwrap();
    assert!(y < 12 * ONE, "the Baldur is falling");
    p.x = x - ONE / 2;
    p.y = y;
    p.facing = 1;
    let mut nail = Nail::new();
    if let Some(kind) = kind {
        nail.active = true;
        nail.age = 1;
        nail.kind = kind;
    }
    assert_eq!(tick(&mut w, &r, &floor, &mut p, &mut v, &nail).hits, u8::from(kind.is_some()).into());
    p.x = 15 * ONE;
    p.y = ONE;
    (0..20)
        .map(|_| {
            tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
            let (x, y, _) = w.actor_state(0, HIGH.source_id).unwrap();
            [x, y]
        })
        .collect()
}

/// `Recoil` moves the transform and leaves the Rigidbody2D alone (`Recoil.UpdatePhysics` Translates): a Baldur
/// struck in the air goes on falling exactly as it would have, displaced sideways.
#[test]
fn an_airborne_baldur_keeps_falling_while_it_recoils() {
    let (free, struck) = (baldur_fall(None), baldur_fall(Some(0)));
    assert!(struck[8][0] > free[8][0] + 3 * ONE, "the recoil carried it: {} against {}", struck[8][0], free[8][0]);
    for (tick, (a, b)) in free.iter().zip(&struck).enumerate() {
        assert_eq!(a[1], b[1], "tick {tick}: a side hit changed the fall");
    }
}

/// An up slash lifts it by the Recoil's own displacement (25 units a second for eight 20 ms steps, 4 units) and
/// no further: the body's velocity is still the fall's, so once the Recoil ends it is no higher above the free fall.
#[test]
fn an_up_slash_lifts_a_baldur_by_the_recoil_and_no_more() {
    let (free, struck) = (baldur_fall(None), baldur_fall(Some(2)));
    let lift: Vec<i32> = free.iter().zip(&struck).map(|(a, b)| b[1] - a[1]).collect();
    assert!(lift[9] > 15 * ONE / 4 && lift[9] <= 4 * ONE, "lifted {} by the ninth tick", lift[9]);
    for tick in 10..20 {
        assert_eq!(lift[tick], lift[9], "tick {tick}: the Recoil is over and it still gains on the fall");
    }
}

/// A Moss Charger burst out of the grass by a blocked hit, six ticks into its flight, then the Knight beside it:
/// swinging until the nail lands (`None`), or quiet for that many ticks. The ticks he stood there, and its position
/// on each of the twelve ticks after.
fn charger_flight(quiet_for: Option<usize>) -> (usize, Vec<[i32; 2]>) {
    let bytes = charger_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = charger_region();
    let mut w = enemies::EnemyWorld::new();
    let mut v = Vitals::new(VITAL_PARAMS);
    let quiet = Nail::new();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 1;
    let mut over = Player::spawn(0, 0);
    let mut far = Player::spawn(20 * ONE, 0);
    for _ in 0..300 {
        tick(&mut w, &r, &room, &mut over, &mut v, &quiet);
        if v.health < VITAL_PARAMS.max_health {
            break;
        }
    }
    assert!(v.health < VITAL_PARAMS.max_health, "the charge reached him");
    let (x, _, _) = w.actor_state(0, 907).unwrap();
    let mut hero = Player::spawn(x - x.signum() * ONE, ONE);
    assert_eq!(tick(&mut w, &r, &room, &mut hero, &mut v, &nail).hits, 0, "the charge is invincible");
    for _ in 0..6 {
        tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
    }
    let (bx, by, _) = w.actor_state(0, 907).unwrap();
    let mut beside = Player::spawn(bx, by - ONE / 2);
    beside.facing = 1;
    let mut stood = 0;
    while stood < quiet_for.unwrap_or(20) {
        stood += 1;
        let hits = tick(&mut w, &r, &room, &mut beside, &mut v, if quiet_for.is_some() { &quiet } else { &nail }).hits;
        if hits != 0 {
            break;
        }
    }
    let after = (0..12)
        .map(|_| {
            tick(&mut w, &r, &room, &mut far, &mut v, &quiet);
            let (x, y, _) = w.actor_state(0, 907).unwrap();
            [x, y]
        })
        .collect();
    (stood, after)
}

/// `Recoil` Translates the transform sideways; the flight (the fling's velocity under gravity scale 1.5) is the
/// body's and stays what it was: a burst Moss Charger struck in the air is carried aside on the same arc.
#[test]
fn a_burst_moss_charger_struck_in_the_air_keeps_its_arc() {
    let (stood, struck) = charger_flight(None);
    assert!(stood < 20, "the nail landed");
    let (_, free) = charger_flight(Some(stood));
    assert_ne!(struck[7][0], free[7][0], "the recoil carried it");
    for (tick, (a, b)) in free.iter().zip(&struck).enumerate() {
        assert_eq!(a[1], b[1], "tick {tick}: a side hit changed the flight");
    }
}

/// A wandering husk as the cook writes it (data/regions.rs, scene 2: Recoil speed 10 for 0.15 s), standing still on the test room's one clip.
const HUSK: ActorSpec = ActorSpec {
    controller: ActorController::Runner {
        idle_clip: 0,
        anticipate_clip: 0,
        lunge_clip: 0,
        cooldown_clip: 0,
        params: hk_sim::runner::Params {
            walk_speed: 0,
            lunge_speed: 0,
            walking_wait: [240, 90],
            paused_wait: [150, 90],
            attack: hk_sim::runner::Attack::Swipe,
            gravity: 3932160,
        },
        alert: [0, 0, 0, 0],
    },
    bounds: [-51200, -94208, 28672, 12288],
    health: EnemyParams { health: 15, ..SPEC.health },
    walk: WalkParams { speed: 0, turn_ticks: 10, turn_cooldown_ticks: 60 },
    walk_clip: 0,
    turn_clip: 0,
    recoil_speed: 655360,
    recoil_ticks: 9,
    ..SPEC
};
/// A Moss Walker as the cook writes it (data/regions.rs, scene 46: Recoil speed 15 for 0.15 s).
const MOSS_WALKER: ActorSpec = ActorSpec {
    controller: ActorController::MossWalker { clips: [21, 22, 23, 24], flip_y: false },
    bounds: [-45057, -59149, 37645, 22823],
    health: EnemyParams { health: 10, ..SPEC.health },
    walk: WalkParams { speed: 0, turn_ticks: 0, turn_cooldown_ticks: 0 },
    recoil_speed: 983040,
    recoil_ticks: 9,
    ..SPEC
};
/// How far one side slash carries `spec` standing on the floor: where it is `settle` ticks in against where it is
/// fourteen ticks after the hit, less what it walked in the same ticks unstruck.
fn recoil_travel(spec: &'static ActorSpec, settle: usize, stand: i32) -> i32 {
    recoil_travel_in(spec, settle, stand, 14)
}
/// The same, read `after` ticks after the hit.
fn recoil_travel_in(spec: &'static ActorSpec, settle: usize, stand: i32, after: usize) -> i32 {
    // `tick` with the husk's sound and dust events let through.
    let tick = |w: &mut enemies::EnemyWorld, r: &world::Region, room: &hk_format::Room, p: &mut Player, v: &mut Vitals, n: &Nail| {
        let attacks = slash(n, [&[[-ONE, -2 * ONE], [ONE, -2 * ONE], [ONE, ONE], [-ONE, ONE]]; 4], p, cheats::Settings::new());
        w.tick(r, room, &mut world::State, p, v, &attacks, &mut NailResponse::new(), cheats::Settings::new(), [0, 0, -2496922], |_| {}, |_, _, _, _| None)
    };
    let run = |strike: bool| {
        let bytes = room();
        let floor = hk_format::Room::parse(&bytes).unwrap();
        let mut r = region();
        let actors = [(PLACEMENT, spec)];
        r.actors = unsafe { core::mem::transmute::<&[(hk_sim::ActorPlacement, &ActorSpec)], &'static [(hk_sim::ActorPlacement, &'static ActorSpec)]>(&actors) };
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(stand, ONE);
        let mut v = Vitals::new(VITAL_PARAMS);
        for _ in 0..settle {
            tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
        }
        let (x, y, _) = w.actor_state(0, PLACEMENT.source_id).unwrap();
        p.x = x - ONE / 2;
        p.y = y;
        p.facing = 1;
        let mut nail = Nail::new();
        if strike {
            nail.active = true;
            nail.age = 1;
        }
        assert_eq!(tick(&mut w, &r, &floor, &mut p, &mut v, &nail).hits, u8::from(strike).into());
        p.x = 15 * ONE;
        p.y = ONE;
        for _ in 0..after {
            tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
        }
        w.actor_state(0, PLACEMENT.source_id).unwrap().0
    };
    run(true) - run(false)
}

/// A Vengefly as the cook writes it (data/regions.rs: Recoil speed 15 for 0.25 s).
const VENGEFLY: ActorSpec = ActorSpec {
    controller: ActorController::Vengefly { startle_clip: 23, chase_clip: 24, turn_fly_clip: 25, reserve: false },
    bounds: [-40960, -32768, 40960, 8192],
    health: EnemyParams { health: 8, ..SPEC.health },
    walk: WalkParams { speed: 0, turn_ticks: 0, turn_cooldown_ticks: 0 },
    recoil_speed: 983040,
    recoil_ticks: 15,
    ..SPEC
};
/// A recoilDuration of 0.25 s is thirteen fixed steps (the thirteenth starts with 0.01 s left): 0.26 s of the
/// Vengefly's speed 15 is 3.9 units, where fifteen ticks at the cooked speed gave 3.75.
#[test]
fn a_side_slash_carries_a_vengefly_thirteen_fixed_steps() {
    let d = recoil_travel_in(&VENGEFLY, 2, 15 * ONE, 20);
    assert!((d - 39 * ONE / 10).abs() <= ONE / 64, "carried {d} of {}", 39 * ONE / 10);
}
/// `Recoil.UpdatePhysics` runs in FixedUpdate: a recoilDuration of 0.15 s is eight steps of 20 ms (the eighth starts
/// with 0.01 s left), so a hit carries the actor 0.16 s of its recoilSpeedBase: 4.0 units at 25, 2.4 at 15, 1.6 at 10.
#[test]
fn a_side_slash_carries_a_baldur_eight_fixed_steps() {
    let d = recoil_travel(&BALDUR, 40, 15 * ONE);
    assert!((d - 4 * ONE).abs() <= ONE / 64, "carried {d} of {}", 4 * ONE);
}
#[test]
fn a_side_slash_carries_a_husk_eight_fixed_steps() {
    let d = recoil_travel(&HUSK, 40, 15 * ONE);
    assert!((d - 8 * ONE / 5).abs() <= ONE / 64, "carried {d} of {}", 8 * ONE / 5);
}
#[test]
fn a_side_slash_carries_a_moss_walker_eight_fixed_steps() {
    // Out for any roll: a wake pause of at most 60 ticks, 72 of shaking, 30 to appear; it hides again after 180.
    let d = recoil_travel(&MOSS_WALKER, 170, 5 * ONE);
    assert!((d - 12 * ONE / 5).abs() <= ONE / 64, "carried {d} of {}", 12 * ONE / 5);
}

#[test]
fn shell_push_doubles_the_vengefly_recoil_without_a_nail_hit_or_damage() {
    let bytes = room();
    let floor = hk_format::Room::parse(&bytes).unwrap();
    let mut r = region();
    r.actors = &[(PLACEMENT, &VENGEFLY)];
    let mut w = enemies::EnemyWorld::new();
    let mut p = Player::spawn(15 * ONE, ONE);
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut shell = enemies::Pusher::OFF;
    for _ in 0..2 {
        tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
    }
    let (x, y, hp) = w.actor_state(0, PLACEMENT.source_id).unwrap();
    shell.arm();
    w.push_enemies(&mut shell, 0, x - ONE, y);
    assert_eq!(shell.ticks, 11);
    // A second trigger from the opposite side cannot interrupt an existing recoil.
    w.push_enemies(&mut shell, 0, x + ONE, y);
    for _ in 0..15 {
        let e = tick(&mut w, &r, &floor, &mut p, &mut v, &Nail::new());
        assert_eq!(e.hits, 0);
    }
    let (after, _, new_hp) = w.actor_state(0, PLACEMENT.source_id).unwrap();
    assert_eq!(new_hp, hp);
    let dx = after - x;
    assert!((dx - 78 * ONE / 10).abs() <= ONE / 64, "carried {dx}");
}

#[test]
fn nail_bats_a_gulka_shot_into_a_crawler_without_soul_or_a_direct_nail_hit() {
    let bytes = room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    for (swing, expected) in [(true, 3), (false, 8)] {
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(-7 * ONE, ONE);
        p.facing = 1;
        let mut v = Vitals::new(VITAL_PARAMS);
        let mut n = Nail::new();
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
        w.seed_spike([-5 * ONE, 3 * ONE / 4]);
        fx::SPIKES.with_borrow_mut(Vec::clear);
        fx::MOTES.with(|v| v.set(0));
        scene_sfx::SPIKE_SOUNDS.with_borrow_mut(Vec::clear);
        for _ in 0..6 {
            tick(&mut w, &r, &room, &mut p, &mut v, &n);
        }
        fx::MOTES.with(|v| assert_eq!(v.get(), 5));
        n.active = swing;
        n.age = 1;
        let soul = v.soul;
        tick(&mut w, &r, &room, &mut p, &mut v, &n);
        assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().2, 8);
        n.active = false;
        for _ in 0..18 {
            tick(&mut w, &r, &room, &mut p, &mut v, &n);
        }
        assert_eq!(w.actor_state(0, PLACEMENT.source_id).unwrap().2, expected);
        if swing {
            fx::SPIKES.with_borrow(|v| assert_eq!(v, &[fx::SPIKE_STRIKE, fx::SPIKE_STRIKE, fx::SPIKE_BALL, fx::SPIKE_BITS]));
            scene_sfx::SPIKE_SOUNDS.with_borrow(|v| assert_eq!(v, &[
                scene_sfx::MOSS_KNIGHT_PROJECTILE_BREAK, scene_sfx::PLANT_TURRET_PROJECTILE_BREAK,
            ]));
        }
        assert_eq!(v.soul, soul);
    }
}

#[test]
fn nail_returns_a_falling_barrel_for_ten_damage_without_a_direct_nail_hit() {
    let bytes = boss_room();
    let room = hk_format::Room::parse(&bytes).unwrap();
    let region = boss_region();
    for (strike, expected) in [(false, 65), (true, 55)] {
        let mut w = enemies::EnemyWorld::new();
        let mut p = Player::spawn(0, ONE);
        let mut v = Vitals::new(VITAL_PARAMS);
        let mut n = Nail::new();
        for _ in 0..120 {
            tick(&mut w, &region, &room, &mut p, &mut v, &n);
        }
        let (x, y, hp) = w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap();
        assert_eq!(hp,65);
        p.x = x - 7 * ONE;
        p.y = y;
        p.facing = 1;
        fx::BARRELS.with(|n| n.set(0));
        hit_fx::SMASH.with(|n| n.set(0));
        scene_sfx::BARREL_BREAKS.with(|n| n.set(0));
        w.spawn_barrel(0, [p.x + ONE, y], 6);
        n.active = strike;
        n.age = 1;
        tick(&mut w, &region, &room, &mut p, &mut v, &n);
        assert_eq!(w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap().2,65);
        n.active = false;
        for _ in 0..14 {
            tick(&mut w, &region, &room, &mut p, &mut v, &n);
        }
        assert_eq!(w.actor_state(0, FALSE_KNIGHT_AT.source_id).unwrap().2, expected);
        if strike {
            fx::BARRELS.with(|n| assert_eq!(n.get(), 1));
            hit_fx::SMASH.with(|n| assert_eq!(n.get(), 1));
            scene_sfx::BARREL_BREAKS.with(|n| assert_eq!(n.get(), 1));
        }
    }
}
