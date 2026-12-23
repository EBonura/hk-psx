//! Fungus1_29's Massive Moss Charger in the guest: `hk_sim::mega_moss_charger` on its body, drawn from
//! the boss bank host/mega_moss_charger.py cooks into the scene.
//!
//! - `DeactivateIfPlayerdataTrue(megaMossChargerDefeated)`: once it is beaten it is never seated.
//! - `Init` reads `megaMossChargerEncountered`: a later visit finds it hidden, with no intro.
//! - `Roar` locks the Knight's input (`Roar Lock`) for its two seconds.
//! - The death writes `megaMossChargerDefeated` (its corpse's `Save`); the Geo, the journal entry and the
//!   death effects are the common enemy death's.
//! - `Corpse Mega Moss Charger` takes its place, falls, lies half a second, bleeds for three and blows a second
//!   later, letting out its four `Nibblers`, which run from the Knight and dig themselves in.
//!
//! Everything here is the `moss_charger` room module's (host/code_modules.py): the resident side asks
//! whether the module is in, then calls these.
use super::{
    draw_bank_parts, grains, overlap, Actor, ActorSpec, Draws, Params, Player, RunnerContext, Runtime,
    NO_FRAME_BOX, ONE,
};
use hk_format::Room;
use hk_sim::mega_moss_charger::{self as mm, MegaMossCharger, Phase};
use hk_sim::mega_moss_corpse::{Bite, Nibbler};
use super::mega_moss_corpse::nibblers;

#[cfg(not(test))]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/mega_moss_charger_art.rs"));

#[derive(Clone, Copy)]
pub(crate) struct Mega {
    pub(super) controller: MegaMossCharger,
    /// Ticks since the clip showing started.
    pub(super) tick: u32,
    /// The last body step was stopped along x by terrain (`Collision2dEventLayer`, read next frame).
    blocked: bool,
    /// Beaten on an earlier visit: never seated (`DeactivateIfPlayerdataTrue`).
    pub(super) gone: bool,
}
impl Mega {
    pub(super) fn invincible(&self) -> bool {
        self.gone || self.controller.invincible()
    }
}

fn bank(spec: &ActorSpec) -> crate::boss_art::Bank {
    #[cfg(not(test))]
    {
        crate::boss_art::Bank {
            anchor: spec.turn_clip,
            sprites: &MEGA_ART_SPRITES,
            clips: &MEGA_ART_CLIPS,
            sequence: &MEGA_ART_SEQUENCE,
        }
    }
    /// The host tests have no cooked data: their fixture stands in (shared/hk-sim/tests/enemy_runtime.rs).
    #[cfg(test)]
    {
        let _ = spec;
        crate::mega_moss_charger_art::BANK
    }
}

#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn seat(start: [i32; 2], seed: u32) -> Mega {
    let gone = crate::persist::player(crate::player_data::MEGA_MOSS_CHARGER_DEFEATED as u32);
    let encountered = crate::persist::player(crate::player_data::MEGA_MOSS_CHARGER_ENCOUNTERED as u32);
    for n in nibblers() {
        *n = Nibbler::GONE;
    }
    unsafe { HK_MEGA_PHASE = if gone { phase_number(Phase::Dead) } else { 0 } }
    Mega { controller: MegaMossCharger::new(start, encountered, seed), tick: 0, blocked: false, gone }
}

/// `Terrain Checker` against terrain: three rays across its box (top, middle, bottom), from the edge
/// nearer the body to the far one.
fn checker_in_terrain(actor: &Actor, m: &Mega, count: usize, edge: &impl Fn(usize) -> [i32; 4]) -> bool {
    let b = m.controller.terrain_checker();
    let (near, far) = if m.controller.dir() > 0 { (b[0], b[2]) } else { (b[2], b[0]) };
    [b[1], (b[1] + b[3]) / 2, b[3]].iter().any(|&y| {
        super::segment_hits_terrain([actor.x + near, actor.y + y], [actor.x + far, actor.y + y], count, edge)
    })
}

/// One tick of the boss: its controller, then the body at the velocity it set.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn advance(
    actor: &mut Actor,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
    context: RunnerContext,
) {
    let Runtime::MegaMossCharger(mut m) = actor.runtime else { return };
    if m.gone {
        return;
    }
    let pos = [actor.x, actor.y];
    let mut senses = mm::Senses {
        hero_x: context.hero[0],
        blocked: m.blocked,
        checker_in_terrain: checker_in_terrain(actor, &m, count, edge),
        y: actor.y,
        ..mm::Senses::default()
    };
    if m.controller.needs_wake_range() {
        let w = mm::WAKE_RANGE;
        senses.in_wake_range = overlap([pos[0] + w[0], pos[1] + w[1], pos[0] + w[2], pos[1] + w[3]], context.hero_body);
    }
    if m.controller.needs_attack_range() {
        let (s, r) = (m.controller.start(), mm::ATTACK_RANGE);
        senses.in_attack_range = overlap([s[0] + r[0], s[1] + r[1], s[0] + r[2], s[1] + r[3]], context.hero_body);
    }
    // `In Air` ends at the start height; a floor met first ends it too (see the recognizer's limitations).
    if m.controller.phase() == Phase::InAir && actor.grounded && m.controller.velocity()[1] <= 0 {
        senses.y = senses.y.min(m.controller.start()[1]);
    }
    let encountered = crate::persist::player(crate::player_data::MEGA_MOSS_CHARGER_ENCOUNTERED as u32);
    let before = m.controller.phase();
    let step = m.controller.tick(senses, encountered);
    if let Some(p) = step.teleport {
        if p[0] != i32::MIN {
            actor.x = p[0];
        }
        actor.y = p[1];
        actor.vy = 0;
        actor.grounded = false;
    }
    if step.encountered {
        crate::persist::set_player(crate::player_data::MEGA_MOSS_CHARGER_ENCOUNTERED as u32);
    }
    if let Some(on) = step.roar_lock {
        unsafe { super::ROAR_LOCK = on }
        // `Title?` (the tick `Roar` starts; `GGCheckIfBossScene` is false off Godhome): `Area Event` MEGA_MOSS.
        if on {
            crate::title_card::show_boss(crate::title_card::MEGA_MOSS, 0);
        }
    }
    if step.shake {
        crate::camera::request(crate::camera::Shake::Average);
    }
    m.tick = if step.play.is_some() { 0 } else { m.tick.saturating_add(1) };
    actor.walk.direction = m.controller.dir();
    unsafe { HK_MEGA_PHASE = phase_number(m.controller.phase()) }
    present(&m, before, [actor.x, actor.y]);
    step_body(actor, &mut m, count, edge);
    actor.runtime = Runtime::MegaMossCharger(m);
}

/// The sounds and the grass of the state it is in or has just entered (`Mossy Control`, level156).
#[inline(never)]
fn present(m: &Mega, before: Phase, at: [i32; 2]) {
    use crate::{hit_fx, scene_sfx as sfx};
    let (phase, dir) = (m.controller.phase(), m.controller.dir());
    let entered = phase != before;
    // Compares, not a `match`: a jump table cannot sit in a module (host/code_modules.py rule 2).
    if phase == Phase::Shake {
        sfx::loop_near(sfx::MOSS_KNIGHT_RUSTLE, at, 4096, 4096);
        hit_fx::stream(&grains::MEGA_SHAKE, at, dir, 0);
        // CameraShake's `RumblingSmall`, as the bosses' corpses keep theirs going.
        crate::camera::rumble_small();
    } else if phase == Phase::Roar {
        if entered {
            // `mawlek_scream` at a pitch of 1.25 over its own emerge.
            sfx::play_at_pitch(sfx::MAWLEK_SCREAM, at, 5120, 5120);
            sfx::play_at(sfx::MOSS_CHARGER_EMERGE, at);
        }
        hit_fx::stream(&grains::MEGA_ROAR, at, dir, 0);
        // Its `Roar Point`, level156:583.
        hit_fx::roar([at[0] + dir * 229_376, at[1] - 107_479], None);
    } else if phase == Phase::Emerge || phase == Phase::LeapAntic {
        if entered {
            sfx::play_at(sfx::MOSS_CHARGER_EMERGE, at);
            hit_fx::throw(&grains::MEGA_BURST, at, dir, 0);
        }
    } else if phase == Phase::Charge {
        sfx::loop_near(sfx::MOSS_CHARGER_CHARGING, at, 4096, 4096);
        hit_fx::stream(&grains::MEGA_CHARGE, at, dir, 0);
    } else if phase == Phase::Submerge(0) {
        if entered {
            if before == Phase::InAir {
                // `Land`.
                sfx::play_at_pitch(sfx::MIMIC_SPIDER_LAND, at, 3482, 3482);
            }
            sfx::play_at(sfx::MOSS_CHARGER_RETURN, at);
        }
    } else if phase == Phase::Submerge(2) || phase == Phase::Submerge(3) {
        hit_fx::stream(&grains::MEGA_SUBMERGE, at, dir, 0);
    } else if phase == Phase::Hidden || phase == Phase::EmergePause {
        hit_fx::stream(&grains::MEGA_RANGE, at, dir, 0);
    }
}

/// The body against terrain: the union of the colliders on, or the body polygon's box while none is
/// (a hidden boss does not move).
fn step_body(actor: &mut Actor, m: &mut Mega, count: usize, edge: &impl Fn(usize) -> [i32; 4]) {
    let v = m.controller.velocity();
    m.blocked = false;
    if v == [0, 0] && m.controller.gravity_scale() == 0 {
        return;
    }
    let b = m.controller.hurt_box().unwrap_or(mm::CHARGE_HIT);
    let gravity = psx_math::Wide::mul(m.controller.gravity_scale(), 60 * ONE).shr_i32(16);
    let (at, vy, wall, grounded) = body_step([actor.x, actor.y], b, v, gravity, count, edge);
    [actor.x, actor.y] = at;
    actor.vy = vy;
    actor.grounded = grounded;
    m.blocked = wall;
    // A blocking contact zeroes the normal velocity (Box2D, no friction).
    m.controller.moved([if wall { 0 } else { v[0] }, vy]);
}

/// A box `b` round `at` moving at `v` against terrain: where it comes to, its vertical speed, whether a wall
/// stopped it and whether it stands.
#[inline(always)]
pub(super) fn body_step(
    at: [i32; 2],
    b: [i32; 4],
    v: [i32; 2],
    gravity: i32,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> ([i32; 2], i32, bool, bool) {
    let offset = b[0] + (b[2] - b[0]) / 2;
    let p = Params {
        speed: v[0].abs(),
        gravity,
        fall: 100 * ONE,
        half_width: (b[2] - b[0]) / 2,
        bottom: b[1],
        top: b[3],
        ..Params::ZERO
    };
    let mut body = Player::spawn(at[0] + offset, at[1]);
    body.vy = v[1];
    let before = body.x;
    body.step(p, v[0].signum(), false, count, edge);
    ([body.x - offset, body.y], body.vy, v[0] != 0 && body.x - before != v[0] / 60, body.grounded)
}

/// The colliders on, mirrored to the facing, relative to it: the nail's target and its DamageHero.
#[inline(never)]
pub(super) fn frame_box(m: &Mega) -> [i32; 4] {
    if m.gone {
        return NO_FRAME_BOX;
    }
    m.controller.hurt_box().unwrap_or(NO_FRAME_BOX)
}

/// `Recoil.RecoilByDirection`'s HIT RIGHT / HIT LEFT for a hit that did not kill.
#[inline(never)]
pub(super) fn struck(actor: &mut Actor, cardinal: u8) {
    let Runtime::MegaMossCharger(mut m) = actor.runtime else { return };
    let step = m.controller.struck(cardinal);
    if step.play.is_some() {
        m.tick = 0;
    }
    actor.runtime = Runtime::MegaMossCharger(m);
}

/// The death: `ZERO HP` stops the FSM, and `megaMossChargerDefeated` is written (the corpse's `Save`). The corpse
/// starts half a unit up, turned to a Knight who struck from the side (`turned`).
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn died(actor: &mut Actor, turned: Option<i32>) {
    let Runtime::MegaMossCharger(mut m) = actor.runtime else { return };
    m.controller.die(turned);
    m.tick = 0;
    actor.y += mm::CORPSE_LIFT;
    actor.vy = 0;
    actor.grounded = false;
    unsafe {
        super::ROAR_LOCK = false;
        HK_MEGA_PHASE = phase_number(m.controller.phase());
        HK_MEGA_DEFEATED = 1;
    }
    crate::persist::set_player(crate::player_data::MEGA_MOSS_CHARGER_DEFEATED as u32);
    actor.runtime = Runtime::MegaMossCharger(m);
}

#[inline(never)]
pub(super) fn draw(draws: &mut Draws, room: &Room, actor: &Actor, m: &Mega, spec: &ActorSpec, camera: (i32, i32)) {
    if m.gone {
        return;
    }
    let b = bank(spec);
    // The art faces right as authored (scale x +1 charges right); the bank draws -1 unmirrored.
    let mut put = |clip: mm::Clip, tick, at, dir: i32, flash| {
        if let Some(sprite) = b.frame(clip as usize, tick) {
            draw_bank_parts(draws, room, &b, sprite, at, -dir, camera, flash);
        }
    };
    if m.controller.shown() {
        let flash = if actor.health.dead { 0 } else { actor.health.flash };
        put(m.controller.clip(), m.tick, (actor.x, actor.y), m.controller.dir(), flash);
    } else if actor.health.dead {
        for n in nibblers().iter().filter(|n| n.phase() != Bite::Gone) {
            let (clip, tick) = n.clip();
            put(clip, tick, (n.at[0], n.at[1]), n.dir(), 0);
        }
    }
}

fn phase_number(phase: Phase) -> u32 {
    match phase {
        Phase::StartPause => 0,
        Phase::Sleep => 1,
        Phase::Shake => 2,
        Phase::Roar => 3,
        Phase::Submerge(_) => 4,
        Phase::SubmergeCd => 5,
        Phase::Hidden => 6,
        Phase::EmergePause => 7,
        Phase::Flip(_) => 8,
        Phase::Emerge => 9,
        Phase::Charge => 10,
        Phase::HitPush => 11,
        Phase::LeapAntic => 12,
        Phase::LeapLaunch => 13,
        Phase::InAir => 14,
        Phase::Corpse(n) => 15 + n as u32,
        Phase::Dead => 19,
    }
}

/// Route telemetry: the boss's phase (0 Start Pause, 1 Sleep, 2 Shake, 3 Roar, 4 Submerge, 5 Submerge CD,
/// 6 Hidden, 7 Emerge Pause, 8 Flip, 9 Emerge, 10 Charge, 11 Hit push, 12 Leap Antic, 13 Leap Launch,
/// 14 In Air, 15 to 18 its corpse's In Air, Land, Steam and Ready, 19 gone) and its defeat written.
#[no_mangle]
pub static mut HK_MEGA_PHASE: u32 = 0;
#[no_mangle]
pub static mut HK_MEGA_DEFEATED: u32 = 0;
