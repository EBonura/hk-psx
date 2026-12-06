//! Where a prefetch's arena prefix starts in a room's group, and how many sectors before it a spill holds in
//! spare VRAM pages (disc.rs `Cache::pump`, checked again by `spill_take` when the gate takes the prefix).

/// `(skip, held)` for a prefix after `code_skip` sectors (code the room already has resident). `planned` is
/// `spill_plan`'s answer, asked only when the prefix is planned on the spill path: the sectors that plan holds
/// right after `code_skip`. A prefix planned without asking (a bank room, or a code-only read) holds none, even
/// when a ready spill of the same room is waiting: its start is its own, and `skip - held` is `code_skip`.
pub const fn prefix_start(code_skip: usize, planned: Option<usize>) -> (usize, usize) {
    match planned {
        Some(held) => (code_skip + held, held),
        None => (code_skip, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spill_first_is_the_code_skip_on_both_paths() {
        for code_skip in [0, 1, 7, 300] {
            for held in [0, 1, 4, 141, 2000] {
                let (skip, h) = prefix_start(code_skip, Some(held));
                assert_eq!((skip - h, h), (code_skip, held));
            }
            // The bank and code-only paths: a ready spill of 141 sectors elsewhere does not enter the split, so
            // no subtraction can wrap (12-06: `skip - held` with held from the waiting spill, skip 0).
            let (skip, h) = prefix_start(code_skip, None);
            assert_eq!((skip, h), (code_skip, 0));
            assert_eq!(skip.checked_sub(h), Some(code_skip));
        }
    }
}
