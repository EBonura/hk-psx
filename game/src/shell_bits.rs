//! Blocker Shield/Bits (level4:136). Each of the five prefabs is flung twice.
//! No collider. Gravity scale one, SpinSelfSimple factor 10, recycle after 2 s.
#[derive(Clone, Copy)]
pub struct Bit {
    pub at: [i32; 2],
    velocity: [i32; 2],
}

pub struct Burst {
    pub bits: [Bit; 10],
    age: u8,
}
impl Burst {
    pub const OFF: Self = Self {
        bits: [Bit {
            at: [0; 2],
            velocity: [0; 2],
        }; 10],
        age: 120,
    };

    pub fn fling(
        &mut self,
        origin: [i32; 2],
        mut launch: impl FnMut((i32, i32), (i32, i32)) -> [i32; 2],
        mut offset: impl FnMut() -> i32,
    ) {
        self.age = 0;
        for (i, bit) in self.bits.iter_mut().enumerate() {
            bit.at = [origin[0] + offset(), origin[1] + offset()];
            bit.velocity = launch(
                (40, 140),
                if matches!(i / 2, 0 | 1 | 3) {
                    (15, 22)
                } else {
                    (20, 25)
                },
            );
        }
    }

    pub fn active(&self) -> bool {
        self.age < 120
    }

    pub fn step(&mut self) {
        if !self.active() {
            return;
        }
        self.age += 1;
        for bit in &mut self.bits {
            bit.velocity[1] -= 1092; // Q16, 60 units/s² at 60 Hz
            bit.at[0] += bit.velocity[0];
            bit.at[1] += bit.velocity[1];
        }
    }

    pub fn turn(&self, bit: &Bit) -> u16 {
        // -vx * 10 degrees per second, Q16 distance to 4096 per turn.
        ((-bit.velocity[0] * i32::from(self.age) / 576) & 4095) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_sprite_flies_twice_with_independent_offsets_and_expires() {
        let mut b = Burst::OFF;
        assert!(!b.active());
        let mut i = 0;
        let mut d = -10;
        b.fling(
            [12, 44],
            |angle, speed| {
                assert_eq!(angle, (40, 140));
                assert_eq!(
                    speed,
                    if [true, true, false, true, false][i / 2] {
                        (15, 22)
                    } else {
                        (20, 25)
                    }
                );
                i += 1;
                [if i % 2 == 1 { 5760 } else { -5760 }, 20000]
            },
            || {
                d += 1;
                d
            },
        );
        assert_eq!((i, d), (10, 10));
        assert_eq!(b.bits[0].at, [3, 36]);
        assert_eq!(b.bits[9].at, [21, 54]);
        b.step();
        assert_eq!(b.bits[0].at, [5763, 18944]);
        assert_eq!(b.turn(&b.bits[0]), 4086);
        assert_eq!(b.turn(&b.bits[1]), 10);
        for _ in 1..120 {
            assert!(b.active());
            b.step();
        }
        assert!(!b.active());
        assert!(b.bits.iter().all(|p| p.at[1] < 0));
        let at = b.bits[2].at;
        b.step();
        assert_eq!(b.bits[2].at, at);
    }
}
