//! The hot spring of Crossroads_30 (`Spa Region`): health and SOUL for a Knight who stands in it.
//!
//! The clock and the amounts are hk_sim::hot_spring; this finds the Knight in the water and shows what it
//! reports. The room has drips, so the code rides their module (host/code_modules.py) and the box and the
//! water line come with their table (host/hk-cook/src/props.rs). Its effects are host/hk-cook
//! break_effects/fx.rs `collect_hot_spring`.
use crate::drip::{SPRING_BOX, SPRING_LINE, SPRING_SCENE};
use hk_sim::hot_spring::{HotSpring, HEALED, HEALING, SPLASH_IN, SPLASH_OUT};

const FX_SPRING_IN: usize = 0xD067;
const FX_SPRING_OUT: usize = 0xD068;
const FX_SPRING_RIPPLE: usize = 0xD064;
const FX_SPRING_GLOW: usize = 0xD065;
const FX_SPRING_HEAL: usize = 0xD06B;
const FX_SPRING_BIG: usize = 0xD06C;
/// `Ripple` stands 0.31 above the region, which is here.
const RIPPLE_LINE: i32 = 258_212;

static mut NOW: HotSpring = HotSpring::NEW;
/// Ticks in the water, for what is raised over and over.
static mut CLOCK: u8 = 0;

/// One simulation tick, before the Knight moves.
#[inline(always)]
pub fn tick(scene: usize, game: &mut crate::frame::Game) {
    if scene == SPRING_SCENE && crate::drip::here() {
        tick_here(game)
    } else {
        unsafe { NOW = HotSpring::NEW }
    }
}

#[inline(never)]
fn tick_here(game: &mut crate::frame::Game) {
    let hero = crate::hero_params::get(game.settings.cheats);
    let (x, y) = (game.player.x, game.player.y);
    let p = crate::PARAMS;
    let inside = !game.vitals.dead
        && x + p.half_width > SPRING_BOX[0]
        && x - p.half_width < SPRING_BOX[2]
        && y + p.top > SPRING_BOX[1]
        && y + p.bottom < SPRING_BOX[3];
    let cue = unsafe { (*(&raw mut NOW)).step(inside, &mut game.vitals, hero.vitals, hero.reserve) };
    let at = [x, SPRING_LINE];
    if cue & (SPLASH_IN | SPLASH_OUT) != 0 {
        // Pitch 0.8 to 0.95 going in, 1 to 1.15 coming out.
        let (owner, low) = if cue & SPLASH_IN != 0 { (FX_SPRING_IN, 3277) } else { (FX_SPRING_OUT, 4096) };
        crate::fx::raise(SPRING_SCENE, owner, at);
        crate::scene_sfx::play_at_pitch(crate::scene_sfx::WATER_SPLASH, at, low, low + 614);
    }
    let clock = unsafe {
        CLOCK = if inside && cue & SPLASH_IN == 0 { (CLOCK + 1) % 6 } else { 0 };
        CLOCK
    };
    if inside && clock % 3 == 0 {
        crate::fx::raise(SPRING_SCENE, FX_SPRING_RIPPLE, [x, RIPPLE_LINE]);
        if clock == 0 {
            crate::fx::raise(SPRING_SCENE, FX_SPRING_GLOW, [x, y]);
        }
    }
    // `Big Splash?`: a dive, or a fall long enough to land hard.
    if cue & SPLASH_IN != 0
        && (matches!(game.player.spell, hk_sim::HeroSpell::QuakeDown)
            || game.player.fall_ticks >= crate::hard_landing::RULE.fall_ticks)
    {
        crate::camera::request(crate::camera::Shake::Kill);
        crate::fx::raise(SPRING_SCENE, FX_SPRING_BIG, at);
    }
    if cue & HEALED != 0 {
        crate::fx::raise(SPRING_SCENE, FX_SPRING_HEAL, [x, y]);
    }
    if cue & HEALING != 0 {
        crate::scene_sfx::loop_near(crate::scene_sfx::SPA_HEAL, at, 4096, 4096);
    }
}
