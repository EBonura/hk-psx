//! Greenpath's Moss Knights in the guest (docs/MOSS_KNIGHT.md): `hk_sim::moss_knight` run on the
//! shared walker body, drawn from the boss bank host/moss_knight.py cooks into Fungus1_21 and
//! Fungus1_32, and the two `Battle Control`s whose only enemy is a knight:
//!
//! - Fungus1_21's `Battle Scene` (the ambush owner, role 1): gate 15 is shut from load (`Start
//!   Closed`); the knight's death makes `Complete` write `Activated` and send `BG OPEN` 1.5 s later.
//!   A won arena deactivates the knight (`Activate`) and quick-opens the gate.
//! - Fungus1_32's `Battle Scene v2` (B, role 2): the Knight crossing its trigger, or a hit on B's
//!   Wake Box (`BATTLE EARLY START`), sends `BATTLE START` (B wakes) and `BG CLOSE` (both bone
//!   gates; `battle_gates::close` also arms the battle camera lock). Two seconds after B dies,
//!   `End` writes `Activated` and sends `BG OPEN`. A won arena destroys B and leaves C (role 3),
//!   which `Detect` deactivates on every unwon visit.
//!
//! Everything here is the `moss_walker` room module's (host/code_modules.py): the resident side
//! only asks whether the module is in, then calls these.
use super::{
    draw_bank_parts, edges_near, grains, segment_hits_terrain, Actor, ActorSpec, Draws,
    RunnerContext, RunnerEvent, RunnerEventKind, Runtime,
};
use hk_format::Room;
use hk_sim::moss_knight::{self as mk, MossKnight, Phase, Senses};
use hk_sim::runner_senses as q;
use hk_sim::ActorController;

#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/moss_knight_art.rs"));
/// The host tests have no cooked data: their fixture stands in (shared/hk-sim/tests/enemy_runtime.rs).
#[cfg(test)]
use crate::moss_knight_art::*;

/// The pooled `Grass Ball`'s sprite: the bank clip after the body and effect clips.
pub(super) const BALL_CLIP: usize = mk::CLIPS;
/// `Fire`'s `impact_clip` that names a Grass Ball (which has none); its `shot_clip` carries the
/// bank's anchor, so the pool can draw it from the scene's bank.
pub(super) const BALL_SHOT: u16 = 0xfffe;
/// `Complete`'s `BG OPEN` delay (1.5 s) and `End Wait` (2 s).
const AMBUSH_OPEN_TICKS: u16 = 90;
const LOCK_END_TICKS: u16 = 120;
/// `Detect Hit` on the Wake Box: a strike within this x distance wakes him.
const WAKE_DISTANCE: i32 = 8 * hk_sim::ONE;

const FLAG_DORMANT: u8 = 1;
const FLAG_WAKE_RANGE: u8 = 2;
const FLAG_WAKE_TRIGGER: u8 = 4;
const FLAG_WAKE_BATTLE: u8 = 8;
const FLAG_LAKESIDE: u8 = 64;
const ROLE_AMBUSH: u8 = 1;
const ROLE_LOCK: u8 = 2;
const ROLE_STAND_IN: u8 = 3;

const ARENA_NONE: u8 = 0;
const ARENA_WAITING: u8 = 1;
const ARENA_FIGHTING: u8 = 2;
const ARENA_ENDING: u8 = 3;
const ARENA_OPEN: u8 = 4;

#[derive(Clone, Copy)]
pub(super) struct Knight {
    pub(super) controller: MossKnight,
    flags: u8,
    /// Set on a placement the arena removed (B once won, C until won, a won ambush's knight).
    gone: bool,
    /// Its death has been counted by the arena it owns.
    reported: bool,
    /// The hero overlapped the Wake Range / trigger Wake Box last tick (OnTriggerEnter2D).
    inside: bool,
    /// A Wake Box strike this tick, answered on the next advance.
    struck: bool,
    /// The active blade's Spike Hit Effect is waiting for NailParryRecover.
    parried: bool,
    arena: u8,
    timer: u16,
}
impl Knight {
    fn role(&self) -> u8 {
        self.flags >> 4 & 3
    }
    pub(super) fn gone(&self) -> bool {
        self.gone
    }
}

fn bank(spec: &ActorSpec) -> crate::boss_art::Bank {
    bank_at(spec.turn_clip)
}
fn bank_at(anchor: u16) -> crate::boss_art::Bank {
    #[cfg(not(test))]
    {
        crate::boss_art::Bank { anchor, sprites: &MK_ART_SPRITES, clips: &MK_ART_CLIPS, sequence: &MK_ART_SEQUENCE }
    }
    #[cfg(test)]
    {
        let _ = anchor;
        crate::moss_knight_art::BANK
    }
}
/// A facing-left local box at the knight, mirrored when he faces right.
fn world(b: [i32; 4], at: [i32; 2], facing: i32) -> [i32; 4] {
    let b = if facing > 0 { [-b[2], b[1], -b[0], b[3]] } else { b };
    [at[0] + b[0], at[1] + b[1], at[0] + b[2], at[1] + b[3]]
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// `Pause` -> `Initialise`, and the owning `Battle Control`'s `Init` for an arena role.
#[inline(never)]
pub(super) fn seat(scene: usize, initial_direction: i32, flags: u8, seed: u32) -> Knight {
    let mut k = Knight {
        controller: MossKnight::new(seed, initial_direction as i8, flags & FLAG_DORMANT != 0),
        flags,
        gone: false,
        reported: false,
        inside: false,
        struck: false,
        parried: false,
        arena: ARENA_NONE,
        timer: 0,
    };
    if flags & FLAG_LAKESIDE != 0 {
        k.controller.watch_lake();
    }
    let role = k.role();
    if role != 0 {
        let activated = crate::persist::get(crate::persist::Kind::BattleScene, scene, 0).is_some();
        match role {
            ROLE_AMBUSH | ROLE_LOCK => {
                crate::battle_gates::arena_entry(scene, activated);
                k.gone = activated;
                k.reported = activated;
                k.arena = if activated { ARENA_OPEN } else { ARENA_WAITING };
                // Fungus1_21's `Init` counts `Battle Enemies` from load: the fight is on already.
                if role == ROLE_AMBUSH && !activated {
                    k.arena = ARENA_FIGHTING;
                }
            }
            _ => {
                // C stands only once the arena was won before this visit (`Detect` deactivates it).
                k.gone = !activated;
                k.reported = true;
            }
        }
    }
    k
}

/// One tick of a live knight on the walker body; returns its x velocity (zero while dormant,
/// when the body is kinematic: the caller holds gravity off).
/// One tick of a live knight, its runtime read and written back here: the copy is module code, not
/// resident code at the call site.
#[inline(never)]
pub(super) fn advance(
    actor: &mut Actor,
    spec: &ActorSpec,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
    context: RunnerContext,
    emit: &mut impl FnMut(RunnerEvent),
) -> i32 {
    let Runtime::MossKnight(mut k) = actor.runtime else { return 0 };
    let vx = advance_knight(actor, &mut k, spec, count, edge, context, emit);
    actor.runtime = Runtime::MossKnight(k);
    vx
}
#[inline(always)]
fn advance_knight(
    actor: &mut Actor,
    k: &mut Knight,
    spec: &ActorSpec,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
    context: RunnerContext,
    emit: &mut impl FnMut(RunnerEvent),
) -> i32 {
    let pos = [actor.x, actor.y];
    let facing = k.controller.facing();
    let hero = context.hero_body;
    let ActorController::MossKnight { alert, .. } = spec.controller else {
        return 0;
    };
    let mut senses = Senses { position: pos, hero: context.hero, ..Senses::default() };
    if k.controller.phase() == Phase::Lake {
        // The range's RayCast2d starts at the child object's own pivot,
        // 0.021 units to the right of its parent. A hit also wakes him
        // from outside the trigger, even when the Knight is out of sight.
        let origin = [pos[0] + 1376, pos[1]];
        senses.wake = actor.health.hp < spec.health.health
            || (actor.recoil_left != 0 && actor.recoil[0] != 0)
            || (overlap(world(MK_LAKE_RANGE, pos, facing), hero)
                && q::line_of_sight_near(origin, context.hero, true, count, edge, edges_near).unwrap_or(false));
    } else if k.controller.dormant() {
        // `Wake Range` / C's trigger `Wake Box`: OnTriggerEnter2D sends WAKE.
        let mut inside = false;
        if k.flags & FLAG_WAKE_RANGE != 0 {
            inside |= overlap(world(MK_WAKE_RANGE, pos, facing), hero);
        }
        if k.flags & FLAG_WAKE_TRIGGER != 0 {
            inside |= overlap(world(MK_WAKE_TRIGGER, pos, facing), hero);
        }
        senses.wake = (inside && !k.inside) || core::mem::take(&mut k.struck);
        k.inside = inside;
    } else {
        let in_range = |b: [i32; 4]| overlap(world(b, pos, facing), hero);
        senses.in_attack_range = in_range(MK_ATTACK_RANGE);
        senses.in_evade_range = in_range(MK_EVADE_RANGE);
        senses.in_spit_range = in_range(MK_SPIT_RANGE);
        senses.in_alert_range = in_range(alert);
        let any = senses.in_attack_range || senses.in_evade_range || senses.in_spit_range || senses.in_alert_range;
        senses.can_see_hero = pos != context.hero
            && q::line_of_sight_near(pos, context.hero, any, count, edge, edges_near).unwrap_or(false);
        let shape = q::Shape::from_placement(spec.bounds, alert, actor.initial_direction as i32);
        if let Ok(probes) = q::walker_queries_with(shape, pos, facing, count, edge, edges_near, false) {
            senses.wall = probes.wall;
            senses.floor_ahead = probes.floor_ahead;
        }
        senses.wall_left = segment_hits_terrain(pos, [pos[0] - mk::EVADE_RAY, pos[1]], count, edge);
        senses.camera_in_start_range = hk_sim::runner::camera_in_start_range(context.camera, [actor.x, actor.y, 66]);
    }
    // Enter Shake on this tick, just like a normal WAKE. Its one-second
    // wait and animation clock advance starting on the following tick.
    if k.arena == ARENA_WAITING && k.role() == ROLE_LOCK && overlap(MK_LOCK_TRIGGER, hero) {
        start_lock(actor.scene, pos, k);
    } else {
        let before = k.controller.phase();
        k.controller.tick(senses);
        if k.controller.phase() != before {
            voice(k.controller.phase(), pos);
        }
    }
    // Each trigger stays active for less than the FSM's six-tick pause.
    // Slash2 has its own trigger and can be parried independently.
    k.parried &= k.controller.hitbox() != 0;
    grow_grass(k, pos);
    if k.controller.take_shake() {
        crate::camera::request(crate::camera::Shake::Kill);
    }
    if let Some(spit) = k.controller.take_spit() {
        crate::hit_fx::throw(&grains::KNIGHT_SHOT, pos, -k.controller.facing(), 0);
        emit(RunnerEvent {
            scene: actor.scene,
            source_id: actor.source_id,
            position: pos,
            facing: k.controller.facing(),
            kind: RunnerEventKind::Fire { velocity: spit.velocity, offset: spit.offset, goop: false, shot_clip: spec.turn_clip, impact_clip: BALL_SHOT },
        });
    }
    actor.walk.direction = k.controller.facing();
    k.controller.velocity_x()
}

/// The sounds of the state he enters (Moss Knight Control, level149): a rustle or a cry for every antic, the sword in each
/// slash. `AudioPlayerOneShotSingle`'s pitches are over 4096.
// Compares, not a `match`: a jump table cannot sit in a module (host/code_modules.py rule 2).
#[inline(never)]
fn voice(phase: Phase, at: [i32; 2]) {
    use crate::scene_sfx as sfx;
    let pitched = |event, low, high| sfx::play_at_pitch(event, at, low, high);
    if phase == Phase::Shake {
        pitched(sfx::MOSS_KNIGHT_RUSTLE, 4096, 4096);
    } else if phase == Phase::Waking {
        sfx::play_at(sfx::MOSS_KNIGHT_ATTACK_03, at);
        pitched(sfx::MOSS_CHARGER_LEAFY_EXPLODE, 3686, 3686);
    } else if phase == (Phase::Attack1 { step: 0 }) {
        pitched(sfx::MOSS_KNIGHT_RUSTLE, 4506, 4506);
        sfx::play_at(sfx::MOSS_KNIGHT_ATTACK_04, at);
    } else if phase == (Phase::Attack1 { step: 1 }) {
        pitched(sfx::MOSS_KNIGHT_SWORD, 3891, 4301);
        sfx::play_at(sfx::MOSS_KNIGHT_ATTACK_01, at);
    } else if phase == (Phase::Attack2 { step: 0 }) {
        pitched(sfx::MOSS_KNIGHT_RUSTLE, 3482, 3482);
        sfx::play_at(sfx::MOSS_KNIGHT_ATTACK_02, at);
    } else if phase == (Phase::Attack2 { step: 1 }) {
        pitched(sfx::MOSS_KNIGHT_SWORD, 4710, 5120);
        sfx::play_at(sfx::MOSS_KNIGHT_ATTACK_04, at);
    } else if phase == (Phase::Evade { step: 0 }) {
        sfx::play_at(sfx::MOSS_KNIGHT_JUMP, at);
        sfx::play_any_at(&[sfx::MOSS_KNIGHT_ATTACK_05, sfx::MOSS_KNIGHT_ATTACK_06], at);
    } else if phase == (Phase::Evade { step: 2 }) {
        sfx::play_at(sfx::MOSS_KNIGHT_LAND, at);
    } else if phase == (Phase::Shoot { step: 0 }) {
        sfx::play_at(sfx::MOSS_KNIGHT_SPIT, at);
    }
}

/// His grass: shaken off as he stirs, thrown as he wakes, trailing in the slash's lunge and the evade, and always a little
/// falling once he stands.
fn grow_grass(k: &Knight, at: [i32; 2]) {
    let facing = -k.controller.facing();
    let phase = k.controller.phase();
    if phase == Phase::Sleep || phase == Phase::Dead {
        return;
    }
    if phase == Phase::Shake {
        crate::hit_fx::stream(&grains::KNIGHT_SHAKE, at, facing, 0);
        return;
    }
    if phase == Phase::Waking && k.controller.clip() == mk::Clip::Wake && k.controller.clip_tick() == 0 {
        crate::hit_fx::throw(&grains::KNIGHT_WAKE, at, facing, 0);
    }
    let moving = phase == Phase::Evade { step: 1 } || matches!(phase, Phase::Attack1 { step } if step > 0);
    crate::hit_fx::stream(if moving { &grains::KNIGHT_MOVE } else { &grains::KNIGHT_IDLE }, at, facing, 0);
}

/// `Start`: `BATTLE START` wakes B and `BG CLOSE` seals the room (and arms its battle camera lock).
fn start_lock(scene: usize, at: [i32; 2], k: &mut Knight) {
    k.arena = ARENA_FIGHTING;
    k.controller.wake();
    // BATTLE START changes phase outside the normal tick's voice dispatch.
    voice(k.controller.phase(), at);
    crate::battle_gates::close(scene);
}

/// A dead knight's arena: `Battle Enemies` reaches zero on its death, then the wait and BG OPEN.
#[inline(never)]
pub(super) fn dead_tick(scene: usize, k: &mut Knight) {
    if !k.reported {
        k.reported = true;
        if k.arena == ARENA_FIGHTING {
            k.arena = ARENA_ENDING;
            if k.role() == ROLE_AMBUSH {
                // `Complete` writes `Activated` before its delayed BG OPEN.
                crate::persist::set(crate::persist::Kind::BattleScene, scene, 0, 1);
                k.timer = AMBUSH_OPEN_TICKS;
            } else {
                k.timer = LOCK_END_TICKS;
            }
        }
    }
    if k.arena == ARENA_ENDING {
        k.timer -= 1;
        if k.timer == 0 {
            k.arena = ARENA_OPEN;
            if k.role() == ROLE_LOCK {
                crate::persist::set(crate::persist::Kind::BattleScene, scene, 0, 1);
            }
            crate::battle_gates::open(scene);
        }
    }
}

/// The box tk2d last wrote into his collider: the frame showing's, facing left.
fn frame_box(k: &Knight, spec: &ActorSpec) -> [i32; 4] {
    let b = bank(spec);
    match b.frame(k.controller.clip() as usize, k.controller.clip_tick()) {
        Some(sprite) if MK_SPRITE_BOX[sprite] != [0; 4] => MK_SPRITE_BOX[sprite],
        _ => spec.bounds,
    }
}

/// The nail's target this tick: his frame's box while his collider is on.
#[inline(never)]
pub(super) fn hurt_box(actor: &Actor, k: &Knight, spec: &ActorSpec) -> [i32; 4] {
    world(frame_box(k, spec), [actor.x, actor.y], k.controller.facing())
}

/// A dormant knight has only his Wake Box. Returning true skips the body's strike,
/// including while waking and when the arena has already removed this knight.
#[inline(never)]
pub(super) fn strike_asleep(actor: &mut Actor, attacks: &hk_sim::HeroAttacks, hero_x: i32) -> bool {
    let Runtime::MossKnight(mut k) = actor.runtime else { return false };
    if !(k.controller.dormant() || k.gone()) {
        return false;
    }
    strike_dormant(actor.scene, [actor.x, actor.y], &mut k, attacks, hero_x);
    actor.runtime = Runtime::MossKnight(k);
    true
}
fn strike_dormant(scene: usize, at: [i32; 2], k: &mut Knight, attacks: &hk_sim::HeroAttacks, hero_x: i32) {
    use hk_sim::hero_attack::{Class, Source};
    // Both Detect Hit variants check GetXDistance to the hero before Battle?.
    if k.gone || !k.controller.asleep() || (hero_x - at[0]).abs() > WAKE_DISTANCE {
        return;
    }
    // Spirit's damages_enemy template (resources.assets:20529) also sends TAKE DAMAGE
    // to the layer-11 trigger. It wakes the knight without damaging the dormant body.
    let target = world(MK_WAKE_BOX, at, k.controller.facing());
    if !attacks.iter().any(|hit| {
        (hit.class == Class::Slash || (hit.source == Source::Fireball && hit.damage > 0)) && hit.hits(target)
    }) {
        return;
    }
    if k.flags & FLAG_WAKE_BATTLE != 0 {
        if k.arena == ARENA_WAITING {
            start_lock(scene, at, k);
        }
    } else {
        k.struck = true;
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;
    use hk_sim::{hero_attack::Source, Cast, FireballParams, HeroAttacks, HeroHit, Player, ONE};

    use crate::NAIL_POLYGONS as POLYS;
    use crate::clash::overlaps as blade_clash;

    #[test]
    fn parry_uses_tink_shape_not_damage_or_bounding_box() {
        use hk_sim::hero_attack::Class;
        for side in [-1, 1] {
            let mut blade = MK_SLASH_HITBOX;
            for p in &mut blade {
                p[0] *= -side;
            }
            let check = |kind: usize, x: i32, y: i32, scale: i32| {
                let player = Player::spawn(side * x, y);
                let mut hit = HeroHit::placed(
                    Source::Nail, Class::Slash, POLYS[kind], crate::charms::NAIL_PIVOTS[kind],
                    scale, [player.x, player.y], -side,
                );
                hit.kind = kind as u16;
                (crate::world::polygons_overlap(&blade, hit.points()), blade_clash(&blade, &hit, &player, scale))
            };
            for kind in [0, 1] {
                assert_eq!(check(kind, 5 * ONE, 5 * ONE / 2, ONE), (false, true));
                assert_eq!(check(kind, 19 * ONE / 2, 0, ONE), (false, false));
                assert_eq!(check(kind, 19 * ONE / 2, 0, 5 * ONE / 4), (true, true));
            }
            assert_eq!(check(1, 15 * ONE / 2, -3 * ONE / 2, ONE), (true, false));
            assert_eq!(check(2, 19 * ONE / 4, -7 * ONE / 2, ONE), (true, true));
            assert_eq!(check(3, 19 * ONE / 4, 7 * ONE / 2, ONE), (true, true));
        }
    }

    #[test]
    fn parry_blades_before_they_hurt_without_awarding_a_body_hit() {
        use hk_sim::{Nail, NailResponse, Vitals};
        const SPEC: ActorSpec = ActorSpec {
            controller: ActorController::MossKnight { flags: 0, alert: [-6 * ONE, -ONE, 6 * ONE, ONE] },
            ..crate::SPEC
        };
        const ACTORS: [(hk_sim::ActorPlacement, &ActorSpec); 1] = [(crate::PLACEMENT, &SPEC)];
        let r = crate::world::Region { scene: 61, actors: &ACTORS, ..crate::region() };
        let bytes = crate::room();
        let room = hk_format::Room::parse(&bytes).unwrap();
        for side in [-1, 1] {
            for (armed, kind) in [(false, 0), (true, 0), (true, 1), (true, 2), (true, 3)] {
                let mut w = super::super::EnemyWorld::new();
                w.sync_region(&r);
                let mut seen = 0;
                let mut last = 0;
                for _ in 0..900 {
                    // A fresh damage receiver at sword reach on each tick isolates the blade's
                    // own retrigger suppression from the hero's 15-tick contact immunity.
                    let a = w.actors.iter().flatten().next().unwrap();
                    let mut p = Player::spawn(a.x + side * 19 * ONE / 4, a.y);
                    p.facing = -side;
                    let mut v = Vitals::new(crate::VITAL_PARAMS);
                    let mut response = NailResponse::new();
                    let mut n = Nail::new();
                    n.active = armed;
                    n.age = 2;
                    n.kind = kind;
                    let settings = crate::cheats::Settings::new();
                    let attacks = crate::slash(&n, POLYS, &p, settings);
                    let events = w.tick(&r, &room, &mut crate::world::State, &mut p, &mut v,
                        &attacks, &mut response, settings, [0, 0, -2496922], |_| {}, |_, _, _, _| None);
                    let a = w.actors.iter().flatten().next().unwrap();
                    let blade = a.moss_knight().unwrap().controller.hitbox();
                    assert_eq!((events.hits, v.soul, a.health.hp), (0, 0, 8));
                    if blade != 0 && last != blade {
                        seen |= blade;
                        assert_eq!(p.quake_invuln, if armed { 15 } else { 0 });
                        match (armed, kind) {
                            (true, 0 | 1) => assert_eq!((response.recoil_left, response.recoil_direction), (11, side)),
                            (true, 2) => assert_eq!(p.vy, crate::NAIL_RESPONSE_PARAMS.down_speed),
                            (true, 3) => assert_eq!(response.bounce_left, 15),
                            _ => assert_eq!(response, NailResponse::new()),
                        }
                        assert_eq!(v.health, crate::VITAL_PARAMS.max_health - u16::from(!armed));
                    } else {
                        assert_eq!(p.quake_invuln, 0);
                    }
                    last = blade;
                    if seen == 3 && blade == 0 { break; }
                }
                assert_eq!(seen, 3, "check both active blades");
            }
        }
    }

    // Vanilla Spirit parameters. Fly the actual projectile up to the first Wake Box contact.
    fn fire_at(scene: usize, k: &mut Knight, dx: i32) {
        let p = FireballParams {
            tap_ticks: 15, cost: 33, speed: 2621440, life_ticks: 27,
            damage: 15, magnitude: 98304, bounds: [-50538, -70792, 120586, 68444],
        };
        let at = [35 * ONE, 4 * ONE];
        let mut player = Player::spawn(at[0] + dx, at[1] - ONE);
        player.facing = -dx.signum();
        let mut cast = Cast::new();
        cast.has_fireball = true;
        let mut soul = 33;
        assert!(cast.quick(p, true, soul, &player, false));
        for _ in 0..40 {
            cast.tick(p, 6, 18, false, &mut soul, &player, false);
            let Some(bounds) = cast.ball_bounds(p) else { continue };
            let mut attacks = HeroAttacks::new();
            let hit = HeroHit::spell_box(Source::Fireball, bounds, p.damage, player.facing);
            attacks.push(hit);
            strike_dormant(scene, at, k, &attacks, player.x);
            if hit.hits(world(MK_WAKE_BOX, at, k.controller.facing())) {
                return;
            }
            assert!(k.controller.asleep() && !k.struck, "a miss must not wake the knight");
        }
        panic!("the projectile never reached the target");
    }

    #[test]
    fn spirit_can_wake_a_sleeping_knight_from_outside_the_proximity_box() {
        for side in [-1, 1] {
            let mut k = seat(61, side, FLAG_DORMANT | FLAG_WAKE_RANGE, 1);
            fire_at(61, &mut k, side * (8 * ONE + 1));
            assert!(!k.struck);
            fire_at(61, &mut k, side * 8 * ONE);
            assert!(k.struck);
            k.controller.tick(Senses { wake: k.struck, ..Senses::default() });
            assert_eq!(k.controller.phase(), Phase::Shake);
        }
    }

    #[test]
    fn wake_box_ignores_dream_and_empty_spirit_but_still_takes_the_nail() {
        use hk_sim::hero_attack::Class;
        let at = [32 * ONE, 4 * ONE];
        let mut k = seat(61, -1, FLAG_DORMANT | FLAG_WAKE_RANGE, 1);
        let mut attacks = HeroAttacks::new();
        let local = [[-ONE, -ONE], [ONE, -ONE], [0, 0]];
        attacks.push(HeroHit::spell_box(Source::Fireball, world(MK_WAKE_BOX, at, -1), 0, 1));
        attacks.push(HeroHit::polygon(Source::DreamNail, Class::Dream, &local, at, 1));
        strike_dormant(61, at, &mut k, &attacks, at[0] - ONE);
        assert!(!k.struck);
        let mut nail = HeroHit::polygon(Source::Nail, Class::Slash, &local, at, 1);
        nail.damage = 5;
        attacks.push(nail);
        strike_dormant(61, at, &mut k, &attacks, at[0] - ONE);
        assert!(k.struck);
    }

    #[test]
    fn lake_range_tests_its_own_sight_line_and_damage_wakes_from_outside() {
        let spec = ActorSpec {
            controller: ActorController::MossKnight { flags: FLAG_LAKESIDE, alert: [0; 4] },
            ..crate::SPEC
        };
        let placement = hk_sim::ActorPlacement {
            source_id: 3852, initial_direction: -1, x: 60 * ONE, y: 16 * ONE, ..crate::PLACEMENT
        };
        let witness = |blocked: bool, damaged: bool, x: i32| {
            let mut actor = Actor::new(76, &placement, &spec);
            if damaged { actor.health.hp -= 1; }
            let context = RunnerContext {
                camera: [0; 3], hero: [x, 16 * ONE],
                hero_body: [x - ONE / 2, 15 * ONE, x + ONE / 2, 17 * ONE],
                cage_children: 0, spell_cast: false,
            };
            let wall = |_| [58 * ONE, 15 * ONE, 58 * ONE, 18 * ONE];
            advance(&mut actor, &spec, usize::from(blocked), &wall, context, &mut |_| {});
            let Runtime::MossKnight(k) = actor.runtime else { unreachable!() };
            k.controller.phase()
        };
        assert_eq!(witness(false, false, 52 * ONE), Phase::Lake);
        assert_eq!(witness(true, false, 56 * ONE), Phase::Lake);
        assert_eq!(witness(false, false, 56 * ONE), Phase::LakeAlert);
        assert_eq!(witness(true, true, 52 * ONE), Phase::LakeAlert);
    }

    #[test]
    fn battle_trigger_warns_once_then_leaves_a_full_second_before_contact() {
        use crate::scene_sfx::RUSTLES;
        RUSTLES.with(|log| log.borrow_mut().clear());
        let flags = FLAG_DORMANT | FLAG_WAKE_BATTLE | (ROLE_LOCK << 4);
        let spec = ActorSpec {
            controller: ActorController::MossKnight { flags, alert: [0; 4] },
            ..crate::SPEC
        };
        let placement = hk_sim::ActorPlacement {
            source_id: 955, x: 2334373, y: 295639, ..crate::PLACEMENT
        };
        let mut actor = Actor::new(64, &placement, &spec);
        let context = RunnerContext {
            camera: [0; 3],
            hero: [47 * ONE, 4 * ONE],
            hero_body: [47 * ONE, 3 * ONE, 47 * ONE + ONE / 2, 4 * ONE],
            cage_children: 0,
            spell_cast: false,
        };
        for age in 0..=60 {
            advance(&mut actor, &spec, 0, &|_| unreachable!(), context, &mut |_| unreachable!());
            let Runtime::MossKnight(k) = actor.runtime else { unreachable!() };
            RUSTLES.with(|log| assert_eq!(&*log.borrow(), &[([placement.x, placement.y], 4096, 4096)]));
            assert_eq!(k.controller.dormant(), age < 60);
            assert_eq!(k.controller.clip_tick(), age % 60);
        }
    }

    #[test]
    fn spirit_starts_the_moss_knight_battle_once_and_only_within_eight_units() {
        crate::scene_sfx::RUSTLES.with(|log| log.borrow_mut().clear());
        crate::battle_gates::EVENTS.with(|log| log.borrow_mut().clear());
        let mut k = seat(64, -1, FLAG_DORMANT | FLAG_WAKE_BATTLE | (ROLE_LOCK << 4), 1);
        fire_at(64, &mut k, -8 * ONE - 1);
        assert_eq!(k.arena, ARENA_WAITING);
        fire_at(64, &mut k, -8 * ONE);
        assert_eq!(k.arena, ARENA_FIGHTING);
        assert_eq!(k.controller.phase(), Phase::Shake);
        let at = [35 * ONE, 4 * ONE];
        let mut attacks = HeroAttacks::new();
        attacks.push(HeroHit::spell_box(Source::Fireball, world(MK_WAKE_BOX, at, -1), 15, 1));
        strike_dormant(64, at, &mut k, &attacks, at[0] - ONE);
        crate::battle_gates::EVENTS.with(|log| assert_eq!(&*log.borrow(), &[("placement", 64), ("close", 64)]));
        crate::scene_sfx::RUSTLES.with(|log| assert_eq!(&*log.borrow(), &[(at, 4096, 4096)]));
    }
}

/// Both blades carry independent DamageHero and Spike Hit Effect triggers
/// (resources.assets:20550 on all ten children in level149 and level159).
/// Resolve the latter first so the former sees parry immunity this tick.
#[inline(never)]
pub(super) fn slash_hits(
    actor: &mut Actor,
    body: [i32; 4],
    slash: Option<&hk_sim::HeroHit>,
    player: &mut hk_sim::Player,
    cheats: crate::cheats::Settings,
) -> (bool, bool) {
    let Runtime::MossKnight(k) = &mut actor.runtime else { return (false, false) };
    let polygon: &[[i32; 2]] = match k.controller.hitbox() {
        1 => &MK_SLASH_HITBOX,
        2 => &MK_SLASH2_HITBOX,
        _ => return (false, false),
    };
    let facing = k.controller.facing();
    let mut points = [[0i32; 2]; 8];
    for (p, q) in points.iter_mut().zip(polygon.iter()) {
        *p = [actor.x - q[0] * facing, actor.y + q[1]];
    }
    super::blade_contact(
        &points[..polygon.len()], body, slash, player, crate::hero_params::get(cheats).slash_scale, &mut k.parried,
    )
}

/// The body, and the slash effect child over it while one plays.
#[inline(never)]
pub(super) fn draw(draws: &mut Draws, room: &Room, actor: &Actor, k: &Knight, spec: &ActorSpec, camera: (i32, i32)) {
    if k.gone || matches!(k.controller.phase(), Phase::Dead) {
        return;
    }
    let b = bank(spec);
    let facing = k.controller.facing();
    let at = (actor.x, actor.y);
    let flash = actor.health.flash;
    if let Some(sprite) = b.frame(k.controller.clip() as usize, k.controller.clip_tick()) {
        draw_bank_parts(draws, room, &b, sprite, at, facing, camera, flash);
    }
    if let Some((effect, tick)) = k.controller.effect() {
        if let Some(sprite) = b.frame(effect.bank_clip(), tick) {
            draw_bank_parts(draws, room, &b, sprite, at, facing, camera, 0);
        }
    }
}
/// One `Grass Ball` in flight (it spins; the sprite is round, so it is drawn upright).
#[inline(never)]
pub(super) fn draw_ball(draws: &mut Draws, room: &Room, spec_anchor: u16, at: (i32, i32), camera: (i32, i32)) {
    let b = bank_at(spec_anchor);
    if let Some(sprite) = b.frame(BALL_CLIP, 0) {
        draw_bank_parts(draws, room, &b, sprite, at, -1, camera, 0);
    }
}
