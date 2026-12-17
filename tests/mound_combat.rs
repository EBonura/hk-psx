//! Continue the traversal with the same Knight, nail and terrain. Activate
//! the Elder on corridor arrival. Other enemies and disc input timing are
//! outside this test. Refuse any Elder or Roller contact, so damage and
//! knockback cannot silently change the result.
use super::{mound_packs, nail_data::*, world};
use hk_sim::{
    blocker::{Action, Blocker, Clip, Phase, Senses},
    ActorController, ActorHealth, Cast, HeroHit, Hit, Player, Vitals, ONE,
};
use psx_fx::NrLcg;

#[path = "../game/src/player_data.rs"]
mod fields;
#[path = "../game/src/blocker_roller.rs"]
mod roller;
#[path = "../game/src/persist.rs"]
mod save_items;
#[path = "../game/src/shaman.rs"]
pub mod shaman;
#[path = "../game/src/read_state.rs"]
mod read_state;
#[path = "../game/src/blocker_terrain.rs"]
mod terrain;

// Only presentation and the guest globals are replaced. The two persistence
// stores below are the real stores, local to this test thread.
pub mod scene_sfx {
    pub const ROLLER_CURL: u16 = 0;
    pub const ROLLER_HIT_WALL: u16 = 1;
    pub const ROLLER_ROLLING: u16 = 2;
    pub fn play_at(_: u16, _: [i32; 2]) {}
    pub fn loop_near(_: u16, _: [i32; 2], _: i32, _: i32) {}
}
pub mod shade {
    #[derive(Clone, Copy)]
    pub struct Clip {
        pub start: usize,
        pub count: usize,
        pub fps: u32,
        pub wrap: u8,
    }
}
pub mod player_data {
    use super::fields::PlayerData;
    pub use super::fields::{FIREBALL_LEVEL, SHAMAN};
    thread_local! { static PD: std::cell::RefCell<PlayerData> = const { std::cell::RefCell::new(PlayerData::new()) }; }
    pub struct Handle;
    pub fn store() -> Handle {
        Handle
    }
    impl Handle {
        pub fn get(&self, k: usize) -> i32 {
            PD.with_borrow(|pd| pd.get(k))
        }
        pub fn set(&self, k: usize, v: i32) {
            PD.with_borrow_mut(|pd| pd.set(k, v));
        }
    }
    impl super::shaman::Player for Handle {
        fn fireball(&self) -> u8 {
            self.get(FIREBALL_LEVEL) as u8
        }
        fn set_fireball(&mut self, l: u8) {
            self.set(FIREBALL_LEVEL, l.into());
        }
        fn shaman(&self) -> u8 {
            self.get(SHAMAN) as u8
        }
        fn set_shaman(&mut self, l: u8) {
            self.set(SHAMAN, l.into());
        }
    }
}
pub mod persist {
    pub use super::save_items::{Kind, FIREBALL_LEVEL};
    use super::{player_data, save_items::Store};
    thread_local! { pub(super) static ITEMS: std::cell::RefCell<Store> = const { std::cell::RefCell::new(Store::new()) }; }
    pub fn publish() {}
    pub fn get(k: Kind, s: usize, i: usize) -> Option<u8> {
        ITEMS.with_borrow(|r| r.get(k, s, i))
    }
    pub fn set(k: Kind, s: usize, i: usize, v: u8) {
        ITEMS.with_borrow_mut(|r| assert!(r.set(k, s, i, v)));
    }
    pub fn level(i: usize) -> u8 {
        player_data::store().get(player_data::FIREBALL_LEVEL + i) as u8
    }
}

fn body(p: &Player) -> [i32; 4] {
    [
        p.x - PARAMS.half_width,
        p.y + PARAMS.bottom,
        p.x + PARAMS.half_width,
        p.y + PARAMS.top,
    ]
}

// Like the guest, require at least one draw of the current page. The host
// fixture advances its reveal clock once per simulation tick.
struct Panel(usize, read_state::Reveal);
impl Panel {
    fn draw(&mut self, s: &shaman::Shaman, tick: u32) {
        if let Some(shaman::Phase::Talk(talk, page)) = s.phase {
            let key = talk.pages()[page].as_ptr() as usize;
            if self.0 != key {
                *self = Self(key, read_state::Reveal::new(tick));
            }
        } else {
            self.0 = 0;
        }
    }
    fn next(&mut self, lines: &[&str], tick: u32) -> bool {
        self.0 == lines.as_ptr() as usize
            && self.1.continue_page(tick, lines.iter().map(|l| l.len()).sum())
    }
}

// Drive the meeting and orb triggers to obtain the actual spell, state
// change and SOUL award. Movement starts at the wake point.
fn earn_spell(vitals: &mut Vitals) -> shaman::Shaman {
    let mut s = shaman::Shaman::new();
    let mut pd = player_data::store();
    let mut orb = false;
    let mut panel = Panel(0, read_state::Reveal::new(0));
    // Meeting + summon + orb, including the shared Get Item waits and Fade Back.
    for tick in 0..1800 {
        let body = if orb {
            shaman::ORB_TRIGGER
        } else {
            shaman::MEETING_TRIGGER
        };
        let pad = match tick {
            1 => 0x10,
            _ if tick % 2 == 0 => 0x4000,
            _ => 0,
        };
        let event = s.step(&mut pd, shaman::SHAMAN_SCENE, body, true, pad, |lines| panel.next(lines, tick));
        panel.draw(&s, tick);
        orb |= s.orb();
        if event.wake {
            vitals.add_soul(VITAL_PARAMS, hk_sim::SoulReserve::NONE, shaman::WAKE_SOUL);
        }
        if event.risen {
            break;
        }
    }
    assert_eq!(pd.get(player_data::SHAMAN), 2);
    assert_eq!(vitals.soul, 99);
    assert_eq!(persist::level(persist::FIREBALL_LEVEL), 1);
    s
}

#[test]
#[ignore = "requires the local Shaman Temple bank and actor clips"]
fn mound_elder_combat() {
    let (scene, packs) = mound_packs();
    let mut v = Vitals::new(VITAL_PARAMS);
    let mut shaman = earn_spell(&mut v);
    let (mut p, mut state, mut nail, mut swing_count) = super::mound_approach(scene, &packs);
    let (region, pack) = packs
        .iter()
        .find(|(r, _)| world::contains(r.bounds, p.x, p.y))
        .unwrap();
    let room = hk_format::Room::parse(pack).unwrap();
    state.refresh_edges(region, &room);
    let n = room.counts[5];
    let (at, spec) = world::region_actors(region)
        .find(|(a, _)| a.source_id == 14853)
        .unwrap();
    let ActorController::Blocker { sleeps, clips, .. } = spec.controller else {
        panic!("missing Elder")
    };
    let mut hp = ActorHealth::new(spec.health);
    let mut boss = Blocker::new(sleeps, at.initial_direction > 0);
    let mut rng = NrLcg::step(at.source_id);
    let mut age = 0u32;
    let mut cast = Cast::new();
    cast.has_fireball = persist::level(persist::FIREBALL_LEVEL) > 0;
    let (mut shots, mut hits, mut rollers, mut soul_hits, mut goop, mut touches) = (0, 0, 0, 0, 0, 0);
    let shift = |b: [i32; 4]| [at.x + b[0], at.y + b[1], at.x + b[2], at.y + b[3]];
    let bounds = shift(spec.bounds);
    let [alert, attack, unalert] = boss.boxes().map(shift);
    eprintln!(
        "attack {:?} alert {:?} bounds {:?} hp {}",
        attack, alert, bounds, hp.hp
    );
    assert!(!terrain::dead(scene, at.source_id));

    let mut goops = Vec::new();
    let mut goop_hits = 0;
    // Entered inside Attack Range. Wait for Closed, back out to x62.64, then face left.
    // Three casts empty the vessel. One live Roller must finance the fourth.
    assert_eq!(hp.hp, 60);
    assert_eq!(p.facing, -1);
    assert_eq!(v.health, 5);
    for tick in 0..640 {
        hp.tick();
        let dir = match tick {
            100..=153 => 1,
            154 => -1,
            _ => 0,
        };
        let quick = matches!(tick, 156 | 186 | 216 | 246 | 576);
        let before = v.soul;
        cast.tick_buttons(
            FIREBALL_PARAMS,
            FIREBALL_ANTIC_TICKS,
            FIREBALL_CAST_TICKS,
            false,
            quick,
            &mut v.soul,
            &p,
            false,
            false,
        );
        if tick == 246 {
            assert_eq!(before, 0);
            assert!(!cast.locks_control(), "an empty vessel produced a cast");
        }
        if before != v.soul {
            shots += 1;
            eprintln!("cast t{tick} at {} SOUL {}", p.x as f64 / 65536., v.soul);
        }
        p.step(PARAMS, dir, false, n, state.edge_reader(region, &room));
        let body = body(&p);
        assert!(!world::intersects(bounds, body));
        assert_eq!(
            world::hazard_contact(world::bank_region(region).unwrap(), &p, PARAMS),
            None
        );
        let swing = matches!(tick, 469 | 495 | 521);
        if swing {
            assert!(nail.ready() && !cast.locks_control());
        }
        swing_count += u32::from(nail.tick(ATTACK_PARAMS, swing, 0, &mut p));
        let slash = HeroHit::nail(&nail, ATTACK_PARAMS, NAIL_POLYGONS, &p, VITAL_PARAMS.nail_damage);
        let r = roller::tick(
            scene,
            [p.x, p.y],
            body,
            slash.as_ref().map(HeroHit::points),
            VITAL_PARAMS.nail_damage,
            n,
            state.edge_reader(region, &room),
        );
        if r.hits > 0 {
            v.gain_soul_on_nail_hit(VITAL_PARAMS);
            soul_hits += 1;
            eprintln!("roller hit t{tick} SOUL {} killed {}", v.soul, r.killed);
        }
        if r.touched.is_some() {
            touches += 1;
        }
        // Conservative envelope of EnemyWorld::tick_shots. Fly through terrain,
        // including beyond impact, so terrain can never hide a possible contact.
        for g in &mut goops {
            let [x, y, vx, vy]: &mut [i32; 4] = g;
            *vy -= 36 * ONE / 60;
            *x += *vx / 60;
            *y += *vy / 60;
            if world::intersects([*x - 20992, *y - 18432, *x + 20992, *y + 18432], body) {
                goop_hits += 1;
            }
        }
        // Advance the same clip clock and LCG used by BlockerRuntime.
        age += 1;
        let clip = room.clip(
            boss.clip()
                .slot()
                .map(|i| clips[i])
                .unwrap_or(if boss.clip() == Clip::Closed {
                    spec.turn_clip
                } else {
                    spec.walk_clip
                }) as usize,
        );
        let complete =
            clip[3] & 65535 == 2 && u64::from(age) * u64::from(clip[2]) >= u64::from(clip[1]) * 60 * 65536;
        let senses = Senses {
            in_alert_range: world::intersects(alert, body),
            in_attack_range: world::intersects(attack, body),
            in_unalert_range: world::intersects(unalert, body),
            completed: if complete { boss.animation() } else { None },
            can_roller: roller::can_spawn(),
        };
        for action in boss
            .tick(senses, |[lo, hi]| {
                rng = NrLcg::step(rng);
                lo + (rng % (hi - lo + 1) as u32) as i32
            })
            .iter()
        {
            match action {
                Action::Play(_) => age = 0,
                Action::Fire { offset, velocity } => {
                    goop += 1;
                    goops.push([at.x + offset[0], at.y + offset[1], velocity[0], velocity[1]]);
                    eprintln!("goop t{tick} {velocity:?}");
                }
                Action::Roller { offset, velocity } => {
                    rollers += 1;
                    eprintln!("roller t{tick} velocity {velocity:?}");
                    roller::spawn(
                        scene,
                        [at.x + offset[0], at.y + offset[1]],
                        velocity,
                        at.initial_direction > 0,
                    );
                }
            }
        }
        if tick == 99 {
            assert_eq!(boss.phase(), Phase::Shut);
            assert!(senses.in_attack_range && boss.invincible());
            // The closed shell refuses even a spell. Keep the control independent.
            let mut blocked = hp;
            let params = hk_sim::EnemyParams {
                invincible: boss.invincible(),
                ..spec.health
            };
            assert_eq!(blocked.strike(params, FIREBALL_PARAMS.damage), Hit::Blocked);
            assert_eq!(blocked.hp, hp.hp);
        }
        if quick {
            assert!(senses.in_alert_range && !senses.in_attack_range && p.facing == -1);
        }
        if tick == 245 {
            assert_eq!((hp.hp, v.soul), (15, 0));
        }
        // Same-tick wall contact must follow the enemy hit (frame::simulate).
        if let Some(b) = cast.ball_bounds(FIREBALL_PARAMS) {
            let hit = HeroHit::spell_box(
                hk_sim::hero_attack::Source::Fireball,
                b,
                FIREBALL_PARAMS.damage,
                cast.ball.facing,
            );
            if hit.hits(bounds) {
                let params = hk_sim::EnemyParams {
                    invincible: boss.invincible(),
                    ..spec.health
                };
                let result = hp.strike(params, hit.damage);
                eprintln!("hit t{tick} {result:?} hp {}", hp.hp);
                if result.landed() {
                    hits += 1;
                    if result == Hit::Killed {
                        terrain::killed(scene, at.source_id);
                        boss.die();
                        break;
                    }
                    if !boss.took_damage().is_empty() {
                        age = 0;
                    }
                }
            }
        }
        cast.stop_at_wall(FIREBALL_PARAMS, n, state.edge_reader(region, &room));
    }
    eprintln!("shots {shots} hits {hits} rollers {rollers} nail {soul_hits} goop {goop} contacts {touches} acid {goop_hits}");
    assert!(hp.dead);
    assert_eq!(v.soul, 0);
    assert_eq!(goop, 2);
    assert_eq!(unsafe { roller::HK_ROLLERS_KILLED }, 1);
    assert_eq!(
        (shots, hits, rollers, soul_hits, goop_hits, touches),
        (4, 4, 1, 3, 0, 0)
    );
    assert!(terrain::dead(scene, at.source_id));
    assert_eq!(player_data::store().get(player_data::SHAMAN), 5);
    assert!(world::take_scripted_terrain_changed());
    let index = terrain::SOURCES
        .iter()
        .position(|&(s, i)| (s as usize, i) == (scene, at.source_id))
        .unwrap();
    assert_eq!(unsafe { terrain::HK_BLOCKERS_DEAD }, 1 << index);
    // A cold boot on the bench restores the whole store before first visiting
    // the Elder's region. Neither the previous session nor the bench's edge
    // list may decide which Elder the controller test sees as dead.
    let earned = persist::ITEMS.replace(save_items::Store::new());
    terrain::publish_deaths();
    assert_eq!(unsafe { terrain::HK_BLOCKERS_DEAD }, 0);
    let (other_scene, _) = terrain::SOURCES[0];
    persist::set(persist::Kind::Enemy, other_scene as usize, 0, 1);
    terrain::publish_deaths();
    assert_eq!(unsafe { terrain::HK_BLOCKERS_DEAD }, 1);
    persist::ITEMS.replace(earned);
    terrain::publish_deaths();
    assert_eq!(unsafe { terrain::HK_BLOCKERS_DEAD }, 1 << index);
    let slot = region.global_id - 1;

    state.refresh_edges(region, &room);
    let (_, _, edges) = terrain::REGIONS
        .iter()
        .find(|(i, _, _)| *i as usize == slot)
        .unwrap();
    assert_eq!(edges.len(), 4);
    for &i in *edges {
        assert_ne!(state.edge(region, &room, i as usize), [0; 4]);
    }
    terrain::apply(&mut state, slot);
    state.refresh_edges(region, &room);
    for &i in *edges {
        assert_eq!(state.edge(region, &room, i as usize), [0; 4]);
    }
    // Finish the cast before walking over the former terrain block. Cut
    // the three floors from above, then approach the Shaman from the east.
    let mut current = slot;
    let mut pd = player_data::store();
    for tick in 0..320 {
        let (r, pack) = packs
            .iter()
            .find(|(r, _)| world::contains(r.bounds, p.x, p.y))
            .unwrap();
        let room = hk_format::Room::parse(pack).unwrap();
        if r.global_id - 1 != current {
            current = r.global_id - 1;
            state.set_lifeblood_edges(&[]);
            terrain::apply(&mut state, current);
        }
        cast.tick_buttons(
            FIREBALL_PARAMS,
            FIREBALL_ANTIC_TICKS,
            FIREBALL_CAST_TICKS,
            false,
            false,
            &mut v.soul,
            &p,
            false,
            false,
        );
        let dir = if (12..132).contains(&tick) || (272..282).contains(&tick) {
            -1
        } else {
            0
        };
        let down = matches!(tick, 140 | 180 | 220);
        if down || dir != 0 {
            assert!(!cast.locks_control());
        }
        if down {
            assert!(p.grounded && nail.ready());
        }
        {
            let (edges, reader) = state.knight_reader(r, &room, &[]);
            p.step(PARAMS, dir, down, edges, reader);
        }
        assert_eq!(
            world::hazard_contact(world::bank_region(r).unwrap(), &p, PARAMS),
            None
        );
        swing_count += u32::from(nail.tick(ATTACK_PARAMS, down, -1, &mut p));
        let body = body(&p);
        super::swing(
            &mut state,
            r,
            &nail,
            ATTACK_PARAMS,
            NAIL_POLYGONS,
            &p,
            swing_count,
            body,
        );
        if down || tick == 310 {
            eprintln!(
                "return t{tick} {:.3},{:.3}",
                p.x as f64 / 65536.,
                p.y as f64 / 65536.
            );
        }
        let eligible = p.grounded && !p.hard_landing() && v.can_control() && !nail.active;
        assert!(!shaman.step(&mut pd, scene, body, eligible, 0, |_| unreachable!()).open_gate);
    }
    assert!(p.x < bounds[0] && p.x > 43 * ONE && p.grounded);
    for i in [26, 31, 24] {
        assert!(state.broken(scene * world::BREAKABLES_PER_SCENE + i));
    }
    assert_eq!(shaman.prompt, Some(shaman::Who::Killed));
    let body = body(&p);
    assert!(shaman.step(&mut pd, scene, body, true, 0x10, |_| unreachable!()).opened);
    assert_eq!(
        shaman.phase,
        Some(shaman::Phase::Talk(shaman::Talk::KilledBlocker2, 0))
    );
    let mut opens = 0;
    let mut through = p;
    let mut panel = Panel(0, read_state::Reveal::new(0));
    for t in 0..960 {
        let pad = if t % 21 == 1 { 0x2000 } else { 0 };
        let event = shaman.step(&mut pd, scene, body, true, pad, |lines| panel.next(lines, t));
        panel.draw(&shaman, t);
        opens += u32::from(event.open_gate);
        if event.open_gate {
            if let Some(path) = std::env::var_os("HK_TEST_MOUND_GATE") {
                // test_toll_art.py supplies a source-derived receiver fixture,
                // never enabled in the actual scene or passed to the publisher.
                let (r, pack) = packs.iter().find(|(r, _)| r.global_id == current + 1).unwrap();
                through = check_gate_receiver(&path, r, pack, &mut state, p);
            }
        }
        if !shaman.open() {
            break;
        }
    }
    assert_eq!(opens, 1);
    assert!(!shaman.open(), "including the second conversation after OPEN");
    assert_eq!(pd.get(player_data::SHAMAN), 6);
    eprintln!("Mound death bit {:#x}, Shaman 2→5→6, {opens} OPEN", 1 << index);
    verify_west_exit(through, &mut state, &packs);
}

/// Follow the no-rest walk from the opened slab across both lower views.
/// Only terrain and triggers are exercised here. The optional gate fixture
/// supplies the first 36 walking ticks on its own copy of the room's edges.
fn verify_west_exit(mut p: Player, state: &mut world::State, packs: &[(world::Region, Vec<u8>)]) {
    state.begin_world_admission();
    // The exit script's defensive macros have no placed enemies here.
    for (region, _) in packs {
        assert!(world::region_actors(region).all(|(a, _)| a.x > 46 * ONE || a.y > 18 * ONE));
    }
    let mut ticks = 0;
    let mut step = |p: &mut Player, dir, jump| {
        ticks += 1;
        assert!(ticks <= 900, "could not leave the Mound at {},{}", p.x, p.y);
        let (r, bytes) = packs.iter().find(|(r, _)| world::contains(r.bounds, p.x, p.y)).unwrap();
        let room = hk_format::Room::parse(bytes).unwrap();
        let (n, edges) = state.knight_reader(r, &room, &[]);
        p.step(PARAMS, dir, jump, n, edges);
        assert!(world::hazard_contact(world::bank_region(r).unwrap(), p, PARAMS).is_none());
        state.gate(r.scene, p, body(p), false, false, 10_000)
    };
    for goal in [37.0, 15.35] {
        while p.x > (goal * ONE as f64) as i32 {
            assert!(step(&mut p, -1, false).is_none());
        }
    }
    for _ in 0..30 {
        assert!(step(&mut p, 0, false).is_none());
    }
    assert!(p.grounded);
    let (r, _) = packs.iter().find(|(r, _)| world::contains(r.bounds, p.x, p.y)).unwrap();
    let bench = world::benches(r).next().unwrap();
    let b = body(&p);
    assert!(b[0] <= bench.bounds[2] && b[2] >= bench.bounds[0] && b[1] <= bench.bounds[3] && b[3] >= bench.bounds[1]);
    eprintln!("Passed bench at {},{}", p.x, p.y);
    for row in include_str!("../tools/walks/mound-exit.walk").lines() {
        let words = row.split('#').next().unwrap().split_whitespace().collect::<Vec<_>>();
        match words.as_slice() {
            ["walk", to] => {
                let target = to.parse::<f64>().unwrap();
                for dir in [1, -1] {
                    let limit = ((target - dir as f64 * 0.1) * ONE as f64).round() as i32;
                    while p.x * dir < limit * dir {
                        assert!(step(&mut p, dir, false).is_none());
                    }
                }
            }
            ["hold", key @ ("left" | "left+cross"), "for", n] => {
                for _ in 0..n.parse::<usize>().unwrap() {
                    assert!(step(&mut p, -1, *key == "left+cross").is_none());
                }
            }
            ["wait", n] => {
                for _ in 0..n.parse::<usize>().unwrap() {
                    assert!(step(&mut p, 0, false).is_none());
                }
            }
            ["wait", "until", "HK_WALK_READY", ..] => {
                while !p.grounded || p.hard_landing() {
                    assert!(step(&mut p, 0, false).is_none());
                }
            }
            ["hold", "left", "until", "expr", ..] => {
                let gate = loop {
                    if let Some(gate) = step(&mut p, -1, false) { break gate; }
                };
                assert!(gate.enters_door && gate.side == 1);
                assert_eq!(gate.spawn, [1861878, 1992335], "Crossroads_06 door1");
                eprintln!("Reached Mound west exit in {ticks} ticks, destination scene {} at {:?}", gate.target_scene, gate.spawn);
                return;
            }
            [] | ["fight" | "snipe" | "guard" | "retreat" | "heal", ..] => {}
            _ => panic!("unhandled exit action {row}"),
        }
    }
    panic!("missing west exit");
}

/// Isolate the gate on the same room terrain, at the instant the earned
/// dialogue sends OPEN. Advance its clock independently of the dialogue.
fn check_gate_receiver(
    path: &std::ffi::OsStr,
    original: &world::Region,
    pack: &[u8],
    state: &mut world::State,
    knight: Player,
) -> Player {
    use super::render;
    use save_items::Kind;
    let _lock = render::TEST_LOCK.lock().unwrap();
    let saved = world::TEST_BANK.with(|bank| bank.get());
    super::use_bank(Box::leak(std::fs::read(path).unwrap().into_boxed_slice()));
    let r = world::resident(original.global_id - 1).unwrap();
    let gate = world::breakables(world::bank_region(&r).unwrap()).next().unwrap();
    let (id, ticks) = (gate.id(), gate.fade_ticks());
    assert!(gate.persistent() && !state.broken(id));
    assert_eq!(ticks, 62);
    let [x, y, right, top] = gate.bounds();
    let mut edges = vec![
        [x, y, x, top],
        [x, top, right, top],
        [right, top, right, y],
        [right, y, x, y],
    ];
    let current = hk_format::Room::parse(pack).unwrap();
    edges.extend((0..current.counts[5]).map(|i| current.edge(i)));
    let bytes = super::room_with_edges(&edges);
    let room = hk_format::Room::parse(&bytes).unwrap();
    state.begin_world_admission();
    state.refresh_edges(&r, &room);
    let cross = |s: &world::State| {
        let mut p = knight;
        for _ in 0..36 {
            p.step(PARAMS, -1, false, room.counts[5], |i| s.edge(&r, &room, i));
        }
        p
    };
    // Nail contact is real but cannot trigger this gate.
    let mut slash = hk_sim::Nail::new();
    let mut p = knight;
    let mut touched = false;
    for tick in 0..26 {
        slash.tick(ATTACK_PARAMS, tick == 0, 0, &mut p);
        if let Some(h) = HeroHit::nail(&slash, ATTACK_PARAMS, NAIL_POLYGONS, &p, VITAL_PARAMS.nail_damage) {
            touched |= gate.hit_by(h.points());
            state.strike(&r, &h, p.x, 1, body(&p), super::AttackType::Nail);
        }
        state.tick();
    }
    assert!(touched);
    assert!(cross(state).x >= right + PARAMS.half_width);
    // The test-only metadata supplies the actual generated ID before a full disc cook.
    let expect_frame = |s: &world::State, expected: Option<usize>| {
        s.apply(&r, id);
        let shown = render::VISIBLE.lock().unwrap().clone();
        assert_eq!(shown.len(), 5);
        for draw in 0..5 {
            assert!(shown.contains(&(draw, expected == Some(draw))), "frame {expected:?}: {shown:?}");
        }
    };
    expect_frame(state, Some(0));
    assert!(state.open_scripted_gate(id, ticks));
    assert!(!state.open_scripted_gate(id, ticks));
    for elapsed in 0..ticks {
        assert!(!state.broken(id));
        let index = match elapsed {
            0..=41 => 0,
            42..=46 => 1,
            47..=51 => 2,
            52..=56 => 3,
            57..=61 => 4,
            _ => unreachable!(),
        };
        expect_frame(state, Some(index));
        assert!(cross(state).x >= right + PARAMS.half_width);
        state.tick();
    }
    assert!(state.broken(id));
    state.refresh_edges(&r, &room);
    for i in 0..4 {
        assert_eq!(state.edge(&r, &room, i), [0; 4]);
    }
    let through = cross(state);
    assert!(through.x < x - PARAMS.half_width);
    expect_frame(state, None);
    // Same world/snapshot join as persist::snapshot/apply, in memory only.
    let per = world::BREAKABLES_PER_SCENE;
    state.for_each_persistent_broken(r.scene, |key| {
        persist::set(Kind::Breakable, key / per, key % per, 1);
    });
    persist::ITEMS.with_borrow_mut(|items| items.reset_semi_persistent());
    assert!(terrain::dead(r.scene, 14853));
    assert_eq!(persist::get(Kind::Breakable, id / per, id % per), Some(1));
    let mut reloaded = world::State::new();
    persist::ITEMS.with_borrow(|items| {
        for (scene, local, _) in items.all(Kind::Breakable) {
            reloaded.restore_broken(scene * per + local);
        }
    });
    reloaded.refresh_edges(&r, &room);
    expect_frame(&reloaded, None);
    assert!(cross(&reloaded).x < x - PARAMS.half_width);
    // Scene reset during the delay must flush, never lose, the original OPEN.
    let mut interrupted = world::State::new();
    assert!(interrupted.open_scripted_gate(id, ticks));
    interrupted.tick();
    interrupted.reset_scene(r.scene);
    assert!(interrupted.broken(id));
    expect_frame(&interrupted, None);
    super::use_bank(saved);
    eprintln!("Bone Gate receiver: opened at 62, persisted on reload");
    through
}
