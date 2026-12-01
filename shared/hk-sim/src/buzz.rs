//! Shared PlayMaker flyer actions: IdleBuzz roaming (Vengefly Idle, Aspid Idle)
//! and DistanceFly (Aspid). One call is one source 50 Hz fixed step; the
//! per-step constants stay as authored. Evidence: .hkpsx/vengefly/actions.il,
//! .hkpsx/aspid/source.il.
use crate::ONE;

/// IdleBuzz(waitMin .75, waitMax 1, speedMax 1.75, accelerationMax 15, roamingRange 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleBuzz {
    pub start: [i32; 2],
    /// Per fixed step, Q16 units/s (already divided by 2000).
    accel: [i32; 2],
    /// waitTime in Q16 seconds.
    wait: i32,
}
pub const IDLE_SPEED_MAX: i32 = 114688; // 1.75
pub const IDLE_ACCELERATION_MAX: i32 = 15 * ONE;
pub const ROAMING_RANGE: i32 = ONE;
pub const WAIT_MIN: i32 = 49152; // .75 s
pub const WAIT_MAX: i32 = ONE;
impl IdleBuzz {
    pub const fn new(start: [i32; 2]) -> Self {
        Self {
            start,
            accel: [0; 2],
            wait: 0,
        }
    }
    /// OnEnter re-samples the roaming origin from the current position.
    pub fn enter(&mut self, position: [i32; 2]) {
        self.start = position;
    }
    /// DoBuzz: `range(low, high)` is the caller's Random.Range over Q16.
    pub fn step(
        &mut self,
        position: [i32; 2],
        velocity: &mut [i32; 2],
        range: &mut impl FnMut(i32, i32) -> i32,
    ) {
        self.step_with(
            position,
            velocity,
            IDLE_SPEED_MAX,
            IDLE_ACCELERATION_MAX,
            range,
        );
    }
    /// DoBuzz with a placement's own speedMax and accelerationMax (the
    /// Mosquito's are 3 and 19).
    pub fn step_with(
        &mut self,
        position: [i32; 2],
        velocity: &mut [i32; 2],
        speed_max: i32,
        acceleration_max: i32,
        range: &mut impl FnMut(i32, i32) -> i32,
    ) {
        let buzz = BuzzRange {
            speed_max,
            acceleration: [0, acceleration_max],
            roaming: [ROAMING_RANGE; 2],
            wait: [WAIT_MIN, WAIT_MAX],
        };
        self.step_range(position, velocity, &buzz, range);
    }
    /// The DoBuzz shape with every argument the caller's: `KnightHatchling.DoBuzz(waitMin, waitMax, speedMax,
    /// accelerationMin, accelerationMax, roamingRange)` (Assembly-CSharp IL). Below the roaming box an axis draws its
    /// acceleration from `min..max`, above it from `-max..min`, inside from `-max..max`; the IdleBuzz action is this
    /// with a minimum of 0 and a square box of `ROAMING_RANGE`.
    pub fn step_range(
        &mut self,
        position: [i32; 2],
        velocity: &mut [i32; 2],
        buzz: &BuzzRange,
        range: &mut impl FnMut(i32, i32) -> i32,
    ) {
        let v = velocity;
        let [acceleration_min, acceleration_max] = buzz.acceleration;
        for axis in 0..2 {
            let low = position[axis] < self.start[axis] - buzz.roaming[axis];
            let high = position[axis] > self.start[axis] + buzz.roaming[axis];
            if (low && v[axis] < 0) || (high && v[axis] > 0) {
                self.accel[axis] = if low {
                    acceleration_max
                } else {
                    -acceleration_max
                } / 2000;
                v[axis] = psx_math::int32::mul_div_i32(v[axis], 8, 9); // /= 1.125
                self.wait = range(buzz.wait[0], buzz.wait[1]);
            }
        }
        if self.wait <= 0 {
            for (axis, &at) in position.iter().enumerate() {
                let (lo, hi) = if at < self.start[axis] - buzz.roaming[axis] {
                    (acceleration_min, acceleration_max)
                } else if at > self.start[axis] + buzz.roaming[axis] {
                    (-acceleration_max, acceleration_min)
                } else {
                    (-acceleration_max, acceleration_max)
                };
                self.accel[axis] = range(lo, hi) / 2000;
            }
            self.wait = range(buzz.wait[0], buzz.wait[1]);
        }
        if self.wait > 0 {
            self.wait -= ONE / 50;
        }
        v[0] += self.accel[0];
        v[1] += self.accel[1];
        clamp(v, buzz.speed_max);
    }
}
/// DoBuzz's arguments: the per-axis speed clamp, the acceleration bounds (Q16 units a second squared, before the source's
/// divide by 2000), the roaming half-box about the start and the wait between draws (Q16 seconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuzzRange {
    pub speed_max: i32,
    pub acceleration: [i32; 2],
    pub roaming: [i32; 2],
    pub wait: [i32; 2],
}
pub fn clamp(v: &mut [i32; 2], max: i32) {
    for axis in v.iter_mut() {
        *axis = (*axis).clamp(-max, max);
    }
}
/// DistanceFly.DoBuzz (targetsHeight false): farther than `distance` from the
/// target accelerates toward it on both axes, nearer accelerates away; clamp.
pub fn distance_fly(
    position: [i32; 2],
    target: [i32; 2],
    distance: i32,
    speed_max: i32,
    acceleration: i32,
    velocity: &mut [i32; 2],
) {
    let dx = crate::fixed::diff8(position[0], target[0]);
    let dy = crate::fixed::diff8(position[1], target[1]);
    let d = distance >> 8;
    let far = crate::fixed::sum_sq(dx, dy) > crate::fixed::square(d);
    for axis in 0..2 {
        let toward = position[axis] < target[axis];
        let sign = if toward == far { 1 } else { -1 };
        velocity[axis] += sign * acceleration;
    }
    clamp(velocity, speed_max);
}
/// DistanceFly.DoBuzz with `targetsHeight`: only x uses the far/near test,
/// while y always seeks `target.y + height`. Evidence: DistanceFly::DoBuzz
/// skips the paired y branch and converges on the height comparison.
pub fn distance_fly_height(
    position: [i32; 2],
    target: [i32; 2],
    distance: i32,
    height: i32,
    speed_max: i32,
    acceleration: i32,
    velocity: &mut [i32; 2],
) {
    let dx = crate::fixed::diff8(position[0], target[0]);
    let dy = crate::fixed::diff8(position[1], target[1]);
    let d = distance >> 8;
    let far = crate::fixed::sum_sq(dx, dy) > crate::fixed::square(d);
    let toward = position[0] < target[0];
    velocity[0] += if toward == far {
        acceleration
    } else {
        -acceleration
    };
    let goal = target[1] + height;
    if position[1] < goal {
        velocity[1] += acceleration;
    } else if position[1] > goal {
        velocity[1] -= acceleration;
    }
    clamp(velocity, speed_max);
}
