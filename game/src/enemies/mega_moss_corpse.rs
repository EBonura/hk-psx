//! The Massive Moss Charger's corpse and its Nibblers, once `mega_moss_charger::died` has started it. The room module of
//! the same name (host/code_modules.py) holds this: the boss's own has no space left in Fungus1_29's pool, and a module
//! never calls another, so what both need is inlined into each.
use super::{grains, mega_moss_charger::body_step, Actor, RunnerContext, Runtime, ONE};
use hk_sim::mega_moss_charger::CorpseCue;
use hk_sim::mega_moss_corpse::{Bite, Nibbler, NIBBLERS as NIBBLERS_AT};

/// The corpse's Nibblers. They outlive its runtime's use for them only until the boss is seated again.
static mut NIBBLERS: [Nibbler; 4] = [Nibbler::GONE; 4];
#[inline(always)]
pub(super) fn nibblers() -> &'static mut [Nibbler; 4] {
    // SAFETY: single-threaded; only the corpse's tick and the boss's draw and seat take it, none while another holds it.
    unsafe { &mut *(&raw mut NIBBLERS) }
}

/// One copy of the terrain ray for the module: the room's code pool has little left.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn ray(a: [i32; 2], b: [i32; 2], count: usize, edge: &impl Fn(usize) -> [i32; 4]) -> bool {
    super::segment_hits_terrain(a, b, count, edge)
}

/// `body_step` for both of this module's bodies.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn fall(
    at: [i32; 2],
    b: [i32; 4],
    v: [i32; 2],
    gravity: i32,
    count: usize,
    edge: &impl Fn(usize) -> [i32; 4],
) -> ([i32; 2], i32, bool, bool) {
    body_step(at, b, v, gravity, count, edge)
}

/// The corpse, then its Nibblers.
#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
pub(super) fn dead_tick(actor: &mut Actor, count: usize, edge: &impl Fn(usize) -> [i32; 4], context: RunnerContext) {
    use crate::{boss_fx, camera, hit_fx, scene_sfx as sfx};
    let Runtime::MegaMossCharger(mut m) = actor.runtime else { return };
    if m.gone {
        return;
    }
    m.tick = m.tick.wrapping_add(1);
    if m.controller.shown() {
        let ([x, y], vy, _, grounded) =
            fall([actor.x, actor.y], m.controller.corpse_box(), [0, actor.vy], 60 * ONE, count, edge);
        [actor.x, actor.y] = [x, y];
        actor.vy = vy;
        actor.grounded = grounded;
        let cue = m.controller.corpse_tick(grounded);
        let stage = m.controller.corpse_stage();
        if cue == CorpseCue::Land {
            m.tick = 0;
        } else if cue == CorpseCue::Steam {
            sfx::play(sfx::BOSS_GUSHING);
            camera::request(camera::Shake::Big);
        } else if cue == CorpseCue::Blow {
            sfx::play(sfx::BOSS_EXPLODE);
            camera::request(camera::Shake::Big);
            boss_fx::request(boss_fx::BURST, x, y, actor.scene);
            hit_fx::throw(&grains::MEGA_EXPLODE, [x, y], m.controller.dir(), 0);
            let mut rng = m.tick ^ x as u32;
            for (n, from) in nibblers().iter_mut().zip(NIBBLERS_AT) {
                *n = Nibbler::throw([x + from[0] * m.controller.dir(), y + from[1]], &mut rng);
                hit_fx::throw(&grains::NIBBLER_EXPLODE, n.at, 1, 0);
            }
        }
        if stage == 2 || stage == 3 {
            // `Blow` ends the rumble; the blood is `Steam`'s, its smoke half a second of `Ready`'s too.
            camera::rumble_medium();
            if (stage == 2 || m.controller.corpse_left() > 30) && m.tick % 12 == 0 {
                boss_fx::request(boss_fx::BLEED, x, y, actor.scene);
            }
        }
        unsafe { super::mega_moss_charger::HK_MEGA_PHASE = 15 + u32::from(stage) }
    } else {
        for n in nibblers() {
            nibble(n, m.tick % 6 != 5, count, edge, context.hero[0]);
        }
    }
    actor.runtime = Runtime::MegaMossCharger(m);
}

#[inline(never)]
#[cfg_attr(not(test), optimize(size))]
fn nibble(n: &mut Nibbler, fixed: bool, count: usize, edge: &impl Fn(usize) -> [i32; 4], hero_x: i32) {
    use hk_sim::moss_charger as mc;
    if n.phase() == Bite::Gone {
        return;
    }
    let (mut wall, mut ground) = (false, true);
    if n.phase() == Bite::Run {
        let ([x, y], dir) = (n.at, n.dir());
        let ahead = x + dir * mc::RUN_GROUND_ORIGIN[0];
        wall = ray([x, y], [x + dir * mc::RUN_FORWARD_LENGTH, y], count, edge);
        ground = ray([ahead, y], [ahead, y - mc::RUN_GROUND_LENGTH], count, edge);
    }
    if n.tick(hero_x, wall, ground, fixed) {
        crate::scene_sfx::play_at(crate::scene_sfx::GRUB_BURROW, n.at);
    }
    if n.phase() == Bite::Dig {
        crate::hit_fx::stream(&grains::CHARGER_DIG, n.at, n.dir(), 0);
    }
    if let Some(b) = n.body() {
        let (at, vy, wall, grounded) = fall(n.at, b, n.velocity, mc::AIR_GRAVITY_SCALE_Q16 * 60, count, edge);
        n.moved(at, vy, wall, grounded);
    } else {
        n.at[0] += n.velocity[0] / 60;
    }
}
