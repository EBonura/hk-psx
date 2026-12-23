//! Host-only world integration tests; compile with the shared host rlibs.
extern crate hk_format;
extern crate hk_sim;
mod mound_combat;
use mound_combat::{persist, player_data, scene_sfx, shade, shaman};
const KNIGHT_SCALE:i32=60693;
#[path="../game/src/impact.rs"]
mod impact;
mod render {
    pub const SOURCE_ALPHA_COVERAGE:u8=1;
    pub fn texture_material_alpha(_:usize,_:[(i16,i16);4],_:(u8,u8,u8),_:u8){}
    pub fn texture(_:usize,_:[(i16,i16);4],_:(u8,u8,u8)) {}
    use std::sync::Mutex;
    pub static GAINS: Mutex<Vec<(usize, u8)>> = Mutex::new(Vec::new());
    pub static TEST_LOCK: Mutex<()> = Mutex::new(());
    pub static VISIBLE: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());
    pub fn reset_visibility() {
        GAINS.lock().unwrap().clear();
        VISIBLE.lock().unwrap().clear();
    }
    pub fn set_visible(draw: usize, visible: bool) {
        VISIBLE.lock().unwrap().push((draw, visible));
    }
    pub fn set_gain(draw: usize, gain: u8) {
        GAINS.lock().unwrap().push((draw, gain));
    }
    pub fn set_opacity(_: usize, _: u8) {}
    pub fn black_mask(_: usize) -> bool { false }
    pub fn draw_is_front(_: usize) -> bool { false }
    pub fn draw_scenery_offset(_: usize, _: [i32; 2], _: (i32, i32)) -> u32 { 1 }
    pub fn draw_scenery_quad(_: usize, _: [[i32; 2]; 4], _: (i32, i32)) -> u32 { 1 }
}
#[path = "../game/src/secret_breaks.rs"]
mod secret_breaks;
#[path = "../game/src/reveal_masks.rs"]
mod reveal_masks;
#[path = "../game/src/world.rs"]
mod world;
use hk_sim::hero_attack::AttackType;
use hk_sim::{AttackParams, Nail, Params, Player};
use world::{Region, State};
static FIXTURE_BANK: &[u8] = include_bytes!(env!("HK_TEST_FIXTURE_BANK"));
static SCENE0_BANK: &[u8] = include_bytes!(env!("HK_TEST_SCENE0_BANK"));
/// Select the bank world.rs reads on this test thread.
fn use_bank(bytes: &'static [u8]) {
    world::TEST_BANK.with(|bank| bank.set(bytes));
}
/// Runtime Region values of every scene 0 slot, from the cooked bank.
fn scene0_regions() -> Vec<(usize, Region)> {
    use_bank(SCENE0_BANK);
    let bank = hk_format::WorldMeta::parse(SCENE0_BANK).unwrap();
    bank.regions().map(|m| {
        let index = m.global_id() as usize - 1;
        (index, world::resident(index).expect("scene 0 region resident"))
    }).collect()
}
fn scene0_region(global_id: usize) -> Region {
    scene0_regions().into_iter().find(|(_, r)| r.global_id == global_id).unwrap().1
}
/// (id, persistent, fade_ticks) of every scene 0 breakable in the cooked bank.
fn scene0_breakables() -> Vec<(usize, bool, u16)> {
    let bank = hk_format::WorldMeta::parse(SCENE0_BANK).unwrap();
    bank.regions().flat_map(world::breakables).map(|b| (b.id(), b.persistent(), b.fade_ticks())).collect()
}
const PARAMS: AttackParams = AttackParams {
    duration: 21,
    cooldown: 25,
    alternate_reset: 30,
    hit_start: 2,
    hit_end: 6, ..AttackParams::ZERO };
/// The guest's nail receiver: the live swing's hit record, or no strike outside its window.
#[allow(clippy::too_many_arguments)]
fn swing(
    state: &mut State,
    region: &Region,
    nail: &Nail,
    p: AttackParams,
    polygons: [&[[i32; 2]]; 4],
    player: &Player,
    swing: u32,
    body: [i32; 4],
) -> world::Strike {
    match hk_sim::HeroHit::nail(nail, p, polygons, player, 0) {
        Some(hit) => state.strike(region, &hit, player.x, swing, body, AttackType::Nail),
        None => world::Strike::default(),
    }
}
const TRIANGLE: &[[i32; 2]] = &[[100, 0], [200, 0], [100, 100]];
const SQUARE: &[[i32; 2]] = &[[100, 0], [200, 0], [200, 100], [100, 100]];
// FIXTURE_BANK (tools/test_world.py): region 1 holds breakable 0 (TRIANGLE,
// fade draws [5] for 60 ticks) and breakable 1 (SQUARE, no fade), both
// persistent door-sound objects with off [1], on [2], edges [1]; region 2 is empty.
fn region() -> Region {
    region_with(1)
}
fn region_with(global_id: usize) -> Region {
    use_bank(FIXTURE_BANK);
    Region {
        global_id,
        scene: 0,
        bounds: [0, 0, 1000, 1000],
        collision_bounds: [0, 0, 1000, 1000],
        camera: [0, 0, 1000, 1000],
        grass_impact:None,
    particle_bank:None,
    grass_emitters:&[],
    }
}
#[test]
fn exact_source_polygon_rejects_box_false_positive_and_breaks_once() {
    let mut state = State::new();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 2;
    let player = Player::spawn(0, 0);
    let attack = &[[-185, 80], [-180, 80], [-180, 85], [-185, 85]][..];
    let hit = swing(&mut state, &region(), &nail, PARAMS, [attack; 4], &player, 0, [0; 4]);
    assert_eq!((hit.broken, hit.door_sounds), (1, 1));
    assert!(!state.broken(0));
    assert!(state.broken(1));
    assert_eq!(
        swing(&mut state, &region(), &nail, PARAMS, [attack; 4], &player, 0, [0; 4])
            .broken,
        0
    );
    nail.age = 6;
    assert_eq!(
        swing(&mut state, &region(), &nail, PARAMS, [SQUARE; 4], &player, 0, [0; 4])
            .broken,
        0
    );
}
/// Thorns of Agony's `Thorn Hit` is attack type Generic with no tag: `Breakable.Hit` breaks on it as on the nail, and a
/// switch's `Nail Attack` trigger does not see it (FIXTURE_BANK: breakable 1 is SQUARE, lever state 2 at 400..500).
#[test]
fn thorns_break_a_breakable_as_the_nail_does_and_leave_a_switch_alone() {
    use hk_sim::hero_attack::{Class, Source};
    let thorns = |local: &[[i32; 2]]| hk_sim::HeroHit::polygon(Source::Thorns, Class::Spell, local, [0, 0], 1);
    assert_eq!(thorns(&[[0, 0], [1, 0], [0, 1]]).attack_type(), Some(AttackType::Generic));
    let r = region();
    let mut state = State::new();
    let lever = thorns(&[[-450, 50], [-445, 50], [-445, 55], [-450, 55]]);
    let hit = state.strike(&r, &lever, 0, 0, [0; 4], AttackType::Generic);
    assert_eq!(hit.broken, 0, "a switch answers the nail's tag only");
    assert!(!state.broken(2));
    let square = thorns(&[[-185, 80], [-180, 80], [-180, 85], [-185, 85]]);
    let hit = state.strike(&r, &square, 0, 0, [0; 4], AttackType::Generic);
    assert_eq!((hit.broken, hit.door_sounds, hit.last_broken), (1, 1, Some(1)));
    assert!(state.broken(1) && !state.broken(0));
    assert_eq!(state.strike(&r, &square, 0, 0, [0; 4], AttackType::Generic).broken, 0, "once");
    // The same shapes as a nail hit: the switch takes it.
    let mut nail = hk_sim::HeroHit::polygon(Source::Nail, Class::Slash, &[[-450, 50], [-445, 50], [-445, 55], [-450, 55]], [0, 0], 1);
    nail.damage = 5;
    assert_eq!(state.strike(&r, &nail, 0, 0, [0; 4], AttackType::Nail).broken, 1);
    assert!(state.broken(2));
}
/// Vengeful Spirit's ball is attack type Spell with the `Hero Spell` tag: `Breakable.Hit` breaks on it too (its own
/// `spellHitEffectPrefab` branch), while a switch's `Nail Attack` trigger, like every other nail-only receiver, lets it
/// pass. The ball is a box; the exact test runs on its outline.
#[test]
fn vengeful_spirit_breaks_a_breakable_and_leaves_a_switch_alone() {
    use hk_sim::hero_attack::Source;
    let ball = |b: [i32; 4]| hk_sim::HeroHit::spell_box(Source::Fireball, b, 15, -1).outlined();
    assert_eq!(ball([0, 0, 1, 1]).attack_type(), Some(AttackType::Spell));
    let r = region();
    let mut state = State::new();
    let hit = state.strike(&r, &ball([445, 50, 450, 55]), 0, 0, [0; 4], AttackType::Spell);
    assert_eq!(hit.broken, 0, "a switch answers the nail's tag only");
    assert!(!state.broken(2));
    let hit = state.strike(&r, &ball([180, 80, 185, 85]), 0, 0, [0; 4], AttackType::Spell);
    assert_eq!((hit.broken, hit.door_sounds, hit.last_broken), (1, 1, Some(1)));
    assert!(state.broken(1) && !state.broken(0));
    assert_eq!(
        state.strike(&r, &ball([180, 80, 185, 85]), 0, 0, [0; 4], AttackType::Spell).broken,
        0,
        "the ball flies on through what it broke"
    );
}
#[test]
fn source_fade_advances_once_without_restarting_on_repeat_hit() {
    let _lock = render::TEST_LOCK.lock().unwrap();
    let mut state = State::new();
    assert!(state.break_object(0, 60));
    for _ in 0..30 {
        state.tick();
    }
    assert!(!state.break_object(0, 60));
    assert_eq!(state.fade_left[0], 30);
    let r = region();
    state.apply(&r, shaman::BONE_GATE_ID);
    assert_eq!(*render::GAINS.lock().unwrap(), vec![(5, 64)]);
    for _ in 0..30 {
        state.tick();
    }
    state.apply(&r, shaman::BONE_GATE_ID);
    assert_eq!(*render::GAINS.lock().unwrap(), vec![(5, 0)]);
}
#[test]
fn actual_generated_persistence_survives_scene_reset_and_grass_is_transient() {
    use_bank(SCENE0_BANK);
    let all = scene0_breakables();
    let (persistent, _, fade) = *all.iter().find(|b| b.1).unwrap();
    let (temporary, _, _) = *all.iter().find(|b| !b.1).unwrap();
    let scene = persistent / 128;
    let mut state = State::new();
    state.break_object(persistent, fade);
    state.break_object(temporary, 0);
    // Broken bits of other scenes persist across this scene's reset; grass
    // is resident-scene state and every cut clears with the reset.
    state.break_object((1 - scene) * 128 + 5, 0);
    state.cut_grass(scene * 1024 + 1023);
    state.cut_grass(scene * 1024 + 7);
    state.reset_scene(scene);
    assert!(state.broken(persistent));
    assert!(!state.broken(temporary));
    assert!(state.broken((1 - scene) * 128 + 5));
    assert!(!state.cut(scene * 1024 + 1023));
    assert!(!state.cut(scene * 1024 + 7));
}
#[test]
fn only_owned_edges_disappear() {
    let mut bytes = vec![0u8; 40 + 16 + 2 * 16 + 32 + 32768];
    bytes[..8].copy_from_slice(b"HKROOM02");
    bytes[8] = 1;
    bytes[12] = 1;
    bytes[28] = 2;
    bytes[46] = 1;
    bytes[48] = 1;
    for (i, e) in [[1i32, 2, 3, 2], [4, 5, 4, 6]].iter().enumerate() {
        for (j, v) in e.iter().enumerate() {
            let p = 56 + i * 16 + j * 4;
            bytes[p..p + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let room = hk_format::Room::parse(&bytes).unwrap();
    let mut state = State::new();
    region();
    state.break_object(0, 60);
    assert_eq!(state.edge(&region(), &room, 0), [1, 2, 3, 2]);
    assert_eq!(state.edge(&region(), &room, 1), [0; 4]);
}

/// A switch (flag 16, host/world_links.py) is struck like a breakable but breaks nothing: it sets
/// its bit once, flings no debris and plays no break sound, and the edges bound to the bit go,
/// whether the bit is this scene's or another scene's (FIXTURE_BANK: lever state 2 at 400..500,
/// bindings to scene 0 state 2 edge 2 and to scene 3 state 7 edge 4, and an inverted one: state 2 edge 3).
#[test]
fn a_switch_sets_its_bit_and_lifts_the_edges_bound_to_it_in_any_scene() {
    let bytes = edge_room_bytes(&[[1, 2, 3, 2], [4, 5, 4, 6], [7, 8, 9, 8], [1, 1, 2, 1], [5, 5, 6, 5]]);
    let room = hk_format::Room::parse(&bytes).unwrap();
    let r = region();
    let mut state = State::new();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 2;
    let player = Player::spawn(0, 0);
    let attack = &[[-450, 50], [-445, 50], [-445, 55], [-450, 55]][..];
    assert_eq!(state.edge(&r, &room, 2), [7, 8, 9, 8]);
    assert_eq!(state.edge(&r, &room, 4), [5, 5, 6, 5]);
    assert_eq!(state.edge(&r, &room, 3), [0; 4], "an inverted edge (an Activated Plat) is absent until the bit");
    let hit = swing(&mut state, &r, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]);
    assert_eq!((hit.broken, hit.door_sounds, hit.last_broken), (1, 0, None));
    assert!(state.broken(2) && !state.broken(0) && !state.broken(1));
    assert_eq!(state.edge(&r, &room, 2), [0; 4], "the gate of this scene opens");
    assert_eq!(state.edge(&r, &room, 4), [5, 5, 6, 5], "another scene's gate waits for its own bit");
    assert_eq!(state.edge(&r, &room, 3), [1, 1, 2, 1], "the inverted edge appears with the bit");
    assert_eq!(swing(&mut state, &r, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]).broken, 0, "once");
    state.restore_broken(3 * 128 + 7);
    assert_eq!(state.edge(&r, &room, 4), [0; 4], "a saved bit of scene 3 lifts the binding in scene 0");
    let mut saved: std::vec::Vec<usize> = std::vec::Vec::new();
    state.for_each_persistent_broken(1, |id| saved.push(id));
    assert!(saved.contains(&(3 * 128 + 7)));
    let mut saved: std::vec::Vec<usize> = std::vec::Vec::new();
    state.for_each_persistent_broken(0, |id| saved.push(id));
    assert!(saved.contains(&2), "the switch of the resident scene is a save item (flag 1)");
}

/// A switch with a wait in its flag word (the source's `Hit` state, then the gate's opening) sets its
/// bit when the wait runs out, or when the scene is left (FIXTURE_BANK: lever state 3, 20 ticks).
#[test]
fn a_switch_with_a_wait_opens_after_it_or_when_the_scene_is_left() {
    let r = region();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 2;
    let player = Player::spawn(0, 0);
    let attack = &[[-650, 50], [-645, 50], [-645, 55], [-650, 55]][..];
    let mut state = State::new();
    let hit = swing(&mut state, &r, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]);
    assert_eq!(hit.broken, 1, "the camera shakes at the hit");
    assert!(!state.broken(3));
    assert_eq!(swing(&mut state, &r, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]).broken, 0, "not twice");
    for _ in 0..19 {
        state.tick();
    }
    assert!(!state.broken(3), "still waiting");
    state.tick();
    assert!(state.broken(3), "the wait is over");
    let mut state = State::new();
    swing(&mut state, &r, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]);
    state.reset_scene(0);
    assert!(state.broken(3), "leaving the scene opens it, as a reload would");
}

#[test]
fn one_pass_edge_fill_matches_per_edge_filter() {
    let mut bytes = vec![0u8; 40 + 16 + 2 * 16 + 32 + 32768];
    bytes[..8].copy_from_slice(b"HKROOM02");
    bytes[8] = 1;
    bytes[12] = 1;
    bytes[28] = 2;
    bytes[46] = 1;
    bytes[48] = 1;
    for (i, e) in [[1i32, 2, 3, 2], [4, 5, 4, 6]].iter().enumerate() {
        for (j, v) in e.iter().enumerate() {
            let p = 56 + i * 16 + j * 4;
            bytes[p..p + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let room = hk_format::Room::parse(&bytes).unwrap();
    let filled = |state: &mut State| {
        let mut cache = [[0i32; 4]; 2];
        state.fill_edges(&region(), &room, &mut cache);
        let want: Vec<_> = (0..2).map(|i| state.edge(&region(), &room, i)).collect();
        assert_eq!(cache.to_vec(), want, "direct path");
        // The per-tick refreshed table must agree, and every mutator must
        // invalidate it so a stale table never answers edge().
        state.refresh_edges(&region(), &room);
        let cached: Vec<_> = (0..2).map(|i| state.edge(&region(), &room, i)).collect();
        assert_eq!(cached, want, "cached path");
        cached
    };
    let mut state = State::new();
    assert_eq!(filled(&mut state), vec![[1, 2, 3, 2], [4, 5, 4, 6]]);
    state.set_geo_edges(&[0, 9]);
    assert_eq!(state.edge(&region(), &room, 0), [0; 4], "set_geo_edges invalidates");
    assert_eq!(filled(&mut state), vec![[0; 4], [4, 5, 4, 6]]);
    state.break_object(0, 60);
    assert_eq!(state.edge(&region(), &room, 1), [0; 4], "break_object invalidates");
    assert_eq!(filled(&mut state), vec![[0; 4], [0; 4]]);
    let mut state = State::new();
    state.set_lifeblood_edges(&[1, 300]);
    assert_eq!(filled(&mut state), vec![[1, 2, 3, 2], [0; 4]]);
    state.set_lifeblood_edges(&[]);
    assert_eq!(state.edge(&region(), &room, 1), [4, 5, 4, 6], "set_lifeblood_edges invalidates");
    state.set_lifeblood_edges(&[1]);
    filled(&mut state);
    state.append_script_edges(&[0]);
    assert_eq!(state.edge(&region(), &room, 0), [0; 4], "scripted door invalidates cached collision");
    assert_eq!(filled(&mut state), vec![[0; 4], [0; 4]], "door and Lifeblood exclusions coexist");
    for _ in 0..16 {state.append_script_edges(&[0]);}
    assert_eq!(filled(&mut state), vec![[0; 4], [0; 4]], "repeated frame application does not consume capacity");
    state.set_lifeblood_edges(&[]);
    state.append_script_edges(&[]);
    assert_eq!(filled(&mut state), vec![[1, 2, 3, 2], [4, 5, 4, 6]], "region refresh clears prior exclusions");
}

// Minimal source room used to exercise cache identity independently of the
// current cooker tables. Distinct payloads can deliberately have equal counts.
fn edge_room_bytes(edges:&[[i32;4]])->Vec<u8> {
    let mut bytes=vec![0u8;40+16+edges.len()*16+32+32768];
    bytes[..8].copy_from_slice(b"HKROOM02");bytes[8]=1;bytes[12]=1;
    bytes[28..32].copy_from_slice(&(edges.len()as u32).to_le_bytes());
    bytes[46]=1;bytes[48]=1;
    for(i,e)in edges.iter().enumerate(){for(j,v)in e.iter().enumerate(){
        let p=56+i*16+j*4;bytes[p..p+4].copy_from_slice(&v.to_le_bytes());
    }}
    bytes
}

#[test]
fn edge_cache_reuses_immutable_source_and_invalidates_only_actual_mutations() {
    let bytes=edge_room_bytes(&[[1,2,3,2],[4,5,4,6]]);
    let room=hk_format::Room::parse(&bytes).unwrap();
    let r=region();let mut state=State::new();
    assert!(state.cached_actor_edges(&r,&room).is_none());
    assert!(state.refresh_edges(&r,&room));
    let mut expected=[[0;4];2];
    state.fill_edges_in_view(&r,&room,&r,&room,&mut expected);
    assert_eq!(state.cached_actor_edges(&r,&room).unwrap(),expected);
    for _ in 0..60 {
        state.set_geo_edges(&[]);state.set_lifeblood_edges(&[]);state.append_script_edges(&[]);
        assert!(!state.refresh_edges(&r,&room),"unchanged controllers retain terrain");
    }
    state.set_geo_edges(&[0]);
    assert!(state.cached_actor_edges(&r,&room).is_none());
    assert!(state.refresh_edges(&r,&room));
    assert_eq!(state.cached_actor_edges(&r,&room).unwrap()[0],[0;4]);
    state.set_geo_edges(&[0]);assert!(!state.refresh_edges(&r,&room));
    state.set_lifeblood_edges(&[1]);assert!(state.refresh_edges(&r,&room));
    state.set_lifeblood_edges(&[1]);state.append_script_edges(&[1]);
    assert!(!state.refresh_edges(&r,&room),"duplicate scripted binding is unchanged");
    state.set_lifeblood_edges(&[]);assert!(state.refresh_edges(&r,&room));
    state.append_script_edges(&[1]);assert!(state.refresh_edges(&r,&room));
    assert_eq!(state.edge(&r,&room,1),[0;4]);
    state.break_object(0, 60);assert!(state.refresh_edges(&r,&room));
    assert!(!state.break_object(0, 60));assert!(!state.refresh_edges(&r,&room));
    state.reset_scene(0);assert!(state.refresh_edges(&r,&room));
}

#[test]
fn edge_cache_distinguishes_equal_count_sources_regions_and_caches_oversized_room_prefix() {
    let a=edge_room_bytes(&[[1,2,3,2],[4,5,4,6]]);
    let b=edge_room_bytes(&[[11,12,13,12],[14,15,14,16]]);
    let a=hk_format::Room::parse(&a).unwrap();let b=hk_format::Room::parse(&b).unwrap();
    let r=region();let mut other=region();other.global_id=2;
    let mut state=State::new();state.break_object(0, 60);
    assert!(state.refresh_edges(&r,&a));assert_eq!(state.edge(&r,&a,1),[0;4]);
    // A source switch must never answer with the old cache, even before refresh.
    assert!(state.cached_actor_edges(&r,&b).is_none());
    assert_eq!(state.edge(&r,&b,0),[11,12,13,12]);
    assert!(state.refresh_edges(&r,&b));assert!(!state.refresh_edges(&r,&b));
    assert_eq!(state.cached_actor_edges(&r,&b).unwrap()[0],[11,12,13,12]);
    // Same scene bytes, different authored local bindings.
    assert_eq!(state.edge(&other,&b,1),[14,15,14,16]);
    assert!(state.refresh_edges(&other,&b));assert!(!state.refresh_edges(&other,&b));
    // 129 is Crossroads_10's chunk 237, the one cooked view in the catalogue
    // past the cap. It must still get a table for its first EDGE_CACHE edges:
    // refusing one made every terrain query rescan the bank's breakables, which
    // lost two VBlanks of pad service a tick and overflowed the queue on the disc.
    let edges=vec![[101,102,103,102];129];let big=edge_room_bytes(&edges);
    let big=hk_format::Room::parse(&big).unwrap();
    assert!(state.refresh_edges(&other,&big));
    assert!(!state.refresh_edges(&other,&big),"an oversized room caches its prefix once");
    assert_eq!(state.cached_actor_edges(&other,&big).unwrap(),edges);
    assert!(state.cached_actor_edges(&r,&big).is_none());
    assert!(state.cached_actor_edges(&other,&a).is_none());
    for i in 0..129 {assert_eq!(state.edge(&other,&big,i),edges[i]);}
    assert!(state.refresh_edges(&r,&a),"return from the oversized room rebuilds source");
}

#[test]
fn hazards_and_checkpoints_use_polygons_and_preserve_distant_spawn() {
    const P: hk_sim::Params = hk_sim::Params { half_width: 2, bottom: -2, top: 2, ..Params::ZERO };
    // One-region HKWMTA01 bank: a hazard and a checkpoint sharing TRIANGLE.
    fn put(b: &mut [u8], at: usize, v: i32) { b[at..at + 4].copy_from_slice(&v.to_le_bytes()); }
    let (regions, objects, polygons, points) = (160usize, 236usize, 332usize, 348usize);
    let mut bank = vec![0u8; 348 + 6 * 8];
    bank[..8].copy_from_slice(b"HKWMTA01");
    let total = bank.len() as i32;
    put(&mut bank, 52, total);
    put(&mut bank, 60, 5);
    for (i, (offset, count, stride)) in [(regions, 1, 76), (objects, 2, 48), (polygons, 2, 8), (points, 6, 8), (total as usize, 0, 2)].iter().enumerate() {
        put(&mut bank, 64 + i * 12, *offset as i32);
        put(&mut bank, 68 + i * 12, *count);
        put(&mut bank, 72 + i * 12, *stride);
    }
    put(&mut bank, regions, 1);
    put(&mut bank, regions + 64, 2);
    put(&mut bank, regions + 72, 2);
    for (o, (kind, extra)) in [(3i32, [150, 1 | 2 << 16, 0]), (4, [9000, 3000, -1])].iter().enumerate() {
        let at = objects + o * 48;
        bank[at + 8..at + 10].copy_from_slice(&(*kind as u16).to_le_bytes());
        for (i, v) in [100, 0, 200, 100].iter().enumerate() { put(&mut bank, at + 12 + i * 4, *v); }
        put(&mut bank, at + 28, o as i32);
        put(&mut bank, at + 32, 1);
        for (i, v) in extra.iter().enumerate() { put(&mut bank, at + 36 + i * 4, *v); }
        put(&mut bank, polygons + o * 8, (o * 3) as i32);
        put(&mut bank, polygons + o * 8 + 4, 3);
        for (i, p) in TRIANGLE.iter().enumerate() {
            put(&mut bank, points + (o * 3 + i) * 8, p[0]);
            put(&mut bank, points + (o * 3 + i) * 8 + 4, p[1]);
        }
    }
    let meta = hk_format::WorldMeta::parse(&bank).unwrap();
    let r = meta.region(0).unwrap();
    let missed = Player::spawn(185, 85);
    assert_eq!(world::hazard_contact(r, &missed, P), None);
    assert_eq!(world::checkpoint(r, &missed, P), None);
    let hit = Player::spawn(115, 20);
    assert_eq!(world::hazard_contact(r, &hit, P), Some((1, 2, -1)));
    assert_eq!(world::checkpoint(r, &hit, P), Some(([9000, 3000], -1)));
    let mut state = State::new();
    assert_eq!(state.hazard_contact(r, &missed, P, |_| false), None);
    assert_eq!(state.checkpoint(r, &missed, P), None);
    assert_eq!(state.hazard_contact(r, &hit, P, |_| false), Some((1, 2, -1)));
    assert_eq!(state.checkpoint(r, &hit, P), Some(([9000, 3000], -1)));
}

/// The per-region trigger table answers exactly what the whole-region scan
/// does, on every cooked disc bank, around every hazard and checkpoint and
/// across region changes and admissions.
#[test]
fn cached_triggers_match_the_region_scan_on_every_disc_bank() {
    let params = movement_params();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.hkpsx/world-metadata-packed");
    let mut banks: Vec<_> = std::fs::read_dir(&dir).expect("cooked disc banks").flatten()
        .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "hkwm")).collect();
    banks.sort();
    assert!(!banks.is_empty());
    let mut state = State::new();
    let (mut probes, mut hazards, mut checkpoints) = (0u32, 0u32, 0u32);
    for path in &banks {
        let bytes = std::fs::read(path).unwrap();
        let meta = hk_format::WorldMeta::parse(&bytes).unwrap();
        state.begin_world_admission();
        // Two passes in opposite region order so every region is rebound
        // after another region's table.
        for pass in 0..2 {
            for i in 0..meta.region_count() {
                let r = meta.region(if pass == 0 { i } else { meta.region_count() - 1 - i }).unwrap();
                let mut spots = Vec::new();
                for o in r.objects().flatten().filter(|o| o.kind() == world::META_HAZARD || o.kind() == world::META_CHECKPOINT) {
                    let b = o.bounds();
                    for sx in 0..9 { for sy in 0..9 {
                        let x = b[0] - hk_sim::ONE + (b[2] - b[0] + 2 * hk_sim::ONE) / 8 * sx;
                        let y = b[1] - hk_sim::ONE + (b[3] - b[1] + 2 * hk_sim::ONE) / 8 * sy;
                        spots.push((x, y));
                    }}
                }
                let b = r.bounds();
                for sx in 0..5 { for sy in 0..5 { spots.push((b[0] + (b[2] - b[0]) / 4 * sx, b[1] + (b[3] - b[1]) / 4 * sy)); } }
                for (x, y) in spots {
                    let player = Player::spawn(x, y);
                    let hazard = world::hazard_contact(r, &player, params);
                    let checkpoint = world::checkpoint(r, &player, params);
                    assert_eq!(state.hazard_contact(r, &player, params, |_| false), hazard, "{} region {} at {x},{y}", path.display(), r.global_id());
                    assert_eq!(state.checkpoint(r, &player, params), checkpoint, "{} region {} at {x},{y}", path.display(), r.global_id());
                    probes += 1;
                    hazards += u32::from(hazard.is_some());
                    checkpoints += u32::from(checkpoint.is_some());
                }
            }
        }
    }
    assert!(hazards > 0 && checkpoints > 0, "{probes} probes: {hazards} hazard and {checkpoints} checkpoint hits");
}

/// `State::gate`'s decoded list answers what the bank scan does, around every
/// gate of every cooked disc bank, for both facings, UP, recoil and the
/// collider delay, across admissions.
#[test]
fn cached_gates_match_the_bank_scan() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.hkpsx/world-metadata-packed");
    let mut banks: Vec<_> = std::fs::read_dir(&dir).expect("cooked disc banks").flatten()
        .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "hkwm")).collect();
    banks.sort();
    let mut state = State::new();
    let key = |g: world::Gate| (g.target_scene, g.target_region, g.bounds, g.spawn, g.entry_vy(), g.side, g.delay_ticks);
    let (mut probes, mut taken) = (0u32, 0u32);
    for path in &banks {
        let bytes: &'static [u8] = Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
        use_bank(bytes);
        state.begin_world_admission();
        let scene = hk_format::WorldMeta::parse(bytes).unwrap().scene_id() as usize;
        let gates: Vec<_> = world::gates(scene).collect();
        for g in &gates {
            let b = g.bounds;
            for sx in 0..5 { for sy in 0..5 {
                let x = b[0] - hk_sim::ONE + (b[2] - b[0] + 2 * hk_sim::ONE) / 4 * sx;
                let y = b[1] - hk_sim::ONE + (b[3] - b[1] + 2 * hk_sim::ONE) / 4 * sy;
                for facing in [-1, 1] { for up in [false, true] { for recoiling in [false, true] {
                    for ticks in [0, g.delay_ticks as u32, 10_000] {
                        let mut player = Player::spawn(x, y);
                        player.facing = facing;
                        let body = [x - hk_sim::ONE / 4, y - hk_sim::ONE, x + hk_sim::ONE / 4, y];
                        let want = world::gate(scene, &player, body, up, recoiling, ticks);
                        assert_eq!(state.gate(scene, &player, body, up, recoiling, ticks).map(key), want.map(key),
                                   "{} at {x},{y}", path.display());
                        probes += 1;
                        taken += u32::from(want.is_some());
                    }
                }}}
            }}
        }
        // Another scene's id while this bank is admitted: no gate.
        assert!(state.gate(scene + 1, &Player::spawn(0, 0), [0; 4], true, false, 10_000).is_none());
    }
    assert!(taken > 0, "{probes} probes");
}

fn movement_params() -> hk_sim::Params {
    hk_sim::Params { speed: 8 * hk_sim::ONE, jump: 16 * hk_sim::ONE, gravity: 48 * hk_sim::ONE, fall: 20 * hk_sim::ONE, hold_ticks: 12, min_ticks: 5, half_width: hk_sim::ONE / 4, bottom: -hk_sim::ONE, top: 0, ..hk_sim::Params::ZERO }
}
fn room_with_edges(edges: &[[i32; 4]]) -> Vec<u8> {
    let mut bytes = vec![0u8; 40 + 16 + edges.len() * 16 + 32 + 32768];
    bytes[..8].copy_from_slice(b"HKROOM02");
    bytes[8] = 1;
    bytes[12] = 1;
    bytes[28..32].copy_from_slice(&(edges.len() as u32).to_le_bytes());
    bytes[46] = 1;
    bytes[48] = 1;
    for (i, edge) in edges.iter().enumerate() {
        for (j, value) in edge.iter().enumerate() {
            let p = 56 + i * 16 + j * 4;
            bytes[p..p + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}
#[test]
fn vertical_prefetch_rejects_solid_floor_and_allows_real_downward_exit() {
    use hk_sim::ONE;
    let bounds = [-5 * ONE, 0, 5 * ONE, 10 * ONE];
    let mut player = Player::spawn(0, 2 * ONE);
    player.vy = -4 * ONE;
    let before = player;
    let floor = [-5 * ONE, ONE, 5 * ONE, ONE];
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 1, |_| floor),
        None
    );
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 0, |_| [0; 4]),
        Some(-ONE / 16)
    );
    assert_eq!(player, before, "look-ahead must not modify gameplay");
}
#[test]
fn vertical_prefetch_rejects_ceiling_and_short_jump_apex() {
    use hk_sim::ONE;
    let bounds = [-5 * ONE, 0, 5 * ONE, 10 * ONE];
    let mut player = Player::spawn(0, 9 * ONE);
    player.vy = 12 * ONE;
    let ceiling = [-5 * ONE, 9 * ONE + ONE / 2, 5 * ONE, 9 * ONE + ONE / 2];
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 1, |_| ceiling),
        None
    );
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 0, |_| [0; 4]),
        Some(10 * ONE + ONE / 16)
    );
    player.y = 8 * ONE;
    player.vy = 6 * ONE;
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 0, |_| [0; 4]),
        None
    );
}
#[test]
fn vertical_prefetch_respects_removed_owned_floor_and_thirty_tick_bound() {
    use hk_sim::ONE;
    let bounds = [-5 * ONE, 0, 5 * ONE, 10 * ONE];
    let mut player = Player::spawn(0, 2 * ONE);
    player.vy = -4 * ONE;
    let bytes = room_with_edges(&[
        [4 * ONE, 0, 4 * ONE, 4 * ONE],
        [-5 * ONE, ONE, 5 * ONE, ONE],
    ]);
    let room = hk_format::Room::parse(&bytes).unwrap();
    let mut state = State::new();
    let r = region();
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 2, |i| state
            .edge(&r, &room, i)),
        None
    );
    state.break_object(0, 60);
    assert_eq!(
        world::vertical_exit(bounds, &player, movement_params(), 2, |i| state
            .edge(&r, &room, i)),
        Some(-ONE / 16)
    );
    let mut params = movement_params();
    params.gravity = 0;
    player.vy = -ONE;
    let calls = std::cell::Cell::new(0);
    assert_eq!(
        world::vertical_exit(bounds, &player, params, 1, |_| {
            calls.set(calls.get() + 1);
            [0; 4]
        }),
        None
    );
    assert_eq!(
        calls.get(),
        30,
        "a body that does not move sideways makes one terrain sweep per step, at most thirty steps"
    );
}
#[test]
fn generated_region_prefetch_falls_back_horizontally_when_floor_blocks_drop() {
    use hk_sim::ONE;
    use_bank(SCENE0_BANK);
    let bank = hk_format::WorldMeta::parse(SCENE0_BANK).unwrap();
    let bounds_of = |global: u32| bank.region_by_global_id(global).unwrap().bounds();
    let candidate = bank.regions()
            .find_map(|meta| {
                let r = scene0_region(meta.global_id() as usize);
                let neighbours: Vec<u32> = meta.neighbours().flatten().filter(|&n| bank.region_by_global_id(n).is_some()).collect();
                let x = r.bounds[0] + (r.bounds[2] - r.bounds[0]) / 2;
                let y = r.bounds[1] + 2 * ONE;
                let horizontal = neighbours.iter().copied().find(|&n| {
                    world::contains(bounds_of(n), r.bounds[2] + ONE / 16, y)
                });
                let downward = neighbours.iter().copied().find(|&n| {
                    world::contains(bounds_of(n), x, r.bounds[1] - ONE / 16)
                });
                match (horizontal, downward) {
                    (Some(h), Some(d)) if h != d => Some((r.global_id - 1, x, y, h as usize - 1, d as usize - 1)),
                    _ => None,
                }
            })
            .expect("generated room table must contain horizontal/downward alternatives");
    let (index, x, y, horizontal, downward) = candidate;
    let r = world::resident(index).unwrap();
    let mut player = Player::spawn(x, y);
    player.vy = -4 * ONE;
    let bytes = room_with_edges(&[[
        r.bounds[0] - ONE,
        r.bounds[1] + ONE,
        r.bounds[2] + ONE,
        r.bounds[1] + ONE,
    ]]);
    let room = hk_format::Room::parse(&bytes).unwrap();
    let state = State::new();
    assert_eq!(
        world::upcoming(index, &player, &room, &state, movement_params()),
        Some(horizontal)
    );
    let bytes = room_with_edges(&[]);
    let empty = hk_format::Room::parse(&bytes).unwrap();
    assert_eq!(
        world::upcoming(index, &player, &empty, &state, movement_params()),
        Some(downward)
    );
}

#[test]
fn door1_mask_survives_region_entry_outside_its_collider() {
    let _lock = render::TEST_LOCK.lock().unwrap();
    // Original level6:12793 state38 owns FSM12055 -> renderer11301.
    // Region14 includes the mask but not Door1's x59.59 collision/attack shape.
    use_bank(SCENE0_BANK);
    let (owner, _, fade) = scene0_breakables().into_iter().find(|b| b.0 == 38 && b.2 == 60).unwrap();
    let distant = scene0_regions().into_iter().map(|(_, r)| r).find(|r|
        world::contains(r.bounds, 84 * hk_sim::ONE + hk_sim::ONE/32, 11 * hk_sim::ONE + hk_sim::ONE/2))
        .unwrap();
    let distant = &distant;
    let bank = world::bank_region(distant).unwrap();
    assert!(!world::breakables(bank).any(|b| b.id() == owner));
    let bindings: Vec<(usize, Vec<u16>)> = world::remote_masks(bank).filter(|m| m.0 == owner)
        .map(|(o, _, fade)| (o, fade.draws().collect())).collect();
    assert!(!bindings.is_empty());
    let mut state = State::new();
    state.break_object(owner, fade);
    for _ in 0..30 { state.tick(); }
    for binding in &bindings {
        // Isolate a single application to avoid sharing the rendering stub
        // with unrelated fade tests run by the native parallel test harness.
        assert_eq!(state.fade_left[binding.0],30);
    }
    state.apply(distant, shaman::BONE_GATE_ID);
    let gains = render::GAINS.lock().unwrap().clone();
    for binding in &bindings { for draw in &binding.1 {
        assert!(gains.contains(&(*draw as usize,64)));
    }}
    for _ in 0..30 { state.tick(); }
    state.apply(distant, shaman::BONE_GATE_ID);
    let gains = render::GAINS.lock().unwrap().clone();
    for binding in &bindings { for draw in &binding.1 {
        assert!(gains.contains(&(*draw as usize,0)));
    }}
    assert!(state.broken(owner));
}

#[test]
fn actual_crawler_spawn_resolves_against_complete_cooked_terrain() {
    use hk_sim::{resolve_actor_spawn, Params, ONE};
    use_bank(SCENE0_BANK);
    for source_id in [12546,12548] {
        let (index,region,placement,spec)=scene0_regions().into_iter().find_map(|(index,r)| {
            world::region_actors(&r).find(|(p,_)| p.source_id==source_id &&
                world::contains(r.bounds,p.x,p.y)).map(|(p,s)|(index,r,p,s))
        }).expect("authored Tutorial crawler activation region");
        let region=&region;
        let path=format!("{}/../data/regions/chunk_{}.hk",env!("CARGO_MANIFEST_DIR"),index+1);
        let bytes=std::fs::read(path).unwrap();let room=hk_format::Room::parse(&bytes).unwrap();
        let state=State::new();let b=spec.bounds;
        let p=Params { speed:spec.walk.speed, gravity:60*ONE, fall:100*ONE, half_width:(b[2]-b[0])/2, bottom:b[1], top:b[3], ..Params::ZERO };
        let mut body=Player::spawn(placement.x+b[0]+p.half_width,placement.y);
        assert!(resolve_actor_spawn(&mut body,p,room.counts[5],|i|state.edge(region,&room,i)));
        assert_eq!(body.y,if source_id==12548 {331776} else {placement.y});
        for _ in 0..60 {body.step(p,0,false,room.counts[5],|i|state.edge(region,&room,i));}
        assert!(body.grounded);
        if source_id==12548 {assert_eq!(body.y,331776);}
    }
}

#[test]
fn authored_inverse_remask_bindings_preserve_one_controller_across_regions() {
    use hk_sim::{Params, ONE};
    // The catalogue belongs to the scene, so it is read once from the admitted
    // bank rather than borrowed from whichever region happens to be resident.
    use_bank(SCENE0_BANK);
    let masks:Vec<_>=world::reveal_masks(0).collect();
    let index=masks.iter().position(|m|m.source_id==12038).expect("source inverse_remask_right FSM");
    assert_eq!(masks[index].fade_ticks,30);
    assert_eq!(masks[index].initial_opacity,0);
    // The cooked AABB of the authored trigger, which is what the tick tests
    // before it asks the bank for the polygon itself.
    assert_eq!(masks[index].bounds,[10462305,822671,13202367,2153911]);
    let p=Params { half_width:ONE/4, bottom:-ONE, ..Params::ZERO };
    let inside=Player::spawn(180*ONE,20*ONE);
    let outside=Player::spawn(154*ONE,20*ONE);
    let reaches=|c:usize,body:[i32;4]|world::reveal_trigger_reaches(0,c,body);
    let mut controller=reveal_masks::State::new();controller.scene_ready(0,world::reveal_masks(0));
    for _ in 0..30 {controller.tick(&outside,p,reaches);}
    assert_eq!(controller.opacity(index),0);
    for _ in 0..15 {controller.tick(&inside,p,reaches);}
    assert_eq!(controller.opacity(index),64);
    // Idle opacity still answers per controller while no scene is bound.
    assert_eq!(world::reveal_initial_opacity(0,index),0);
    let mut binding_count=0;
    for (id,region) in scene0_regions() {
        let region=&region;
        // Re-readying mid-tween must not restart it, however many regions of
        // the scene the hero walks through while a mask is fading.
        controller.scene_ready(0,world::reveal_masks(0));assert_eq!(controller.opacity(index),64);
        let path=format!("{}/../data/regions/chunk_{}.hk",env!("CARGO_MANIFEST_DIR"),id+1);
        let bytes=std::fs::read(path).unwrap();let room=hk_format::Room::parse(&bytes).unwrap();
        for binding in world::reveal_bindings(region) {
            assert!((binding.controller as usize)<masks.len());
            assert!((binding.draw as usize)<room.counts[2]);
            if binding.controller as usize==index {binding_count+=1;}
        }
    }
    assert!(binding_count>1,"revealed source sprite spans several residency regions");
    for _ in 0..30 {controller.tick(&outside,p,reaches);}
    assert_eq!(controller.opacity(index),0);
}


#[test]
fn active_fades_match_full_timer_reference_including_simultaneous_expiry() {
    let mut state=State::new();let mut reference=[0u16;world::BREAKABLES_PER_SCENE];
    for (id,ticks) in [(0,0),(1,1),(31,17),(32,17),(63,2),(96,17),(127,65535)] {
        assert!(state.break_object(id,ticks));reference[id]=ticks;
    }
    for tick in 0..65536 {
        state.tick();for time in &mut reference{*time=time.saturating_sub(1);}
        assert_eq!(state.fade_left,reference,"timer tick{tick}");
        if tick==7 {assert!(!state.break_object(31,100),"repeat hits never restart");}
    }
}
#[test]
fn scene_reset_clears_only_its_transient_active_fades_and_allows_reactivation() {
    use_bank(SCENE0_BANK);
    let all=scene0_breakables();
    let (b,_,_)=all.iter().copied().find(|b|!b.1).expect("authored transient breakable");
    // A persistent object's fade is the one a scene reset must leave running.
    let (other,_,_)=all.iter().copied().find(|b|b.1).expect("authored persistent breakable");
    let mut state=State::new();assert!(state.break_object(b,19));
    assert!(state.break_object(other,19));
    state.tick();assert_eq!(state.fade_left[b],18);assert_eq!(state.fade_left[other],18);
    state.reset_scene(0);assert_eq!(state.fade_left[b],0);
    state.tick();assert_eq!(state.fade_left[b],0);assert_eq!(state.fade_left[other],17);
    assert!(state.break_object(b,2));
    state.tick();assert_eq!(state.fade_left[b],1);state.tick();assert_eq!(state.fade_left[b],0);
    let clean=State::new();assert!(clean.fade_left.iter().all(|&n|n==0));
}


#[test]
fn scoped_edge_reader_matches_direct_queries_across_mutations_sources_and_fallback() {
    let a=edge_room_bytes(&[[1,2,3,2],[4,5,4,6]]);
    let b=edge_room_bytes(&[[11,12,13,12],[14,15,14,16]]);
    let a=hk_format::Room::parse(&a).unwrap();let b=hk_format::Room::parse(&b).unwrap();
    let r=region();let mut state=State::new();
    let check=|state:&mut State,room:&hk_format::Room| {
        let direct:Vec<[i32;4]>=(0..room.counts[5]).map(|i|state.edge(&r,room,i)).collect();
        let read=state.edge_reader(&r,room);
        for (i,want) in direct.into_iter().enumerate(){assert_eq!(read(i),want);}
    };
    check(&mut state,&a);state.refresh_edges(&r,&a);check(&mut state,&a);check(&mut state,&b);
    state.break_object(0,60);check(&mut state,&a);state.refresh_edges(&r,&a);check(&mut state,&a);
    state.set_geo_edges(&[0]);check(&mut state,&a);state.refresh_edges(&r,&a);check(&mut state,&a);
    let big=edge_room_bytes(&vec![[101,102,103,102];129]);
    let big=hk_format::Room::parse(&big).unwrap();state.refresh_edges(&r,&big);check(&mut state,&big);
}

#[test]
fn foreign_view_exclusions_follow_segments_not_local_indices() {
    use hk_sim::ONE;
    let a=[ONE,0,2*ONE,0];let b=[3*ONE,0,4*ONE,0];
    let c=[5*ONE,0,6*ONE,0];
    let source_bytes=edge_room_bytes(&[a,b]);
    let target_bytes=edge_room_bytes(&[c,[a[2],a[3],a[0],a[1]],b]);
    let source=hk_format::Room::parse(&source_bytes).unwrap();
    let target=hk_format::Room::parse(&target_bytes).unwrap();
    let current=region();let mut other=region();other.global_id=2;
    let mut state=State::new();state.set_geo_edges(&[0]);
    state.set_lifeblood_edges(&[1,999]);
    assert_eq!(state.edge_in_view(&current,&source,&other,&target,0),c);
    assert_eq!(state.edge_in_view(&current,&source,&other,&target,1),[0;4]);
    assert_eq!(state.edge_in_view(&current,&source,&other,&target,2),[0;4]);
    other.scene=1-current.scene;
    assert_eq!(state.edge_in_view(&current,&source,&other,&target,1),[a[2],a[3],a[0],a[1]]);
}

#[test]
fn actor_terrain_scratch_matches_direct_filter_for_both_views_and_mutations() {
    let source_bytes=edge_room_bytes(&[[1,2,3,2],[4,5,4,6]]);
    let target_bytes=edge_room_bytes(&[[4,6,4,5],[7,8,9,8],[1,2,3,2]]);
    let source=hk_format::Room::parse(&source_bytes).unwrap();
    let target=hk_format::Room::parse(&target_bytes).unwrap();
    let active=region();let other=region();
    let check=|state:&State,r:&Region,room:&hk_format::Room| {
        let mut scratch=vec![[0;4];room.counts[5]];
        state.fill_edges_in_view(&active,&source,r,room,&mut scratch);
        assert_eq!(scratch,(0..room.counts[5]).map(|i|state.edge_in_view(&active,&source,r,room,i)).collect::<Vec<_>>());
    };
    let mut state=State::new();
    for step in 0..5 {
        match step {
            1=>{state.set_geo_edges(&[0,999]);state.set_lifeblood_edges(&[1]);},
            2=>{state.break_object(0,60);},
            3=>{state.set_geo_edges(&[]);state.set_lifeblood_edges(&[]);},
            4=>{state.reset_scene(active.scene);},
            _=>{}
        }
        check(&state,&active,&source);check(&state,&other,&target);
        state.refresh_edges(&active,&source);
        check(&state,&active,&source);check(&state,&other,&target);
    }
}

mod nail_data {
    include!("../data/params.rs");
}

fn mound_packs() -> (usize, Vec<(Region, Vec<u8>)>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let data = std::fs::read_to_string(root.join("data/shaman.rs")).unwrap();
    let scene: usize = data.lines().find_map(|l| l.strip_prefix("pub const SHAMAN_SCENE:usize="))
        .unwrap().trim_end_matches(';').parse().unwrap();
    let bank = std::fs::read(root.join(format!(".hkpsx/world-metadata-packed/scene_{scene}.hkwm"))).unwrap();
    let bytes = Box::leak(bank.into_boxed_slice());
    use_bank(bytes);
    let meta = hk_format::WorldMeta::parse(bytes).unwrap();
    let packs: Vec<_> = meta.regions().map(|m| {
        let id = m.global_id() as usize;
        let room = std::fs::read(root.join(format!("data/regions/chunk_{id}.hk"))).unwrap();
        (world::resident(id - 1).unwrap(), room)
    }).collect();
    (scene, packs)
}

/// One life and one terrain state from the regenerated wake floor to the Baldur corridor.
/// No prior plank damage, warps or edge overrides. This exercises traversal
/// only; contact with enemies, spell combat and the exit still need guest runs.
#[test]
#[ignore = "requires the local Shaman Temple scene bank and room packs"]
fn mound_wake_to_baldur() {
    let (scene, packs) = mound_packs();
    mound_approach(scene, &packs);
}

fn mound_approach(scene: usize, packs: &[(Region,Vec<u8>)]) -> (Player,State,Nail,u32) {
    use nail_data::{ATTACK_PARAMS, NAIL_POLYGONS, PARAMS};
    let mut state = State::new();
    // WAKE_AT from the regenerated Shaman marker. The bench releases control grounded.
    let mut player = Player::spawn(3014656, 550543);
    player.grounded = true;
    let mut nail = Nail::new();
    let mut count = 0;
    let mut ticks = 0;
    let mut run = |dir: i32, frames: u32, jump: u32, delay: u32, attack: Option<(u32,i32)>| {
        for t in 0..frames {
            let (region, pack) = packs.iter().find(|(r,_)| world::contains(r.bounds, player.x, player.y))
                .unwrap_or_else(|| panic!("outside Mound on tick {ticks}"));
            let room = hk_format::Room::parse(pack).unwrap();
            {
                let (edges, edge) = state.knight_reader(region, &room, &[]);
                player.step(PARAMS, if t < delay {0} else {dir}, t < jump, edges, edge);
            }
            let (press, vertical) = attack.map_or((false, 0), |(start, aim)| {
                (t >= start && (t-start) % 27 == 0, aim)
            });
            count += u32::from(nail.tick(ATTACK_PARAMS, press, vertical, &mut player));
            let body = [player.x - PARAMS.half_width, player.y + PARAMS.bottom,
                        player.x + PARAMS.half_width, player.y + PARAMS.top];
            swing(&mut state, region, &nail, ATTACK_PARAMS, NAIL_POLYGONS, &player, count, body);
            let bank = world::bank_region(region).unwrap();
            assert_eq!(world::hazard_contact(bank, &player, PARAMS), None, "hazard on tick {ticks}");
            ticks += 1;
        }
    };
    // Direction, duration, jump hold, steering delay, optional (first strike, aim).
    // Strike the east barricade, then jump and cut the ceiling from below.
    run(0, 30, 0, 0, None);
    run(1, 238, 0, 0, None);
    run(1, 80, 0, 0, Some((0, 0)));
    for (dir, frames, jump) in [
        (1,211,0), (1,48,34), (0,20,0), (1,31,24), (0,30,0),
        (1,2,0), (1,38,24), (0,26,0), (1,21,0),
    ] { run(dir, frames, jump, 0, None); }
    run(0, 60, 22, 0, Some((12, 1)));
    run(1, 12, 12, 9, None);
    for (dir, frames, jump) in [
        (0,40,0), (-1,30,24), (0,30,0), (-1,6,0), (-1,25,12), (0,25,0), (-1,3,0),
    ] { run(dir, frames, jump, 0, None); }
    // Rise before steering around the low shelf. Finish the climb, then turn west.
    run(-1, 39, 39, 23, None);
    for (dir, frames, jump) in [
        (0,21,0), (1,32,32), (0,28,0), (-1,31,31), (0,29,0), (-1,38,38), (0,22,0),
        (-1,25,5), (0,20,0), (-1,82,34), (0,20,0), (-1,64,28), (0,30,0),
    ] { run(dir, frames, jump, 0, None); }
    // Two stacked floor planks. Double back through the lower tunnel.
    run(0, 27, 1, 0, Some((0, -1)));
    run(0, 60, 1, 0, Some((0, -1)));
    for (dir, frames, jump) in [
        (1,34,0), (1,39,16), (0,20,0), (1,6,0), (1,40,16), (0,50,0), (-1,134,0),
        (-1,27,12), (0,30,0), (-1,46,34), (0,25,0), (-1,4,0), (-1,37,20), (0,30,0),
        (1,27,24), (0,35,0), (1,2,0), (1,27,16), (0,35,0), (-1,39,20), (0,30,0),
        (-1,4,0), (-1,50,20), (0,25,0), (-1,61,34), (0,25,0), (-1,40,16),
        (0,40,0), (1,18,0), (1,42,12), (0,50,0),
    ] { run(dir, frames, jump, 0, None); }
    // Drop through the last plank into the corridor facing the Elder Baldur.
    run(0, 30, 1, 0, Some((0, -1)));
    run(0, 60, 0, 0, None);
    run(-1, 99, 0, 0, None);
    let broken: Vec<_> = (0..world::BREAKABLES_PER_SCENE)
        .filter(|&n| state.broken(scene * world::BREAKABLES_PER_SCENE + n)).collect();
    assert_eq!(broken, [7, 9, 10, 25, 28, 29, 30, 35, 37]);
    let (x, y) = (player.x as f64 / 65536., player.y as f64 / 65536.);
    eprintln!("Mound {ticks} ticks, {count} swings, {broken:?} at {x:.3},{y:.3}");
    assert!(player.grounded && player.facing == -1);
    assert!((55.2..55.4).contains(&x) && (21.3..21.5).contains(&y));
    (player,state,nail,count)
}

/// The broad sweep below can start inside solid terrain and force a downward swing
/// while grounded. Approach the Mound barricades from their actual entry sides,
/// using only movement, jump and the unmodified nail. This isolates each approach
/// from enemies and the route between them.
#[test]
#[ignore = "requires the local Shaman Temple scene bank and room packs"]
fn mound_planks_yield_to_the_starting_nail() {
    use nail_data::{ATTACK_PARAMS, NAIL_POLYGONS, PARAMS};
    let (scene, packs) = mound_packs();
    let q = |v: f64| (v * 65536.).round() as i32;
    let units = |v: i32| f64::from(v) / 65536.;
    for (x, y, dir, vertical, owners) in [
        (79., 7.39, 1, 0, &[7, 9, 37, 10, 35][..]),
        (137.5, 18.39, 0, 1, &[25]),
        (99., 40.65, 0, -1, &[28, 30]),
        (69., 33.66, 0, -1, &[29]),
        (51.5, 34.39, -1, 0, &[38, 8, 36, 11, 6]),
        (45.8, 20.52, 0, -1, &[26, 31, 24]), // Big Baldur's corridor, not the cavity above it.
        (45.8, 20.52, 0, 1, &[27]),          // Optional overhead plank.
    ] {
        let mut state = State::new();
        let mut player = Player::spawn(q(x), q(y + 0.25));
        let mut nail = Nail::new();
        let mut count = 0;
        let mut start = None;
        let mut next = 0;
        let mut pressed = 0;
        let id = |owner: usize| scene * world::BREAKABLES_PER_SCENE + owner;
        for tick in 0..300 {
            let (region, pack) = packs.iter().find(|(r,_)| world::contains(r.bounds, player.x, player.y)).unwrap();
            let room = hk_format::Room::parse(pack).unwrap();
            state.refresh_edges(region, &room);
            if start.is_none() && player.grounded {
                assert!((units(player.y) - y).abs() < 0.06, "floor at {x} is {}", units(player.y));
                start = Some(tick);
            }
            let moving = start.is_some();
            let launch = moving && vertical != 0 && player.grounded && nail.ready();
            if launch { pressed = tick; }
            let jumping = launch || (vertical > 0 && moving && tick - pressed < 22);
            player.step(PARAMS, if moving {dir} else {0}, jumping, room.counts[5], |i| state.edge(region, &room, i));
            let attack = moving && match vertical {
                1 => tick - pressed == 12,
                -1 => launch,
                _ => (tick - start.unwrap()) % 27 == 0,
            };
            count += u32::from(nail.tick(ATTACK_PARAMS, attack, vertical, &mut player));
            let body = [player.x - PARAMS.half_width, player.y + PARAMS.bottom,
                        player.x + PARAMS.half_width, player.y + PARAMS.top];
            swing(&mut state, region, &nail, ATTACK_PARAMS, NAIL_POLYGONS, &player, count, body);
            while next < owners.len() && state.broken(id(owners[next])) {
                eprintln!("from {x} owner {} tick {tick} swing {count} kind {} at {:.2},{:.2}",
                          owners[next], nail.kind, units(player.x), units(player.y));
                next += 1;
            }
            if next == owners.len() { break; }
        }
        assert_eq!(next, owners.len(), "from {x} at {},{} expected {owners:?}", units(player.x), units(player.y));
        // A neighboring region may only carry three sides of a clipped box.
        let mut sides = vec![std::collections::BTreeSet::new(); owners.len()];
        for (region, pack) in &packs {
            let room = hk_format::Room::parse(pack).unwrap();
            state.refresh_edges(region, &room);
            for plank in world::breakables(world::bank_region(region).unwrap()) {
                if let Some(i) = owners.iter().position(|&n| plank.id() == id(n)) {
                    for edge in plank.edges() {
                        sides[i].insert(room.edge(edge as usize));
                        assert_eq!(state.edge(region, &room, edge as usize), [0; 4]);
                    }
                }
            }
        }
        assert!(sides.iter().all(|s| s.len() == 4), "missing plank sides from {x}");
        state.reset_scene(scene);
        assert!(owners.iter().all(|&n| !state.broken(id(n))), "temporary planks stayed broken at {x}");
    }
}

/// Sweep positions, facings and all four swing shapes. Real nail receivers must
/// answer. A toll or scripted gate shares the same bank records but must refuse
/// every swing, then open only after its own sender and the full authored wait.
#[test]
fn every_breakable_on_every_disc_bank_can_be_struck_open() {
    mod toll { include!("../data/toll.rs"); }
    mod shaman { include!("../data/shaman.rs"); }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.hkpsx/world-metadata-packed");
    let mut banks: Vec<_> = std::fs::read_dir(&dir).expect("cooked disc banks").flatten()
        .map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "hkwm")).collect();
    banks.sort();
    let (mut objects, mut unreachable) = (0u32, Vec::new());
    let step = hk_sim::ONE / 2;
    for path in &banks {
        let bytes: &'static [u8] = Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
        use_bank(bytes);
        let meta = hk_format::WorldMeta::parse(bytes).unwrap();
        let scene = meta.scene_id() as usize;
        for m in meta.regions() {
            let global = m.global_id() as usize;
            if world::scene_of(global - 1) != scene { continue; }
            let region = world::resident(global - 1).expect("region resident in its bank");
            for b in world::breakables(m) {
                if b.secret().is_some() { continue; }
                objects += 1;
                let bounds = b.bounds();
                let mut state = State::new();
                let mut found = false;
                'search: for kind in 0..4u16 {
                    let mut nail = Nail::new();
                    nail.active = true;
                    nail.age = 3;
                    nail.kind = kind;
                    let mut x = bounds[0] - 5 * hk_sim::ONE;
                    while x <= bounds[2] + 5 * hk_sim::ONE {
                        let mut y = bounds[1] - 5 * hk_sim::ONE;
                        while y <= bounds[3] + 5 * hk_sim::ONE {
                            for facing in [-1, 1] {
                                let mut player = Player::spawn(x, y);
                                player.facing = facing;
                                let body = [x - hk_sim::ONE / 4, y - hk_sim::ONE, x + hk_sim::ONE / 4, y];
                                let hit = swing(&mut state, &region, &nail, nail_data::ATTACK_PARAMS, nail_data::NAIL_POLYGONS, &player, 1, body);
                                // A switch counts the source's wait out (at most 1,023 ticks) before its bit is set.
                                if hit.broken > 0 && !state.broken(b.id()) {
                                    for _ in 0..1024 { state.tick(); }
                                }
                                if state.broken(b.id()) { found = true; break 'search; }
                            }
                            y += step;
                        }
                        x += step;
                    }
                }
                // Identify external senders by their own cooked destinations, never
                // by a failure to hit or by the very receiver flags under test.
                let paid = toll::MACHINES.iter().any(|m| m.scene == scene && m.id == b.id() && m.id < toll::STATION_IDS);
                let scripted = b.id() == shaman::BONE_GATE_ID;
                if paid || scripted {
                    assert_ne!(paid, scripted);
                    assert!(!found, "a nail bypassed gate {}", b.id());
                    for _ in 0..1024 { state.tick(); }
                    assert!(!state.broken(b.id()), "a nail queued gate {}", b.id());
                    let wait = if paid {
                        assert!(state.toll_paid(b.id(), toll::TOLL_WAIT));
                        toll::TOLL_WAIT
                    } else {
                        assert!(state.open_scripted_gate(b.id(), shaman::BONE_GATE_WAIT));
                        shaman::BONE_GATE_WAIT
                    };
                    for _ in 0..wait {
                        assert!(!state.broken(b.id()), "early gate {}", b.id());
                        state.tick();
                    }
                    assert!(state.broken(b.id()), "gate {} still closed after {wait} ticks", b.id());
                } else if !found {
                    unreachable.push((path.file_name().unwrap().to_string_lossy().into_owned(), global, b.id(), bounds));
                }
            }
        }
    }
    eprintln!("{objects} records over {} banks, {} unreachable nail receivers", banks.len(), unreachable.len());
    for u in &unreachable { eprintln!("  never breaks: {u:?}"); }
    assert!(objects > 0);
    assert!(unreachable.is_empty(), "{unreachable:?}");
}

/// Every remote binding (KIND_REMOTE_ART) of every scene 0 view: the state of an
/// object another view lists reaches the draws and the colliders this view holds.
#[test]
fn remote_art_follows_scene_state_in_every_scene0_view() {
    use hk_format::world_meta::KIND_REMOTE_ART;
    let _lock = render::TEST_LOCK.lock().unwrap();
    use_bank(SCENE0_BANK);
    let mut checked = [0usize; 3];
    for (index, region) in scene0_regions() {
        let bank = world::bank_region(&region).unwrap();
        let path = format!("{}/../data/regions/chunk_{}.hk", env!("CARGO_MANIFEST_DIR"), index + 1);
        let bytes = std::fs::read(path).unwrap();
        let room = hk_format::Room::parse(&bytes).unwrap();
        for (object, entry) in bank
            .objects()
            .flatten()
            .filter(|o| o.kind() == KIND_REMOTE_ART)
            .flat_map(|o| o.remote_art().map(move |entry| (o, entry)))
        {
            let grass = entry.grass;
            let id = if grass { entry.state as usize } else { object.state_id() as usize + entry.state as usize };
            let off: Vec<usize> = entry.off.map(|d| d as usize).collect();
            let on: Vec<usize> = entry.on.map(|d| d as usize).collect();
            let edges: Vec<usize> = entry.edges.map(|e| e as usize).collect();
            assert!(grass || id < 128 * 1024, "breakable state id {id}");
            let mut state = State::new();
            state.apply(&region, shaman::BONE_GATE_ID);
            let authored = render::VISIBLE.lock().unwrap().clone();
            if !grass && id == shaman::BONE_GATE_ID && !off.is_empty() {
                assert_eq!(off.len(), 5);
                for (i, draw) in off.iter().enumerate() {
                    assert!(authored.contains(&(*draw, i == 0)), "only the idle Bone Gate is visible");
                }
            } else {
                assert!(!authored.iter().any(|&(d, v)| off.contains(&d) && !v), "authored art stays");
            }
            if grass {
                state.cut_grass(id);
            } else {
                state.break_object(id, 0);
            }
            state.apply(&region, shaman::BONE_GATE_ID);
            let seen = render::VISIBLE.lock().unwrap().clone();
            for &d in &off {
                assert_eq!(seen.iter().rev().find(|x| x.0 == d), Some(&(d, false)),
                    "view {} object {id}: its authored art must hide", region.global_id);
            }
            for &d in &on {
                assert_eq!(seen.iter().rev().find(|x| x.0 == d), Some(&(d, true)));
            }
            for &e in &edges {
                assert_eq!(state.edge(&region, &room, e), [0; 4]);
            }
            checked[0] += off.len();
            checked[1] += on.len();
            checked[2] += edges.len();
        }
    }
    assert!(checked[0] > 0 && checked[2] > 0, "scene 0 has remote art ({checked:?})");
}

#[test]
fn a_break_launches_its_owners_pieces_and_a_region_draws_them_as_its_own_frames() {
    // FIXTURE_BANK (tools/test_world.py): pieces 0 (owner 0) and 1, 2 (owner 1) at the head of
    // region 1; region 1 maps 0 to frame 3, 1 to 4, 2 to 5; region 2 maps only 1, to 9.
    let (one, two) = (region_with(1), region_with(2));
    assert_eq!(world::fragment_spec(1).map(|s| (s.owner, s.index)), Some((1, 1)));
    assert!(world::fragment_spec(3).is_none(), "the fourth object is no piece");
    assert_eq!([0, 1, 2].map(|i| world::fragment_frame(&one, i)), [Some(3), Some(4), Some(5)]);
    assert_eq!([0, 1, 2].map(|i| world::fragment_frame(&two, i)), [None, Some(9), None]);
    let mut state = State::new();
    let mut nail = Nail::new();
    nail.active = true;
    nail.age = 2;
    let player = Player::spawn(0, 0);
    let attack = &[[-185, 80], [-180, 80], [-180, 85], [-185, 85]][..];
    // The triangle's hit polygon rejects the box swing; the square (owner 1) breaks and launches two pieces.
    swing(&mut state, &one, &nail, PARAMS, [attack; 4], &player, 0, [0; 4]);
    assert!(state.broken(1) && !state.broken(0));
    assert_eq!(state.debris_active(), 2);
}

#[path = "../game/src/sine.rs"]
mod sine;
#[path = "../game/src/mender_bug.rs"]
mod mender_bug;

#[test]
fn ascend_from_well_requires_a_door_press_and_rises_like_top1() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.hkpsx/world-metadata-packed/scene_2.hkwm");
    use_bank(Box::leak(std::fs::read(path).unwrap().into_boxed_slice()));
    let door = world::gates(2).find(|g| g.side == world::ASCEND).unwrap();
    let top = world::gates(2).find(|g| g.side == 3 && g.target_scene == 1).unwrap();
    assert_eq!(door.target_scene, 1);
    assert_eq!(door.spawn, top.spawn);
    assert_eq!(door.bottom_entry(), top.bottom_entry());
    let x = (door.bounds[0] + door.bounds[2]) / 2;
    let y = door.bounds[1] + hk_sim::ONE;
    let player = Player::spawn(x, y);
    let body = [x - hk_sim::ONE / 4, y - hk_sim::ONE, x + hk_sim::ONE / 4, y];
    assert!(world::gate(2, &player, body, false, false, 612).is_none());
    assert!(world::gate(2, &player, body, true, true, 612).is_none());
    assert_eq!(world::gate(2, &player, body, true, false, 612).unwrap().side, world::ASCEND);
    assert_eq!((world::ascent_delay(false), world::ascent_delay(true)), (612, 222));
}
#[path = "../game/src/glyph_packets.rs"]
mod glyph_packets;

#[test]
fn guard_swipe_breaks_the_crossroads_wall_on_contact_only() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.hkpsx/world-metadata-packed/scene_18.hkwm");
    let bytes = Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
    use_bank(bytes);
    let bank = hk_format::WorldMeta::parse(bytes).unwrap();
    let mut walls = 0;
    for view in bank.regions() {
        let region = world::resident(view.global_id() as usize - 1).unwrap();
        for wall in world::breakables(view).filter(|b| b.secret().is_some_and(|s| s.wall())) {
            walls += 1;
            let [_, _, right, _] = wall.bounds();
            // Centre of the Guard on this floor, four units to the right of the wall.
            let pos = [right + 4 * 65536, 374307];
            let mut state = State::new();
            assert!(state.guard_swipe(&region, -1, pos, 0).is_none());
            assert!(state.guard_swipe(&region, -1, pos, 4).is_none());
            assert!(state.guard_swipe(&region, 1, pos, 8).is_none());
            let hit = state.guard_swipe(&region, -1, pos, 8).unwrap();
            assert!(hit.broke && state.broken(hit.id));
            assert_eq!(hit.id, wall.id());
            assert!(state.guard_swipe(&region, -1, pos, 8).is_none());
        }
    }
    assert!(walls > 0);
}
