//! The Hornet adapter end to end on the host: the original's FSMs on a flat floor, the Knight walking up to the Encounter,
//! the fight, a kill by nail strikes, the corpse that writes `hornet1Defeated` and sends `HORNET LEAVE`.
#![cfg(feature = "boss")]
use hk_sim::hornet::fight;
use hk_sim::hero_attack::AttackType;
use hk_sim::hornet_fight::{field, Effect, Fight, Input, Phase, Strike};
use hk_sim::ONE;

/// The floor under the boss's authored place (its collider's bottom edge), 100 units either side.
fn floor(_: usize) -> [i32; 4] {
    [0, 27 * ONE + 3000, 100 * ONE, 27 * ONE + 3000]
}

struct Run {
    f: Box<Fight>,
    effects: Vec<Effect>,
    hero: [i32; 2],
    convo: bool,
    tick: u32,
}

impl Run {
    fn new() -> Self {
        let mut f = Box::new(Fight::blank());
        f.begin(7, false, [0; 8]);
        Run { f, effects: vec![], hero: [5 * ONE, 27 * ONE + 3000], convo: false, tick: 0 }
    }
    fn tick(&mut self, strike: Option<Strike<'_>>) {
        self.tick_with(strike, None);
    }
    fn tick_with(&mut self, strike: Option<Strike<'_>>, thorns: Option<Strike<'_>>) {
        self.tick_all(strike, thorns, None);
    }
    fn tick_all(&mut self, strike: Option<Strike<'_>>, thorns: Option<Strike<'_>>, spell: Option<Strike<'_>>) {
        let h = self.hero;
        let body = [h[0] - ONE / 4, h[1], h[0] + ONE / 4, h[1] + ONE + ONE / 2];
        let input = Input {
            hero: h,
            hero_body: body,
            camera: [h[0], h[1], -38 * ONE],
            dt_scaled: ONE,
            dt_real: ONE,
            strike,
            thorns,
            spell,
            conversation_done: std::mem::take(&mut self.convo),
        };
        let mut out = vec![];
        self.f.step(&input, 1, &floor, &mut |e| out.push(e));
        for e in &out {
            if matches!(e, Effect::Conversation { .. }) {
                // The dialogue box finishes a few seconds after it starts; the fight waits on it.
                self.convo = true;
            }
        }
        self.effects.extend(out);
        self.tick += 1;
    }
    fn run(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.tick(None);
        }
    }
}

#[test]
fn the_fight_starts_when_the_knight_walks_into_the_encounter() {
    let mut r = Run::new();
    assert_eq!(r.f.phase, Phase::Asleep);
    // Far from the Encounter's box nothing happens for a good while.
    r.run(300);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })), "{:?}", r.effects);
    // Walk in: the Encounter FSM starts the title, the conversation and the music.
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(600);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })), "the Encounter never began its conversation: {:?}", &r.effects[..r.effects.len().min(12)]);
}

#[test]
fn a_boss_that_is_asked_to_hold_still_stays_in_its_arena() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(1500);
    let x = r.f.boss.world.ent[0].pos[0];
    let [lo, hi] = fight::ARENA_X;
    assert!(x >= lo && x <= hi, "x {x}");
}

#[test]
fn killing_hornet_runs_the_corpse_to_the_defeat_and_the_leave() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    // Strike her wherever she is, every 20 ticks, with the nail's damage, until she dies.
    let mut guard = 0;
    while r.f.phase != Phase::Dying && r.f.phase != Phase::Gone {
        let at = r.f.boss.world.world_of(0).0;
        let poly = [[at[0] - ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
        r.tick(Some(Strike { polygon: &poly, kind: 0, damage: 5, facing: 1, magnitude: ONE }));
        r.run(19);
        guard += 1;
        assert!(guard < 400, "hp {}", r.f.health.hp);
    }
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Died)));
    let mut seen = vec![];
    for _ in 0..60 * 40 {
        r.tick(None);
        let st = r.f.corpse_state();
        if seen.last() != Some(&st) {
            seen.push(st);
        }
    }
    eprintln!("corpse states {:?} effects after death {:?}", seen, &r.effects[r.effects.len().saturating_sub(12)..]);
    let wrote = r.effects.iter().any(|e| matches!(e, Effect::Persist { field: field::HORNET1_DEFEATED, value } if *value != 0));
    assert!(wrote, "the corpse never wrote hornet1Defeated");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::CloakLeaves)), "the corpse never sent HORNET LEAVE");
    // The arena is sealed for the fight and opens again when she is dead: a Knight who killed her must be able to leave.
    assert!(r.effects.iter().any(|e| matches!(e, Effect::GatesClose)), "the Encounter never closed the gates");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::GatesOpen)), "the gates never opened again: {:?}", &r.effects[r.effects.len().saturating_sub(12)..]);
    assert_eq!(r.f.phase, Phase::Gone);
    assert_eq!(r.f.boss.world.unhandled, 0, "an action type with no handler was reached (family << 8 | op)");
}

/// Thorns of Agony's `Thorn Hit` (attack type Generic) goes through `HealthManager.Hit` as the nail does: it takes her health
/// and kills her, reported as not the nail's (no `SoulGain`), with no Tink and no nail recoil for the Knight.
#[test]
fn thorns_hurt_and_kill_her_as_the_nail_does_without_being_the_nail() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    let mut guard = 0;
    let mut landed = 0;
    while r.f.phase != Phase::Dying && r.f.phase != Phase::Gone {
        let at = r.f.boss.world.world_of(0).0;
        let poly = [[at[0] - ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
        let hp = r.f.health.hp;
        let before = r.effects.len();
        r.tick_with(None, Some(Strike { polygon: &poly, kind: 0, damage: 3, facing: 0, magnitude: 3 * ONE / 2 }));
        assert!(!r.f.reached, "the strike is not the nail's");
        let new = &r.effects[before..];
        assert!(!new.iter().any(|e| matches!(e, Effect::Tink { .. })));
        assert!(!new.iter().any(|e| matches!(e, Effect::Struck { attack: AttackType::Nail, .. })));
        if new.iter().any(|e| matches!(e, Effect::Struck { attack: AttackType::Generic, .. })) {
            assert!(r.f.health.dead || r.f.health.hp == hp - 3, "hp {hp} -> {}", r.f.health.hp);
            landed += 1;
        }
        r.run(19);
        guard += 1;
        assert!(guard < 400, "hp {}", r.f.health.hp);
    }
    assert!(landed > 1, "{landed}");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Died)));
}

/// Vengeful Spirit's ball (attack type Spell) goes through `HealthManager.Hit` as the nail does: it takes her health and kills
/// her, reported as a spell's (no `SoulGain`), with no Tink and no nail recoil for the Knight, and her recoil is the ball's
/// direction at its `magnitudeMult`.
#[test]
fn vengeful_spirit_hurts_and_kills_her_as_the_nail_does_without_being_the_nail() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    let mut guard = 0;
    let mut landed = 0;
    while r.f.phase != Phase::Dying && r.f.phase != Phase::Gone {
        let at = r.f.boss.world.world_of(0).0;
        let ball = [[at[0] - ONE, at[1] - ONE], [at[0] + ONE, at[1] - ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
        let hp = r.f.health.hp;
        let before = r.effects.len();
        r.tick_all(None, None, Some(Strike { polygon: &ball, kind: 0, damage: 15, facing: -1, magnitude: 3 * ONE / 2 }));
        assert!(!r.f.reached, "the ball is not the nail");
        let new = &r.effects[before..];
        assert!(!new.iter().any(|e| matches!(e, Effect::Tink { .. })));
        assert!(!new.iter().any(|e| matches!(e, Effect::Struck { attack: AttackType::Nail | AttackType::Generic, .. })));
        if new.iter().any(|e| matches!(e, Effect::Struck { attack: AttackType::Spell, .. })) {
            assert!(r.f.health.dead || r.f.health.hp == hp - 15, "hp {hp} -> {}", r.f.health.hp);
            landed += 1;
        }
        r.run(19);
        guard += 1;
        assert!(guard < 400, "hp {}", r.f.health.hp);
    }
    assert!(landed > 1, "{landed}");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Died)));
}

#[test]
fn reaching_the_hero_detector_with_a_nail_does_not_skip_the_greeting() {
    let mut r = Run::new();
    r.hero[0] = 34 * ONE;
    r.run(30);
    // The Knight is east of the Hero Detector (right edge 32.27). The left
    // slash crosses it, well short of the waiting Hornet and Attack Detect.
    let slash = [[31, 27], [33, 27], [33, 28], [31, 28]].map(|[x, y]| [x * ONE, y * ONE]);
    assert!(!hk_sim::polygon_hits_box(&slash, fight::ATTACK_DETECT));
    r.tick(Some(Strike { polygon: &slash, kind: 0, damage: 5, facing: -1, magnitude: ONE }));
    r.run(600);
    assert_eq!(r.f.phase, Phase::Asleep);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::GatesClose)), "the nail sealed the arena");
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })));

    r.hero[0] = 31 * ONE;
    r.run(600);
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })));
}

/// The ball on the Encounter's `Attack Detect` box (a `Hero Spell` trigger) sends `ATTACKED`: the waiting Hornet skips her
/// conversation and leaps into the fight. Walking in still talks (the first test).
#[test]
fn a_ball_at_the_waiting_hornet_starts_the_fight_without_the_conversation() {
    let mut r = Run::new();
    r.run(30);
    let d = fight::ATTACK_DETECT;
    let ball = [[d[0], d[1]], [d[0] + ONE, d[1]], [d[0] + ONE, d[1] + ONE], [d[0], d[1] + ONE]];
    r.tick_all(None, None, Some(Strike { polygon: &ball, kind: 0, damage: 15, facing: 1, magnitude: 3 * ONE / 2 }));
    r.run(600);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })), "she talked after the ball");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::GatesClose)), "the fight never began: {:?}", &r.effects[..r.effects.len().min(12)]);
}

#[test]
fn a_defeated_hornet_is_not_loaded() {
    let mut f = Box::new(Fight::blank());
    let mut pd = [0; 8];
    pd[field::HORNET1_DEFEATED as usize] = 1;
    f.begin(1, true, pd);
    assert_eq!(f.phase, Phase::Gone);
}

#[test]
fn the_corpse_tree_alone_runs_to_its_end() {
    use hk_sim::hornet::Boss;
    let mut c = Box::new(Boss::blank_corpse());
    c.init(3);
    c.world.ent[0].pos = [30 * ONE, 28 * ONE, 0];
    c.enter();
    let mut seen = vec![c.tree().state(0)];
    for _ in 0..600 {
        c.env.dt_scaled = ONE;
        c.env.dt_real = ONE;
        c.step(1);
        let s = c.tree().state(0);
        if seen.last() != Some(&s) {
            seen.push(s);
        }
    }
    let off = c.tree().block().inactive(0);
    eprintln!("alone: {:?} pd {:?} inactive {}", seen, c.pd, off);
}

#[test]
fn needle_sparks_open_back_toward_the_knight_on_the_struck_face() {
    use hk_sim::hornet_fight::needle_spark;
    let bounds = [10, 20, 30, 22];
    assert_eq!(needle_spark(bounds, [4, 21], 0, 1), (0, [10, 21]));
    assert_eq!(needle_spark(bounds, [38, 21], 1, -1), (2, [30, 21]));
    assert_eq!(needle_spark(bounds, [12, 9], 2, 1), (1, [12, 20]));
    assert_eq!(needle_spark(bounds, [12, 31], 3, 1), (3, [12, 22]));
    assert_eq!(needle_spark(bounds, [12, 21], 3, 1), (3, [12, 21]));
}

#[test]
fn a_nail_can_recoil_and_pogo_on_the_thrown_needle_without_damaging_hornet() {
    use hk_sim::fsm3_world::flag;
    let mut r = Run::new();
    r.hero[0] = 27 * ONE;
    // Let the live tree choose Throw and detach the needle. Follow its
    // trigger with a small test polygon, away from the boss's own collider.
    for _ in 0..60 * 180 {
        r.tick(None);
        let w = &r.f.boss.world;
        if w.ent[8].on(flag::COLLIDER) && w.active_in_hierarchy(8)
            && (w.world_of(8).0[0] - w.world_of(0).0[0]).abs() > 4 * ONE
        {
            break;
        }
    }
    let hp = r.f.health.hp;
    let begin = r.effects.len();
    let mut response = hk_sim::NailResponse::new();
    let mut knight = hk_sim::Player::spawn(r.hero[0], r.hero[1]);
    let params = hk_sim::NailResponseParams {
        recoil_ticks: 11, recoil_speed: 245760, bounce_ticks: 15, high_bounce_ticks: 17,
        bounce_speed: 12 * ONE, down_speed: 0,
    };
    for tick in 0..=15 {
        let w = &r.f.boss.world;
        assert!(w.ent[8].on(flag::COLLIDER) && w.active_in_hierarchy(8), "needle inactive at {tick}");
        let [x, y, _] = w.world_of(8).0;
        assert!((x - w.world_of(0).0[0]).abs() > 2 * ONE);
        let d = ONE / 16;
        let poly = [[x - d, y - d], [x + d, y - d], [x + d, y + d], [x - d, y + d]];
        let before = r.effects.len();
        // Exercise the independent callbacks, including a downward contact
        // during cooldown. This is a collision probe, not a controller replay.
        let kind = match tick { 4 => 3, 15 => 2, _ => 0 };
        let hit = Strike { polygon: &poly, kind, damage: 5, facing: 1, magnitude: ONE };
        r.tick((!matches!(tick, 2 | 14)).then_some(hit));
        let fresh = matches!(tick, 0 | 15);
        let tink = r.effects[before..].iter().any(|e| matches!(e, Effect::Tink { .. }));
        assert_eq!(tink, fresh, "tink on tick {tick}");
        assert_eq!(r.f.reached, fresh || tick == 4, "nail response on tick {tick}");
        if fresh {
            assert!(r.effects[before..].contains(&Effect::Shake { average: false }));
        }
        if r.f.reached {
            knight.vy = ONE;
            response.contact(params, u16::from(kind), hit.facing, &mut knight);
            match kind {
                0 => assert_eq!(response.recoil_direction, -1),
                3 => assert_eq!(response.bounce_left, params.bounce_ticks),
                2 => assert_eq!(knight.vy, params.down_speed),
                _ => unreachable!(),
            }
        }
    }
    assert_eq!(r.f.health.hp, hp);
    assert!(!r.effects[begin..].iter().any(|e| matches!(e, Effect::Struck { .. })));
}

#[test]
fn a_standing_knight_is_fought_with_the_whole_move_set() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    let mut states = std::collections::BTreeSet::new();
    let mut xs = (i32::MAX, i32::MIN);
    for _ in 0..60 * 90 {
        r.tick(None);
        states.insert(r.f.boss.tree().state(0));
        let x = r.f.boss.world.ent[0].pos[0];
        xs = (xs.0.min(x), xs.1.max(x));
    }
    let hurt = r.effects.iter().filter(|e| matches!(e, Effect::HeroHurt { .. })).count();
    eprintln!("Control states visited {}, x range {:.1}..{:.1}, hero hurt {} ticks", states.len(), xs.0 as f64 / 65536.0, xs.1 as f64 / 65536.0, hurt);
    assert!(states.len() >= 10, "{states:?}");
    assert!(xs.1 - xs.0 > 3 * ONE, "she never moved");
    assert!(hurt > 0, "a Knight who stands still is never touched");
    assert_eq!(r.f.boss.world.unhandled, 0, "an action type with no handler was reached (family << 8 | op)");
}

#[test]
fn a_fight_can_begin_in_zeroed_memory_and_its_size_is_the_modules_state_block() {
    use std::mem::{size_of, MaybeUninit};
    eprintln!("size_of::<Fight>() = {}", size_of::<Fight>());
    assert!(size_of::<Fight>() <= hk_sim::hornet_fight::STATE_BYTES, "the module's state block is too small: {}", size_of::<Fight>());
    // The pool hands the guest zeroed bytes; a Fight starts there with no value ever built.
    let mut mem: Box<MaybeUninit<Fight>> = Box::new_zeroed();
    // SAFETY: all-zero is a valid Fight until `begin`, which rewrites it.
    let f: &mut Fight = unsafe { mem.assume_init_mut() };
    f.begin(5, false, [0; 8]);
    assert_eq!(f.phase, Phase::Asleep);
    let input = Input { hero: [5 * ONE, 27 * ONE], hero_body: [0; 4], camera: [0; 3], dt_scaled: ONE, dt_real: ONE, strike: None, thorns: None, spell: None, conversation_done: false };
    for _ in 0..120 {
        f.step(&input, 1, &floor, &mut |_| {});
    }
}

#[test]
fn the_sphere_flash_plays_once_and_its_object_goes_out() {
    // `Flash Effect` (the white burst of every Sphere): its `FSM` plays frame 0 with `Tk2dPlayFrame` (the animator's
    // `PlayFromFrame`, so the clip runs on from there), watches for the clip's end and deactivates the object.
    const FLASH: u32 = 2147483681;
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    let (mut run, mut longest, mut shown) = (0u32, 0u32, 0u32);
    for _ in 0..60 * 90 {
        r.tick(None);
        let w = &r.f.boss.world;
        let on = (0..w.n).any(|i| {
            let e = &w.ent[i as usize];
            e.clip == FLASH && e.on(hk_sim::fsm3_world::flag::MESH) && w.active_in_hierarchy(i)
        });
        run = if on { run + 1 } else { 0 };
        shown += on as u32;
        longest = longest.max(run);
    }
    eprintln!("flash shown {shown} ticks, longest run {longest}");
    assert!(shown > 0, "no Sphere in 90 s");
    assert!(longest < 60, "the flash stayed up {longest} ticks");
}

/// A Knight who saw her greeting (`hornetGreenpath` 4, written by the Encounter's `Point` and `Leap Back`) and died comes back to a
/// Hornet waiting to refight: the Encounter `Init` destroys itself (4 or more), `Control` `Inert` goes to `Refight Ready`, and
/// `Refight Wake` closes the gates and goes straight to `Music`. No conversation, no hero lock.
#[test]
fn a_retry_skips_the_greeting() {
    let mut f = Box::new(Fight::blank());
    let mut pd = [0; 8];
    pd[field::HORNET_GREENPATH as usize] = 4;
    f.begin(7, false, pd);
    let mut r = Run { f, effects: vec![], hero: [5 * ONE, 27 * ONE + 3000], convo: false, tick: 0 };
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    eprintln!("effects {:?}", &r.effects[..r.effects.len().min(30)]);
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::Conversation { .. })), "a retry replayed the greeting");
    assert!(!r.effects.iter().any(|e| matches!(e, Effect::HeroControl { regain: false })), "a retry locked the Knight");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::GatesClose)), "Refight Wake never closed the gates");
    assert!(r.effects.iter().any(|e| matches!(e, Effect::Music { .. })), "the refight never reached Music");
    assert_eq!(r.f.boss.world.unhandled, 0);
}

/// Her death as the corpse's `Blow` asks for it (review 12-04 GHK-3, GHK-4): `FreezeMoment(0)` twice, the ghost flings with
/// the numbers host/hk-cook break_effects/fx.rs `collect_hornet` cooks, `White Wave` from pool 4, and the grass emitters
/// (handles 5 and 8) as she leaps away.
#[test]
fn her_death_freezes_flings_ghosts_and_leaves_through_the_grass() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    let mut guard = 0;
    while r.f.phase != Phase::Dying && r.f.phase != Phase::Gone {
        let at = r.f.boss.world.world_of(0).0;
        let poly = [[at[0] - ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
        r.tick(Some(Strike { polygon: &poly, kind: 0, damage: 5, facing: 1, magnitude: ONE }));
        r.run(19);
        guard += 1;
        assert!(guard < 400);
    }
    let start = r.effects.iter().position(|e| matches!(e, Effect::Died)).unwrap();
    // Corpse Hornet 1 (sharedassets105:62) runs Set PD and Blow immediately.
    // End sends a separate shake and HORNET LEAVE, which starts the Cloak fall.
    assert!(r.effects[start..].iter().any(|e| matches!(e, Effect::Persist { field: field::HORNET1_DEFEATED, value: 1 })));
    assert!(!r.effects[start..].iter().any(|e| matches!(e, Effect::GatesOpen | Effect::CloakLeaves)));
    let before_departure = r.f.boss.pd;
    assert_eq!(before_departure[field::HAS_DASH as usize], 0);
    r.run(60 * 40);
    let after = &r.effects[start..];
    let shakes: Vec<_> = after.iter().filter_map(|e| match e {
        Effect::Shake { average } => Some(*average),
        _ => None,
    }).collect();
    assert_eq!(shakes, [true, false], "Blow then End");
    assert_eq!(after.iter().filter(|e| matches!(e, Effect::GatesOpen)).count(), 1);
    assert_eq!(after.iter().filter(|e| matches!(e, Effect::CloakLeaves)).count(), 1);
    assert_eq!(after.iter().filter(|e| matches!(e, Effect::FreezeMoment { kind: 0 })).count(), 2);
    let flings: Vec<_> = after
        .iter()
        .filter_map(|e| match *e {
            Effect::Fling { prefab, count, speed, angle, .. } => Some((prefab, count, speed, angle)),
            _ => None,
        })
        .collect();
    assert_eq!(flings.len(), 2, "{flings:?}");
    let (speed, angle) = ([2 * ONE, 35 * ONE], [0, 360 * ONE]);
    assert_eq!(flings[0], (2, 8, speed, angle));
    assert!(flings[1].0 == 3 && (2..=3).contains(&flings[1].1) && flings[1].2 == speed && flings[1].3 == angle, "{flings:?}");
    assert!(after.iter().any(|e| matches!(e, Effect::Spawn { pool: 4, .. })));
    for object in [5, 8] {
        assert!(after.iter().any(|e| matches!(*e, Effect::Particles { object: o, .. } if o == object)), "no emitter {object}");
    }
    // Returning with the kill saved before HORNET LEAVE cannot replay the
    // greeting, the fight or the corpse sequence. The shiny checks PD itself.
    let defeated = before_departure[field::HORNET1_DEFEATED as usize] != 0;
    r.f.begin(7, defeated, before_departure);
    r.effects.clear();
    r.run(600);
    assert_eq!(r.f.phase, Phase::Gone);
    assert!(r.effects.is_empty());
}

/// `TakeDamage` sends `STUN DAMAGE` to `Stun Control` after a hit she survives, so enough hits stagger her: `Stun Start`
/// spawns `Stun Effect` (pool 20). Before the event reached her she was never stunned (GHK-5).
#[test]
fn enough_hits_stagger_her_with_the_stun_effect() {
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    let mut stunned = false;
    for t in 0..60 * 240 {
        if t > 900 && r.f.phase != Phase::Dying && t % 12 == 0 && r.f.health.hp > 30 {
            let at = r.f.boss.world.world_of(0).0;
            r.hero = [at[0] - 2 * ONE, r.hero[1]];
            let poly = [[at[0] - ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
            r.tick(Some(Strike { polygon: &poly, kind: 0, damage: 1, facing: 1, magnitude: ONE }));
        } else {
            r.tick(None);
        }
        if r.effects.iter().any(|e| matches!(e, Effect::Spawn { pool: 20, .. })) {
            stunned = true;
            break;
        }
    }
    assert!(stunned, "no Stun Effect in four minutes of hits");
}

#[test]
fn a_slash_that_overlaps_her_for_several_ticks_lands_once() {
    // HealthManager.NonFatalHit opens the 0.2 s evasion window on every hit: the nail's slash stays out for several
    // ticks, and it may take her points only on the first of them.
    let mut r = Run::new();
    r.hero = [27 * ONE, 27 * ONE + 3000];
    r.run(900);
    let hp = r.f.health.hp;
    for _ in 0..4 {
        let at = r.f.boss.world.world_of(0).0;
        let poly = [[at[0] - ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] - 2 * ONE], [at[0] + ONE, at[1] + ONE], [at[0] - ONE, at[1] + ONE]];
        r.tick(Some(Strike { polygon: &poly, kind: 0, damage: 5, facing: 1, magnitude: ONE }));
    }
    assert_eq!(r.f.health.hp, hp - 5, "one slash over four ticks");
    let struck = r.effects.iter().filter(|e| matches!(e, Effect::Struck { .. })).count();
    assert_eq!(struck, 1);
}
