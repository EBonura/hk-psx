//! `FlingObjectsFromGlobalPool` as a request: the action draws its count and leaves the draws for each object to be replayed
//! here, in the original's order, by whoever spawns them (the actor's adapter).
//!
//! The original (Assembly-CSharp IL, `FlingObjectsFromGlobalPool.OnEnter`): the origin is `spawnPoint`'s position plus
//! `position` (or `position` alone, or zero); the count is `Random.Range(spawnMin, spawnMax + 1)`; then, for each object,
//! it spawns it there, moves it by `Random.Range(-originVariationX, originVariationX)` and the same in y, and gives its body
//! the velocity `speed * (cos angle, sin angle)` with `speed = Random.Range(speedMin, speedMax)` and
//! `angle = Random.Range(angleMin, angleMax)` degrees: four draws an object. The light handler (fsm3_object.rs) makes the
//! count draw, keeps the generator's state after it as `seed` and moves the tree's generator past the objects' draws, so
//! the actions after it draw what they would have in the original.
use psx_math::int32::mul_shr_i32;

/// Draws one flung object takes from the generator.
pub const DRAWS_PER_OBJECT: usize = 4;

/// One FlingObjectsFromGlobalPool request (Q16.16 units, degrees and units a second). `count` 0: none this step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fling {
    /// The object variable slot the action named (its `gameObject`): the cook says which pooled prefab a family's slot holds.
    pub object: u8,
    pub count: u8,
    pub origin: [i32; 2],
    pub speed: [i32; 2],
    pub angle: [i32; 2],
    pub variation: [i32; 2],
    /// The generator after the count draw.
    pub seed: u32,
    /// FlingObjectsFromGlobalPoolVel: `speed` is the x velocity's range and `angle` the y velocity's, and the body takes
    /// the two draws as its velocity (no heading).
    pub cartesian: bool,
}

/// Where a flung object starts and how fast it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flung {
    pub pos: [i32; 2],
    pub vel: [i32; 2],
}

/// `Random.Range(low, high)` over Q16.16 values from 24 bits of the generator (the light tier's rule).
pub fn range(rng: &mut u32, low: i32, high: i32) -> i32 {
    *rng = psx_fx::NrLcg::step(*rng);
    low + mul_shr_i32((*rng >> 8) as i32, high - low, 24)
}

impl Fling {
    /// Object `i` (of `count`).
    #[inline(never)]
    pub fn object(&self, i: usize) -> Flung {
        let mut rng = self.seed;
        for _ in 0..i * DRAWS_PER_OBJECT {
            rng = psx_fx::NrLcg::step(rng);
        }
        let x = self.origin[0] + range(&mut rng, -self.variation[0], self.variation[0]);
        let y = self.origin[1] + range(&mut rng, -self.variation[1], self.variation[1]);
        let speed = range(&mut rng, self.speed[0], self.speed[1]);
        let angle = range(&mut rng, self.angle[0], self.angle[1]);
        if self.cartesian {
            return Flung { pos: [x, y], vel: [speed, angle] };
        }
        // Degrees (Q16.16) to a Q0.12 turn: 360 << 16 is 4096 << 12 times 5760.
        let q12 = (angle.rem_euclid(360 << 16) / 5760) as u16;
        let vel = [
            mul_shr_i32(speed, psx_math::sincos::cos_q12(q12), 12),
            mul_shr_i32(speed, psx_math::sincos::sin_q12(q12), 12),
        ];
        Flung { pos: [x, y], vel }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ONE: i32 = 1 << 16;

    #[test]
    fn objects_replay_their_own_draws_in_order() {
        let f = Fling { object: 2, count: 3, origin: [10 * ONE, 4 * ONE], speed: [5 * ONE, 10 * ONE], angle: [0, 360 * ONE], variation: [ONE / 4, ONE / 4], seed: 99, cartesian: false };
        for i in 0..3 {
            let o = f.object(i);
            assert!((o.pos[0] - 10 * ONE).abs() <= ONE / 4 && (o.pos[1] - 4 * ONE).abs() <= ONE / 4, "{o:?}");
            let speed2 = (o.vel[0] as i64).pow(2) + (o.vel[1] as i64).pow(2);
            assert!(speed2 >= (5 * ONE as i64 - 64).pow(2) && speed2 <= (10 * ONE as i64 + 64).pow(2), "{o:?}");
        }
        // Object 1 starts where object 0's four draws left the generator.
        let mut rng = f.seed;
        for _ in 0..DRAWS_PER_OBJECT {
            rng = psx_fx::NrLcg::step(rng);
        }
        assert_eq!(f.object(1), Fling { seed: rng, ..f }.object(0));
    }

    #[test]
    fn a_cartesian_fling_reads_its_velocity_as_drawn() {
        // FlingObjectsFromGlobalPoolVel: the x range, then the y range, after the two origin draws.
        let f = Fling { object: 0, count: 1, origin: [ONE, 2 * ONE], speed: [3 * ONE; 2], angle: [-ONE, ONE], variation: [0, 0], seed: 5, cartesian: true };
        let o = f.object(0);
        assert_eq!(o.pos, [ONE, 2 * ONE]);
        assert_eq!(o.vel[0], 3 * ONE);
        let mut rng = f.seed;
        for _ in 0..4 {
            rng = psx_fx::NrLcg::step(rng);
        }
        assert_eq!(o.vel[1], -ONE + mul_shr_i32((rng >> 8) as i32, 2 * ONE, 24));
    }

    #[test]
    fn a_fixed_angle_and_speed_give_that_velocity() {
        let f = Fling { object: 0, count: 1, origin: [0, 0], speed: [5 * ONE; 2], angle: [90 * ONE; 2], variation: [0, 0], seed: 1, cartesian: false };
        let o = f.object(0);
        assert_eq!(o.pos, [0, 0]);
        assert!(o.vel[0].abs() < 64 && (o.vel[1] - 5 * ONE).abs() < 64, "{o:?}");
    }
}
