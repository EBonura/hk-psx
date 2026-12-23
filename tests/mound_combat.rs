//! Continue the traversal with the same Knight, nail and terrain. Activate
//! the Elder on corridor arrival. Other enemies and disc input timing are
//! outside this test. Refuse any Elder or Roller contact, so damage and
//! knockback cannot silently change the result.
use super::{mound_packs, nail_data::*, world};
use hk_sim::{
    blocker::{Action, Blocker, Clip, Phase, Senses},
    ActorController, ActorHealth, Cast, HeroAttacks, HeroHit, Hit, Player, Vitals, ONE,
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
mod enemies {
    use std::cell::Cell;
    thread_local! { pub static DUST: Cell<Option<i32>> = const { Cell::new(None) }; }
    pub fn rolling(_: [i32; 2], offset: i32) { DUST.with(|d| d.set(Some(offset))); }
}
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
    pub use super::fields::{PlayerData, MENDER_SIGN_BROKEN, MENDER_STATE};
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

/// The Elder's corridor is two views. A Roller that comes down at x 61 is in the west one while a Knight
/// waiting by the east wall is in the other, whose terrain has no floor that far west: collided with his
/// view it fell out of the corridor to the passage 14 units below and never came back (candidate c2,
/// runs/c2-mound-s6 tick 6760 to 6800). With its own view's terrain it lands; with none loaded it waits.
#[test]
#[ignore = "requires the local Shaman Temple bank and actor clips"]
fn a_roller_stands_on_the_floor_of_the_view_it_is_in() {
    let _one_roller = roller_tests::alone();
    let (scene, packs) = mound_packs();
    let view = |x: i32| {
        packs
            .iter()
            .find(|(r, _)| world::contains(r.bounds, x, 21 * ONE + ONE * 39 / 100))
            .unwrap()
    };
    let (west, east) = (view(61 * ONE), view(70 * ONE + ONE / 2));
    assert_ne!(west.0.global_id, east.0.global_id, "the corridor is one view now: this case is gone");
    let hero = [70 * ONE + ONE / 2, 21 * ONE + ONE * 39 / 100];
    let mut knight = Player::spawn(hero[0], hero[1]);
    knight.grounded = true;
    let start = [61 * ONE, 23 * ONE];
    let fall = |terrain: Option<&(world::Region, Vec<u8>)>| {
        let mut state = world::State::new();
        roller::spawn(scene, start, [0, 0], true);
        for _ in 0..90 {
            match terrain {
                Some((region, pack)) => {
                    let room = hk_format::Room::parse(pack).unwrap();
                    let n = room.counts[5];
                    roller::tick(scene, hero, body(&knight), &HeroAttacks::new(), ONE, Some((n, state.edge_reader(region, &room))));
                }
                None => {
                    roller::tick(scene, hero, body(&knight), &HeroAttacks::new(), ONE, None::<(usize, fn(usize) -> [i32; 4])>);
                }
            }
            if roller::probe().unwrap().2 {
                break;
            }
        }
        let (at, _, grounded, _) = roller::probe().unwrap();
        roller::tick(scene + 1, hero, body(&knight), &HeroAttacks::new(), ONE, None::<(usize, fn(usize) -> [i32; 4])>);
        assert!(roller::probe().is_none());
        (at, grounded)
    };
    let (in_his, _) = fall(Some(east));
    assert!(in_his[1] < 15 * ONE, "the Knight's view holds a floor at x 61 now: {in_his:?}");
    let (in_its_own, grounded) = fall(Some(west));
    assert!(grounded && in_its_own[1] > 20 * ONE && in_its_own[1] < 21 * ONE, "{in_its_own:?}");
    let (unloaded, grounded) = fall(None);
    assert_eq!((unloaded, grounded), (start, false));
}

/// Where the Knight waits for Rollers (east of every landing), where he casts from, and how near a rolling
/// Roller's centre must be before he swings.
const HOME: i32 = 70 * ONE + ONE / 2;
const CAST: i32 = 69 * ONE + ONE / 2;
const REACH: i32 = 3 * ONE;

#[test]
#[ignore = "requires the local Shaman Temple bank and actor clips"]
fn mound_elder_combat() {
    let _one_roller = roller_tests::alone();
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

    let mut goops: Vec<[i32; 4]> = Vec::new();
    let mut goop_hits = 0;
    // Entered inside Attack Range. Wait for Closed, back out to x62.64, then face left.
    // Three casts empty the vessel. One live Roller must finance the fourth.
    assert_eq!(hp.hp, 60);
    assert_eq!(p.facing, -1);
    assert_eq!(v.health, 5);
    let mut response = hk_sim::NailResponse::new();
    let (mut kills, mut spell_kills) = (0, 0);
    for tick in 0..6000 {
        hp.tick();
        // The opening is timed: three casts from x62.64 empty the vessel. After that the Knight reacts to what
        // he sees, as the journey's controller does: stand at HOME, east of every landing, face a Roller and
        // strike it once it rolls on the floor within reach, walk in to CAST and spend 33 SOUL when none is out.
        let seen = roller::probe();
        let (mut dir, mut quick, mut swing) = (0, false, false);
        match tick {
            100..=153 => dir = 1,
            154 => dir = -1,
            156 | 186 | 216 | 246 => quick = true,
            0..=246 => {}
            _ => {
                let busy = cast.locks_control() || nail.active;
                // Project the same discrete flight the harness tests. The Knight can be
                // struck at head height several ticks before the shot reaches the floor.
                let falling = goops.iter().find_map(|&[mut x, mut y, vx, mut vy]| {
                    if vy >= 0 { return None; }
                    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
                    let b = body(&p);
                    while y + 18432 >= b[1] {
                        vy -= 36 * ONE / 60;
                        x += vx / 60;
                        y += vy / 60;
                        if y - 18432 <= b[3] && y + 18432 >= b[1] {
                            lo = lo.min(x - 20992);
                            hi = hi.max(x + 20992);
                        }
                    }
                    (lo <= b[2] + ONE / 2 && hi >= b[0] - ONE / 2).then(|| (lo + hi) / 2)
                });
                match seen {
                    _ if falling.is_some() && !busy => dir = if falling.unwrap() >= p.x { -1 } else { 1 },
                    Some((at, _, grounded, _)) => {
                        let side = if at[0] < p.x { -1 } else { 1 };
                        let gap = (at[0] - p.x).abs();
                        if busy {
                        } else if side < 0 && gap > 6 * ONE && p.x < HOME - ONE / 4 {
                            // Still far off: get home first, then turn to it.
                            dir = 1;
                        } else if p.facing != side {
                            dir = side;
                        } else if grounded && gap <= REACH && p.facing == side && nail.ready() && !cast.locks_control() {
                            swing = true;
                        }
                    }
                    None if busy => {}
                    None if v.soul >= FIREBALL_PARAMS.cost => {
                        if p.x > CAST + ONE / 4 {
                            dir = -1;
                        } else if p.facing > 0 {
                            dir = -1;
                        } else {
                            quick = true;
                        }
                    }
                    None => {
                        if p.x < HOME - ONE / 4 {
                            dir = 1;
                        } else if p.facing > 0 {
                            dir = -1;
                        }
                    }
                }
            }
        }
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
        response.step(NAIL_RESPONSE_PARAMS, PARAMS, &mut p, dir, false, n, state.edge_reader(region, &room));
        let body = body(&p);
        assert!(!world::intersects(bounds, body));
        assert_eq!(
            world::hazard_contact(world::bank_region(region).unwrap(), &p, PARAMS),
            None
        );
        swing_count += u32::from(nail.tick(ATTACK_PARAMS, swing, 0, &mut p));
        let slash = HeroHit::nail(&nail, ATTACK_PARAMS, NAIL_POLYGONS, &p, VITAL_PARAMS.nail_damage);
        let mut attacks = HeroAttacks::new();
        if let Some(hit) = slash {
            attacks.push(hit);
        }
        // The ball is a live hero attack for the Roller as for the Elder.
        if let Some(b) = cast.ball_bounds(FIREBALL_PARAMS) {
            attacks.push(HeroHit::spell_box(
                hk_sim::hero_attack::Source::Fireball,
                b,
                FIREBALL_PARAMS.damage,
                cast.ball.facing,
            ));
        }
        let r = roller::tick(
            scene,
            [p.x, p.y],
            body,
            &attacks,
            ONE,
            Some((n, state.edge_reader(region, &room))),
        );
        if let Some((kind, facing)) = r.slashed {
            response.contact(NAIL_RESPONSE_PARAMS, kind, facing, &mut p);
        }
        if r.hits > 0 {
            v.gain_soul_on_nail_hit(VITAL_PARAMS);
            soul_hits += 1;
            eprintln!("roller hit t{tick} at {:.2} knight {:.2} SOUL {} killed {}", seen.unwrap().0[0] as f64 / 65536., p.x as f64 / 65536., v.soul, r.killed);
        }
        kills += u32::from(r.killed);
        spell_kills += u32::from(r.killed && r.spell_hits > 0);
        if r.touched.is_some() {
            touches += 1;
            eprintln!("TOUCH t{tick} knight {:.2} roller {:?}", p.x as f64 / 65536., seen.map(|s| (s.0[0] as f64 / 65536., s.0[1] as f64 / 65536., s.2)));
        }
        // Conservative envelope of EnemyWorld::tick_shots. Fly through terrain,
        // including beyond impact, so terrain can never hide a possible contact.
        for g in &mut goops {
            let [x, y, vx, vy]: &mut [i32; 4] = g;
            *vy -= 36 * ONE / 60;
            *x += *vx / 60;
            *y += *vy / 60;
            if world::intersects([*x - 20992, *y - 18432, *x + 20992, *y + 18432], body) {
                eprintln!("acid at tick {tick}, shot {:?}, hero {:?}", g, body);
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
                    eprintln!("roller t{tick} velocity {:.2} knight {:.2}", velocity[0] as f64 / 65536., p.x as f64 / 65536.);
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
            assert!(!senses.in_attack_range && p.facing == -1);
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
                    boss.took_damage();
                }
            }
        }
        cast.stop_at_wall(FIREBALL_PARAMS, n, state.edge_reader(region, &room));
    }
    eprintln!("shots {shots} hits {hits} rollers {rollers} nail {soul_hits} goop {goop} contacts {touches} acid {goop_hits} kills {kills} by spell {spell_kills}");
    assert!(hp.dead);
    assert_eq!((touches, goop_hits), (0, 0));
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
    // He walks left from wherever the fight ended until he stands over the shaft (x46.04), and the rest runs
    // on the clock of that arrival.
    let mut over_shaft = None;
    for tick in 0..640 {
        if over_shaft.is_none() && p.x <= 46 * ONE + ONE / 10 {
            over_shaft = Some(tick);
        }
        let since = over_shaft.map(|t| tick - t + 132);
        if since == Some(320) {
            break;
        }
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
        let dir = match since {
            None if tick >= 12 => -1,
            Some(272..=281) => -1,
            _ => 0,
        };
        let down = matches!(since, Some(140 | 180 | 220));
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
        if down || since == Some(310) {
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
            } else if shaman::BONE_GATE_ID != usize::MAX {
                // The cooked scene holds the Bone Gate: OPEN reaches it as the guest's does (shaman.rs `tick`),
                // and the slab is gone once its opening has played.
                assert!(state.open_scripted_gate(shaman::BONE_GATE_ID, shaman::BONE_GATE_WAIT));
                for _ in 0..shaman::BONE_GATE_WAIT {
                    assert!(!state.broken(shaman::BONE_GATE_ID));
                    state.tick();
                }
                assert!(state.broken(shaman::BONE_GATE_ID));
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

/// The spat Roller against a flat floor: its landing, its Recoil and what can hit it. No bank needed.
/// Original: sharedassets50.assets:59 `Roller` FSM, its Recoil component and NailSlash (layer 11, no NonBouncer).
mod roller_tests {
    use super::{body, roller, HeroAttacks, HeroHit, Player, FIREBALL_PARAMS, ONE, VITAL_PARAMS};
    use hk_sim::hero_attack::{Class, Source};

    const FLOOR: [i32; 4] = [-200 * ONE, 0, 200 * ONE, 0];
    /// The Roller's centre when it rests on FLOOR (its collider bottom is 42998 below it).
    const REST: i32 = 42998;
    const SQUARE: [[i32; 2]; 4] = [[-ONE, -ONE], [ONE, -ONE], [ONE, ONE], [-ONE, ONE]];

    /// The Roller is one static, as in the guest: tests that use it take turns.
    pub fn alone() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn step(hero: [i32; 2], attacks: &HeroAttacks) -> roller::Events {
        let mut p = Player::spawn(hero[0], hero[1]);
        p.grounded = true;
        roller::tick(0, hero, body(&p), attacks, ONE, Some((1, |_| FLOOR)))
    }
    fn idle(hero: [i32; 2]) -> roller::Events {
        step(hero, &HeroAttacks::new())
    }
    /// A nail swing of `kind` (0 side, 2 up, 3 down) facing `facing`, around `at`.
    fn swing(at: [i32; 2], kind: u16, facing: i32) -> HeroAttacks {
        let mut hit = HeroHit::polygon(Source::Nail, Class::Slash, &SQUARE, at, facing);
        hit.kind = kind;
        hit.damage = VITAL_PARAMS.nail_damage;
        let mut attacks = HeroAttacks::new();
        attacks.push(hit);
        attacks
    }
    fn at() -> [i32; 2] {
        roller::probe().expect("a live Roller").0
    }
    fn velocity() -> [i32; 2] {
        roller::probe().expect("a live Roller").1
    }
    /// Spit one from `from` at `velocity` and wait until it has landed and rolls.
    fn landed(from: [i32; 2], velocity: [i32; 2], hero: [i32; 2]) -> u32 {
        roller::reset();
        roller::spawn(0, from, velocity, true);
        for tick in 0..240 {
            idle(hero);
            if roller::probe().unwrap().2 {
                return tick;
            }
        }
        panic!("the Roller never landed");
    }
    const FAR: [i32; 2] = [150 * ONE, REST];
    #[test]
    fn idle_spat_roller_sees_the_knight_at_fifteen_units_only_through_open_terrain() {
        let _turn = alone();
        landed([0, 3 * ONE], [12 * ONE, 0], FAR);
        for _ in 0..300 { idle(FAR); }
        let [x, y] = at();
        assert_eq!(velocity()[0], 0);
        for _ in 0..60 { idle([x + 21 * ONE, y]); }
        assert_eq!(at()[0], x, "outside the spawned alert range");
        let wall = [x + 5 * ONE, 0, x + 5 * ONE, 4 * ONE];
        for distance in [8, 15] {
            let hero = [x + distance * ONE, y];
            let mut p = Player::spawn(hero[0], hero[1]);
            p.grounded = true;
            for _ in 0..60 {
                roller::tick(0, hero, body(&p), &HeroAttacks::new(), ONE,
                    Some((2, |i| [FLOOR, wall][i])));
            }
            assert_eq!(at()[0], x, "a wall blocks the alert at {distance} units");
        }
        for _ in 0..60 { idle([x + 15 * ONE, y]); }
        assert!(at()[0] > x, "open line of sight inside the wider spawned range");
        roller::reset();
    }

    /// `Roll R` reads the body's velocity (GetVelocity2d) before it adds Acceleration, and nothing slows a
    /// frictionless body that lands: a spat Roller rolls on at the 12 units/s it flew with, up to Max Speed 14.
    #[test]
    fn a_spat_roller_lands_rolling_at_its_flight_speed() {
        let _turn = alone();
        super::enemies::DUST.with(|d| d.set(None));
        landed([0, 3 * ONE], [12 * ONE, 0], FAR);
        let landing = at()[0];
        assert_eq!(super::enemies::DUST.with(|d| d.take()), None, "no dust in flight");
        for _ in 0..3 {
            idle(FAR);
        }
        assert_eq!(super::enemies::DUST.with(|d| d.take()), Some(-5898));
        assert!(velocity()[0] >= 12 * ONE, "rolls on from its flight speed, not from rest ({})", velocity()[0]);
        assert!(at()[0] - landing >= 3 * (12 * ONE / 60), "three ticks at 12 units/s or more");
        for _ in 0..10 {
            idle(FAR);
        }
        assert_eq!(velocity()[0], 14 * ONE, "clamped at Max Speed");
        roller::reset();
    }

    /// Recoil only translates the transform (25 units/s for .15 s along the attack); the body keeps its velocity
    /// and gravity, and `In Air` has no RECOIL HORIZONTAL. A Roller hit in the air keeps falling while pushed back.
    #[test]
    fn an_airborne_roller_keeps_falling_while_it_recoils() {
        let _turn = alone();
        roller::reset();
        roller::spawn(0, [0, 12 * ONE], [12 * ONE, 0], true);
        for _ in 0..20 {
            idle(FAR);
        }
        let (start, fall) = (at(), velocity()[1]);
        assert!(fall < -10 * ONE && start[1] > 6 * ONE, "falling, well above the floor");
        let hits = step(FAR, &swing(start, 0, -1));
        assert_eq!(hits.hits, 1);
        let mut last = (at(), velocity()[1]);
        for tick in 0..8 {
            idle(FAR);
            let now = (at(), velocity()[1]);
            assert!(now.1 < last.1, "tick {tick}: gravity still pulls ({} then {})", last.1, now.1);
            assert!(now.0[1] <= last.0[1] + last.1 / 60 / 2, "tick {tick}: it falls at its speed, no hover");
            assert!(now.0[0] < last.0[0], "tick {tick}: pushed back faster than it flies");
            last = now;
        }
        assert_eq!(velocity()[0], 12 * ONE, "the flight's own horizontal speed is not touched");
        for _ in 0..3 {
            idle(FAR);
        }
        let x = at()[0];
        idle(FAR);
        assert!(at()[0] > x, "the push is over: it flies on");
        roller::reset();
    }

    /// `RecoilByDirection` takes the attack's cardinal direction, not the side the Knight stands on: a Roller that
    /// has rolled past his centre is still pushed the way the nail swings.
    #[test]
    fn recoil_follows_the_swing_not_the_knights_side() {
        let _turn = alone();
        let hero = [0, REST];
        landed([ONE * 3 / 10, REST + ONE / 8], [0, 0], hero);
        let start = at();
        assert!(start[0] > hero[0], "the Roller's centre is right of the Knight's");
        assert_eq!(step(hero, &swing(start, 0, -1)).hits, 1);
        for _ in 0..9 {
            idle(hero);
        }
        assert!(start[0] - at()[0] > 3 * ONE, "a left swing pushes it left ({} to {})", start[0], at()[0]);
        roller::reset();
    }

    /// An up slash sends HIT UP only: the Roller is carried upwards and its roll speed is not reset
    /// (`Recoil Decel` answers RECOIL HORIZONTAL alone).
    #[test]
    fn an_up_slash_lifts_it_and_leaves_the_roll_alone() {
        let _turn = alone();
        landed([0, 3 * ONE], [12 * ONE, 0], FAR);
        for _ in 0..12 {
            idle(FAR);
        }
        let (start, speed) = (at(), velocity()[0]);
        assert_eq!(speed, 14 * ONE);
        assert_eq!(step(FAR, &swing(start, 2, 1)).hits, 1);
        assert_eq!(velocity()[0], 14 * ONE, "no RECOIL HORIZONTAL: it keeps rolling at speed");
        for _ in 0..8 {
            idle(FAR);
        }
        assert!(at()[1] - start[1] > 2 * ONE, "lifted ({} to {})", start[1], at()[1]);
        assert!(at()[0] - start[0] > 8 * (13 * ONE / 60), "and still travelling");
        roller::reset();
    }

    /// Vengeful Spirit's `damages_enemy` reaches every HealthManager it overlaps: 15 against the Roller's 15 HP.
    /// A spell gives no SOUL.
    #[test]
    fn vengeful_spirit_kills_a_roller_and_earns_no_soul() {
        let _turn = alone();
        landed([0, 3 * ONE], [12 * ONE, 0], FAR);
        let c = at();
        let mut attacks = HeroAttacks::new();
        attacks.push(HeroHit::spell_box(
            Source::Fireball,
            [c[0] - ONE, c[1] - ONE / 2, c[0] + ONE, c[1] + ONE / 2],
            FIREBALL_PARAMS.damage,
            -1,
        ));
        let killed = unsafe { roller::HK_ROLLERS_KILLED };
        let events = step(FAR, &attacks);
        assert!(events.killed, "the ball kills it");
        assert_eq!(events.hits, 0, "no SOUL from a spell");
        assert!(roller::probe().is_none());
        assert_eq!(unsafe { roller::HK_ROLLERS_KILLED }, killed + 1);
    }

    /// NailSlash answers any layer 11 collider without NonBouncer: the Knight recoils from a side slash and bounces
    /// off a down slash, on every tick the swing overlaps, whether the HealthManager takes the hit or not.
    #[test]
    fn the_swing_is_reported_for_the_knights_own_recoil() {
        let _turn = alone();
        landed([0, 3 * ONE], [12 * ONE, 0], FAR);
        let first = step(FAR, &swing(at(), 0, -1));
        assert_eq!((first.hits, first.slashed), (1, Some((0, -1))));
        let again = step(FAR, &swing(at(), 3, 1));
        assert_eq!((again.hits, again.slashed), (0, Some((3, 1))), "in the hit cooldown it still answers the nail");
        assert_eq!(idle(FAR).slashed, None);
        roller::reset();
    }
}
