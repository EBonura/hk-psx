//! The room cooker admits scenery against 1,032 packets including actors.
//! A light fan can add up to eight nodes in the remaining stream words.
//! No array is indexed by this node count, only by the physical word count.
pub const ADMISSION: usize = 1032;
pub const FAN_WORDS: usize = 8;
pub const FAN_NODES: usize = 8;
pub const WORD_CAP: usize = 12_800;

/// The stream spans as many physical pages as it needs. The cooker
/// allowance and optional scenery budget are independent of these
/// particle-only nodes. Each active particle emits at most one plain
/// textured quad in either the front or the back pass.
#[derive(Clone, Copy)]
pub struct Stream {
    pub nodes: usize,
    pub words: usize,
}
pub const PARTICLE_WORDS: usize = 10;
pub const fn stream(leased: usize, light: usize) -> Stream {
    Stream {
        nodes: ADMISSION + light + leased,
        words: WORD_CAP + PARTICLE_WORDS * leased,
    }
}

#[inline(always)]
pub const fn optional(scenery: usize, dynamic: usize) -> usize {
    ADMISSION.checked_sub(dynamic + scenery).expect("scenery packet budget")
}

#[inline(always)]
pub const fn fan_fits(
    stream: Stream, n: usize, used: usize, extra: usize, allowance: usize, words: usize, word_allowance: usize,
) -> bool {
    n <= FAN_NODES && used + n <= stream.nodes
        && extra + n <= allowance + FAN_NODES
        && words + n * FAN_WORDS <= word_allowance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leased_quads_do_not_spend_the_scenery_or_light_allowance() {
        let ordinary = stream(0, FAN_NODES);
        assert_eq!((ordinary.nodes, ordinary.words), (1040, 12_800));
        let enlarged = stream(2064, FAN_NODES);
        assert_eq!((enlarged.nodes, enlarged.words), (3104, 33_440));
        for base in [ordinary, enlarged] {
            let used = base.nodes - 8;
            assert!(fan_fits(base, 8, used, 0, 0, 0, 64));
            assert!(!fan_fits(base, 8, used + 1, 0, 0, 0, 64));
            assert!(!fan_fits(base, 8, used, 0, 0, 0, 63));
            assert!(!fan_fits(base, 8, used, 1, 0, 0, 64));
        }
        assert_eq!(optional(768, 264), 0);
        assert_eq!(stream(2064, 0).nodes, ADMISSION + 2064);
    }

    #[test]
    fn dense_views_can_finish_the_fan_and_all_264_dynamic_packets_in_either_order() {
        const DYNAMIC: usize = 264;
        for scenery in 0..=ADMISSION - DYNAMIC {
            let spare = optional(scenery, DYNAMIC);
            let extra_words = WORD_CAP - 11 * scenery - 10 * DYNAMIC;
            // At most 14 words each even for optional scissored children.
            let spent = spare.min((extra_words - FAN_NODES * FAN_WORDS) / 14);
            for leased in [0, 2064] {
                let bounds = stream(leased, FAN_NODES);
                for drawn in [0, DYNAMIC, DYNAMIC + leased] {
                    let used = scenery + drawn + spent;
                    assert!(fan_fits(bounds, 8, used, spent, spare, spent * 14, extra_words));
                    assert!(used + 8 + (DYNAMIC + leased - drawn) <= bounds.nodes);
                    assert!(11 * scenery + 10 * (DYNAMIC + leased) + spent * 14 + 64 <= bounds.words);
                }
            }
        }
        // Fungus1_31, view 1026. The observed frame has six extra words.
        assert_eq!(optional(766, DYNAMIC), 2);
        let ordinary = stream(0, FAN_NODES);
        assert!(fan_fits(ordinary, 8, 310, 0, 2, 6, 1734));
        assert!(!fan_fits(ordinary, 8, 310, 0, 2, 1671, 1734));
        assert!(!fan_fits(ordinary, 8, 310, 3, 2, 0, 1734));
        assert!(!fan_fits(ordinary, 8, 1033, 0, 2, 0, 1734));
        assert!(!fan_fits(ordinary, 9, 0, 0, 2, 0, 1734));
    }
}
