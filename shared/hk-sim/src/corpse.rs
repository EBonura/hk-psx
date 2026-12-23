//! Source corpse lifecycle using the port's bounded terrain solver.
//! Source Corpse retains its final sprite after Land/one-second Complete(false,
//! false). Steam/spatter and the full Box2D contact/friction solver are separate.
use crate::{Params, Player, ONE};
#[derive(Clone, Copy, Debug)]
pub struct CorpseSpec {
    pub air_clip: u16,
    pub land_clip: u16,
    pub bounds: [i32; 4],
    pub spawn_offset: [i32; 2],
    /// Source ObjectBounce factor in Q16; validated in [0, 1].
    pub bounce_factor: i32,
    /// Source EnemyDeathEffects.corpseFlingSpeed in Q16 (15 for the Crawler
    /// and Runner corpses, 20 for the Climber); the launch table is scaled.
    pub fling_speed: i32,
    /// Rigidbody2D gravityScale * 60 in Q16 (48 for the 0.8 Crawler/Runner/
    /// Climber corpses, 42 for the 0.7 Buzzer corpse).
    pub gravity: i32,
    /// Source Corpse.breaker: Land counts a bounce and smashes once the count
    /// reaches `smash_bounces` (0 smashes on the first landing). `Corpse.Smash`
    /// stops the body where it fell and plays `land_clip` for `remove_after_land`.
    pub breaker: bool,
    pub smash_bounces: u8,
    /// Ticks after landing until the corpse is removed (0 keeps it): the
    /// source Roller corpse rolls out, shrinks and destroys itself.
    pub remove_after_land: u16,
    /// Non-zero selects the corpse prefab without a Rigidbody2D: it never
    /// launches or falls, holds `air_clip` for this many ticks and then plays
    /// `land_clip` until `remove_after_land`. Zero keeps the flung body above.
    pub hold_ticks: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorpsePhase {
    Air,
    Land,
    Rest,
    Removed,
}
#[derive(Clone, Copy, Debug)]
pub struct Corpse {
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
    pub facing: i32,
    pub phase: CorpsePhase,
    pub animation_tick: u32,
    land_ticks: u16,
    grounded: bool,
    bounces: u8,
    rng: u32,
}
// Source up-hit angle is uniform75..105 degrees, speed15*1.3. Quantized to
// 31 original-range directions; this deterministic sequence is not Unity RNG.
const UP: [[i32; 2]; 31] = [
    [330758, 1234407],
    [309165, 1239991],
    [287477, 1245198],
    [265701, 1250026],
    [243845, 1254472],
    [221914, 1258537],
    [199916, 1262218],
    [177857, 1265515],
    [155743, 1268426],
    [133582, 1270951],
    [111381, 1273089],
    [89145, 1274839],
    [66883, 1276201],
    [44600, 1277174],
    [22303, 1277757],
    [0, 1277952],
    [-22303, 1277757],
    [-44600, 1277174],
    [-66883, 1276201],
    [-89145, 1274839],
    [-111381, 1273089],
    [-133582, 1270951],
    [-155743, 1268426],
    [-177857, 1265515],
    [-199916, 1262218],
    [-221914, 1258537],
    [-243845, 1254472],
    [-265701, 1250026],
    [-287477, 1245198],
    [-309165, 1239991],
    [-330758, 1234407],
];
impl Corpse {
    fn at(spec: CorpseSpec, x: i32, y: i32, facing: i32, seed: u32) -> Self {
        assert!(
            (0..=ONE).contains(&spec.bounce_factor),
            "invalid corpse bounce factor"
        );
        Self {
            x: x + spec.spawn_offset[0],
            y: y + spec.spawn_offset[1],
            vx: 0,
            vy: 0,
            facing,
            phase: CorpsePhase::Air,
            animation_tick: 0,
            land_ticks: 0,
            grounded: false,
            bounces: 0,
            rng: seed,
        }
    }

    /// A Rigidbody2D without an initial launch, such as Corpse Mender.
    /// Gravity, ObjectBounce and landing all still run on the first tick.
    pub fn drop_at(spec: CorpseSpec, x: i32, y: i32, facing: i32, seed: u32) -> Self {
        assert!(spec.fling_speed == 0 && spec.hold_ticks == 0 && spec.gravity > 0);
        Self::at(spec, x, y, facing, seed)
    }

    pub fn spawn(spec: CorpseSpec, x: i32, y: i32, kind: u16, facing: i32, seed: u32) -> Self {
        let mut corpse = Self::at(spec, x, y, facing, seed);
        if spec.hold_ticks != 0 {
            return corpse; // No Rigidbody2D on this prefab: nothing launches it.
        }
        assert!(
            (ONE..=64 * ONE).contains(&spec.fling_speed),
            "invalid corpse fling speed"
        );
        let v = match kind {
            2 => UP[(corpse.random() % 31) as usize],
            3 => [0, -15 * ONE],
            _ => [facing * 491520, 851338], // cos/sin60deg *15, rounded Q16.
        };
        // The table is authored for the common 15 units/s launch.
        let scale = |q: i32| crate::fixed::mul_div_i32(q, spec.fling_speed, 15 * ONE);
        corpse.vx = scale(v[0]);
        corpse.vy = scale(v[1]);
        corpse
    }
    /// After spawn only ObjectBounce consumes this stream. Compare before
    /// and after a step to distinguish a single impact from resting contact.
    pub fn bounce_stamp(&self) -> u32 { self.rng }
    fn random(&mut self) -> u32 {
        self.rng = psx_fx::NrLcg::step(self.rng);
        self.rng
    }
    pub fn clip(self, spec: CorpseSpec) -> u16 {
        if self.phase == CorpsePhase::Air {
            spec.air_clip
        } else {
            spec.land_clip
        }
    }
    pub fn visible(self) -> bool {
        self.phase != CorpsePhase::Removed
    }
    /// Source `Corpse Egg Sac` Control FSM without its physics: Spit plays the
    /// first clip and waits, Burst plays the second to completion and End
    /// deactivates the object. With no body there is no terrain to solve
    /// against, so the corpse rests on the spawn point for its whole life.
    fn hold(&mut self, spec: CorpseSpec) {
        self.animation_tick = self.animation_tick.saturating_add(1);
        if self.phase == CorpsePhase::Air {
            if self.animation_tick >= spec.hold_ticks as u32 {
                self.phase = CorpsePhase::Land;
                self.animation_tick = 0;
            }
        } else if spec.remove_after_land != 0
            && self.animation_tick >= spec.remove_after_land as u32
        {
            self.phase = CorpsePhase::Removed;
        }
    }
    /// Whether this corpse has not been stepped yet: a flung body still in the air on its first
    /// tick (a held prefab has no body and never needs pushing out).
    pub fn fresh(self, spec: CorpseSpec) -> bool {
        spec.hold_ticks == 0 && self.phase == CorpsePhase::Air && self.animation_tick == 0
    }
    /// The world box the body solver steps, as `[left, bottom, right, top]`.
    fn world_box(self, spec: CorpseSpec) -> [i32; 4] {
        let b = if self.facing < 0 {
            spec.bounds
        } else {
            [-spec.bounds[2], spec.bounds[1], -spec.bounds[0], spec.bounds[3]]
        };
        [self.x + b[0], self.y + b[1], self.x + b[2], self.y + b[3]]
    }
    /// Box2D's first contact step for a body created overlapping terrain: the corpse prefab is
    /// spawned at the enemy's origin, unrotated, and a Tiktik's origin is on the surface it
    /// climbs, so on a wall or a ceiling half the body is inside the rock. Unity pushes such a
    /// body out before it moves; the port's swept solver only stops a body that starts outside
    /// an edge, so it fell through and came to rest inside the terrain. Each pass moves the box
    /// out of the edge it overlaps least, to the side of `free` (the dead enemy's body centre,
    /// which stood in open air), until it overlaps none or four passes have run.
    pub fn depenetrate(
        &mut self,
        spec: CorpseSpec,
        free: [i32; 2],
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
    ) {
        for _ in 0..4 {
            let [left, bottom, right, top] = self.world_box(spec);
            let centre = left + (right - left) / 2;
            let mut best: Option<(i32, i32)> = None;
            for i in 0..count {
                let [x0, y0, x1, y1] = edge(i);
                let push = if x0 == x1 {
                    if y0 == y1 || x0 <= left || x0 >= right || top <= y0.min(y1) || bottom >= y0.max(y1) {
                        continue;
                    }
                    (if free[0] >= x0 { x0 - left } else { x0 - right }, 0)
                } else {
                    if centre < x0.min(x1) || centre > x0.max(x1) {
                        continue;
                    }
                    let h = if y0 == y1 {
                        y0
                    } else {
                        y0 + crate::fixed::mul_div_i32(centre - x0, y1 - y0, x1 - x0)
                    };
                    if h <= bottom || h >= top {
                        continue;
                    }
                    (0, if free[1] >= h { h - bottom } else { h - top })
                };
                let size = push.0.abs() + push.1.abs();
                if best.is_none_or(|b| size < b.0.abs() + b.1.abs()) {
                    best = Some(push);
                }
            }
            let Some((dx, dy)) = best else {
                return;
            };
            self.x += dx;
            self.y += dy;
        }
    }
    /// Terrain-apron residency is checked by the caller. No extra allocation,
    /// timer-based corpse deletion, contact damage, or Geo gameplay is added.
    pub fn tick(&mut self, spec: CorpseSpec, count: usize, edge: impl Fn(usize) -> [i32; 4]) {
        self.tick_with_threshold(spec, count, edge, ONE);
    }
    /// ObjectBounce.speedThreshold is one unit/s by default. The plant
    /// turret overrides it to 0.1, including its soft, audible rebounds.
    pub fn tick_with_threshold(
        &mut self,
        spec: CorpseSpec,
        count: usize,
        edge: impl Fn(usize) -> [i32; 4],
        threshold: i32,
    ) {
        if self.phase == CorpsePhase::Removed {
            return;
        }
        if spec.hold_ticks != 0 {
            return self.hold(spec);
        }
        self.animation_tick = self.animation_tick.saturating_add(1);
        if matches!(self.phase, CorpsePhase::Land | CorpsePhase::Rest) {
            self.land_ticks = self.land_ticks.saturating_add(1);
            if self.phase == CorpsePhase::Land && self.land_ticks >= 60 {
                self.phase = CorpsePhase::Rest;
            }
            if spec.remove_after_land != 0 && self.land_ticks >= spec.remove_after_land {
                self.phase = CorpsePhase::Removed;
                return;
            }
            if spec.breaker {
                return; // Smashed: it bursts where it lies.
            }
        }
        let b = if self.facing < 0 {
            spec.bounds
        } else {
            [
                -spec.bounds[2],
                spec.bounds[1],
                -spec.bounds[0],
                spec.bounds[3],
            ]
        };
        let offset = b[0] + (b[2] - b[0]) / 2;
        let mut body = Player::spawn(self.x + offset, self.y);
        body.vy = self.vy;
        body.grounded = self.grounded;
        let params = Params {
            speed: self.vx.abs(),
            gravity: spec.gravity,
            fall: 100 * ONE,
            half_width: (b[2] - b[0]) / 2,
            bottom: b[1],
            top: b[3],
            ..Params::ZERO
        };
        let old_x = body.x;
        let old_vy = self.vy;
        body.step(params, self.vx.signum(), false, count, edge);
        let hit_wall = body.x != old_x + self.vx / 60;
        let hit_floor = body.grounded && old_vy < 0;
        let hit_ceiling = !body.grounded && old_vy > 0 && body.vy == 0;
        self.x = body.x - offset;
        self.y = body.y;
        self.vy = body.vy;
        self.grounded = body.grounded;
        if hit_floor && self.phase == CorpsePhase::Air {
            if spec.breaker {
                self.bounces = self.bounces.saturating_add(1);
                if self.bounces >= spec.smash_bounces {
                    self.phase = if spec.remove_after_land == 0 {
                        CorpsePhase::Removed
                    } else {
                        CorpsePhase::Land
                    };
                    self.animation_tick = 0;
                    self.land_ticks = 0;
                    return;
                }
                // Still airborne after the bounce below.
            } else {
                self.phase = CorpsePhase::Land;
                self.animation_tick = 0;
                self.land_ticks = 0;
            }
        }
        // ObjectBounce reflects contact velocity, source factor * Random(0.8,1.2).
        // Axis contacts reuse the proven body solver. Slope response/friction is
        // a bounded approximation to Unity's full contact manifold.
        let speed2 = crate::fixed::sum_sq(self.vx, old_vy);
        if (hit_floor || hit_wall || hit_ceiling) && speed2 > crate::fixed::square(threshold) {
            assert!(
                (0..=ONE).contains(&spec.bounce_factor),
                "invalid corpse bounce factor"
            );
            // Rounded Q16 endpoints preserve the existing Crawler's exact
            // [15729,23593] distribution and RNG sequence at factor19661.
            let low = (spec.bounce_factor * 4 + 2) / 5;
            let high = (spec.bounce_factor * 6 + 2) / 5;
            let factor = low + (self.random() % (high - low + 1) as u32) as i32;
            self.vx = psx_math::int32::mul_shr_i32(self.vx, factor, 16);
            self.vy = psx_math::int32::mul_shr_i32(old_vy, factor, 16);
            if hit_wall {
                self.vx = -self.vx;
            }
            if hit_floor || hit_ceiling {
                self.vy = -self.vy;
                self.grounded = false;
            }
        } else if body.grounded {
            // Source corpse PhysicsMaterial2D 'Geo Small' friction0.2. Coulomb
            // step uses that coefficient; arbitrary terrain material mixing is
            // not represented by the cooked edge format.
            // friction .2 * g / 60. The quotient fits i32 (so matches the i64
            // form) for |gravity| below 2^31 * 60 / 13107, about 150 units/s^2
            // in Q16; cooked corpses use 42 and 48.
            self.vx = self.vx.signum()
                * (self.vx.abs() - (crate::fixed::mul_div_i32(spec.gravity, 13107, 60) >> 16))
                    .max(0);
        }
        // Source Corpse.Update only destroys an airborne corpse below y=-10.
        if self.phase == CorpsePhase::Air && self.y < -10 * ONE {
            self.phase = CorpsePhase::Removed;
        }
    }
}
