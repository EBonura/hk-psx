//! Baldur Shell's Pusher (level4:60), attached to Knight (161) while active.
//! The three child Trigger2dEventLayer actions send BeginRecoil on entry.
//! No nail, spell, damage or Soul event accompanies this contact.

// PolygonCollider2D world vertices, translated by the Knight pivot and rounded
// once to Q16. Left and Right reflect about x=0.04, not the Knight's centre.
const LEFT: [[i32; 2]; 8] = [
    [-121213, -54506],
    [-113378, -10222],
    [-109083, 32748],
    [-80396, 54363],
    [-476, 29957],
    [873, -152364],
    [-64773, -128624],
    [-105822, -84819],
];
const UP: [[i32; 2]; 4] = [[847, 85500], [-78750, 53265], [1489, 26740], [79352, 53609]];
const RIGHT: [[i32; 2]; 8] = [
    [126456, -54506],
    [118621, -10222],
    [114326, 32748],
    [85639, 54363],
    [5719, 29957],
    [4370, -152364],
    [70016, -128624],
    [111065, -84819],
];

// Pusher/Deactivate.Wait uses scaled time. Only enemy ticks consume this window.
pub(crate) struct Pusher {
    pub ticks: u8,
    inside: [u32; 3],
}
impl Pusher {
    pub const OFF: Self = Self {
        ticks: 0,
        inside: [0; 3],
    };
    pub fn arm(&mut self) {
        self.ticks = 12;
        self.inside = [0; 3];
    }

    /// Return the first newly entered direction. Trigger indices correspond
    /// to Hit R (112), Hit L (35), Hit U (111), in the original child order.
    #[cfg_attr(not(test), optimize(size))]
    pub fn entering(&mut self, slot: usize, bounds: [i32; 4]) -> Option<(u16, i32)> {
        let bit = 1u32 << slot;
        let mut result = None;
        for (inside, (polygon, direction)) in self.inside.iter_mut().zip([
            (&RIGHT[..], (0, 1)),
            (&LEFT[..], (0, -1)),
            (&UP[..], (2, 0)),
        ]) {
            if hk_sim::polygon_hits_box(polygon, bounds) {
                if *inside & bit == 0 && result.is_none() {
                    result = Some(direction);
                }
                *inside |= bit;
            } else {
                *inside &= !bit;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::Pusher;
    #[test]
    fn a_pusher_hits_the_actual_polygons_and_does_not_retrigger_inside() {
        let mut p = Pusher::OFF;
        p.arm();
        let left = [-95000, -16000, -82000, 11000];
        let outside = [-120000, 48000, -119000, 49800];
        assert_eq!(p.entering(0, outside), None);
        assert_eq!(p.entering(0, left), Some((0, -1)));
        assert_eq!(p.entering(0, left), None);
        assert_eq!(p.entering(31, left), Some((0, -1)));
        assert_eq!(p.entering(0, [0, 65000, 100, 66000]), Some((2, 0)));
        assert_eq!(p.entering(0, [81000, -2000, 93000, 100]), Some((0, 1)));
        assert_eq!(p.entering(0, left), Some((0, -1)));
        p.arm();
        assert_eq!(p.entering(31, left), Some((0, -1)));
    }
}
