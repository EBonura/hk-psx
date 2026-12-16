//! Fixed carried-art placement for the 2 MiB loan experiment. No guest writes.
//! Inputs are from the final link and transport, including decode padding.
//! Offsets in the pool count from its base, offsets in the other arenas count
//! from the end of the resident prefix. All offsets are in 2048-byte sectors.

const SECTOR: usize = 2048;
const POOL: usize = 54;
pub(crate) const SCENE: usize = 423936;
const COVERAGE: usize = 45240;
const SHADE: usize = 0;
const DEATH: usize = 1;
const WAKE: usize = 2;
const SPELL: usize = 5;
const LATE: usize = 8;
const ABSENT: u8 = 255;

pub struct Room {
    /// End of cold first-fit placement including signed relocation windows and room art.
    pub cold_end: usize,
    /// End of the pool once the room's after-entry code (host/code_modules.py `AFTER_ENTRY`) has landed beside the
    /// cold placement; `cold_end` for a room with none. The carried packs must leave room for both.
    pub after_end: usize,
    pub scene_used: usize,
    pub coverage_used: usize,
    /// HK_FX_FIT sectors without Shade, with Shade, and after retirement if applicable.
    pub budgets: [u8; 2],
    pub retired: Option<u8>,
    /// Carried module order from Shade through late art, in sectors.
    pub sectors: [u8; 9],
}

impl Room {
    /// Plan an isolated room with the original compact trial's coverage capacity.
    pub fn plan(&self) -> Option<[u8; 11]> {
        self.plan_with_coverage(COVERAGE)
    }

    fn plan_with_coverage(&self, coverage: usize) -> Option<[u8; 11]> {
        if [self.cold_end, self.after_end, self.scene_used, self.coverage_used]
            .iter()
            .any(|n| n % 4 != 0)
            || self.after_end < self.cold_end
            || self.scene_used == 0
            || self.coverage_used == 0
            || self.sectors.contains(&0)
        {
            return None;
        }
        let free = [
            POOL.checked_sub(self.after_end.div_ceil(SECTOR))?,
            SCENE.checked_sub(self.scene_used)? / SECTOR,
            coverage.checked_sub(self.coverage_used)? / SECTOR,
        ];
        let mut sizes = self.sectors.map(usize::from);
        sizes[DEATH] = sizes[DEATH].max(sizes[WAKE]);
        sizes[WAKE] = 0;

        // Each optional pack can be requested alone. Earlier grants only
        // decrease the budget. Retirement admits both Shade states. Keep
        // the four guaranteed effects in every layout regardless of budget.
        let [light, full] = self.budgets.map(|n| n.max(self.retired.unwrap_or(0)));
        let mut shared = [0; 2];
        for (i, pack) in [SPELL, LATE].into_iter().enumerate() {
            if self.sectors[pack] > full {
                if self.sectors[pack] <= light {
                    shared[i] = sizes[pack];
                }
                sizes[pack] = 0;
            }
        }
        let mut best = None;
        // Try each subset of non-Shade extras in the pool's Shade slot.
        // A scene or coverage alias would leave stale resident flags because
        // lease() evicts overlapping residents only in the pool.
        'subsets: for subset in 0..4 {
            let mut blocks = sizes;
            let mut row = [ABSENT; 11];
            let mut alias = 0;
            for (i, pack) in [SPELL, LATE].into_iter().enumerate() {
                if subset & (1 << i) != 0 {
                    if shared[i] == 0 {
                        continue 'subsets;
                    }
                    row[pack] = alias as u8;
                    alias += shared[i];
                } else if shared[i] != 0 {
                    blocks[pack] = shared[i];
                }
            }
            blocks[SHADE] = blocks[SHADE].max(alias);
            place(&blocks, &free, 0, [0; 3], row, &mut best);
        }
        best.map(|(_, _, row)| row)
    }
}

// Minimize lost prefetch sectors, then maximize space for cold modules.
// Row order breaks remaining ties reproducibly across hosts.
type Candidate = (usize, usize, [u8; 11]);

fn place(
    blocks: &[usize; 9],
    free: &[usize; 3],
    index: usize,
    used: [usize; 3],
    mut row: [u8; 11],
    best: &mut Option<Candidate>,
) {
    if best.is_some_and(|(scene, pool, _)| (used[1], used[0]) > (scene, pool)) {
        return;
    }
    if index == blocks.len() {
        row[WAKE] = row[DEATH];
        for pack in [SPELL, LATE] {
            if blocks[pack] == 0 && row[pack] != ABSENT {
                row[pack] += row[SHADE];
            }
        }
        row[9] = (POOL - used[0]) as u8;
        row[10] = used[1] as u8;
        let candidate = (used[1], used[0], row);
        if best.is_none_or(|old| candidate < old) {
            *best = Some(candidate);
        }
        return;
    }
    let size = blocks[index];
    if size == 0 {
        place(blocks, free, index + 1, used, row, best);
        return;
    }
    let pool_only =
        index == DEATH || (index == SHADE && (row[SPELL] != ABSENT || row[LATE] != ABSENT));
    for arena in [0, 2, 1] {
        if arena != 0 && pool_only || used[arena] + size > free[arena] || used[arena] >= 64 {
            continue;
        }
        let mut next = used;
        next[arena] += size;
        row[index] = if arena == 0 {
            POOL - next[0]
        } else {
            64 * arena + used[arena]
        } as u8;
        place(blocks, free, index + 1, next, row, best);
    }
}

/// Replay the guest's empty-pool install. Code and art are placed largest
/// first, code wins ties and only code obeys the signed low-half window.
fn cold_end(base: u32, code: &[usize], art: usize) -> Option<usize> {
    let placed = cold_layout(base, code, art)?;
    Some(placed.last().map_or(0, |&(_, end)| end))
}

/// The two transitions of a room's pool: the gate's cold install (`cold_layout`), then each after-entry module
/// in id order at the lowest place beside it that one 64 KiB window holds (the pool fetch's `allocate_in`,
/// fenced, and its in-place install). Returns (cold end, end after entry); None when one does not fit at all.
fn room_ends(base: u32, code: &[usize], art: usize, after: &[usize]) -> Option<(usize, usize)> {
    let mut placed = cold_layout(base, code, art)?;
    let cold = placed.last().map_or(0, |&(_, end)| end);
    if after.len() > 4 || after.iter().any(|&n| n == 0 || n > 65536 || n % SECTOR != 0) {
        return None;
    }
    for &bytes in after {
        let span = first_fit(&placed, base, bytes, true)?;
        placed.push(span);
        placed.sort_unstable();
    }
    let end = placed.iter().map(|&(_, end)| end).max().unwrap_or(0);
    Some((cold, end.max(cold)))
}

fn cold_layout(base: u32, code: &[usize], art: usize) -> Option<Vec<(usize, usize)>> {
    if code.len() > 37
        || code.iter().any(|&n| n == 0 || n > 65536 || n % 4 != 0)
        || art % SECTOR != 0
        || art > POOL * SECTOR
    {
        return None;
    }
    let mut images: Vec<_> = code.iter().map(|&n| (n, true)).collect();
    if art != 0 {
        images.push((art, false));
    }
    images.sort_unstable_by(|a, b| b.cmp(a));
    let mut placed = Vec::new();
    for (bytes, fenced) in images {
        let span = first_fit(&placed, base, bytes, fenced)?;
        placed.push(span);
        placed.sort_unstable();
    }
    Some(placed)
}

/// The lowest place for `bytes` beside the sorted spans `placed`, inside one signed-low-half window if `fenced`.
fn first_fit(placed: &[(usize, usize)], base: u32, bytes: usize, fenced: bool) -> Option<(usize, usize)> {
    let mut at = 0;
    let mut gaps = placed
        .iter()
        .copied()
        .chain([(POOL * SECTOR, POOL * SECTOR)]);
    gaps.find_map(|(first, end)| {
        if fenced {
            let left = 65536 - ((base as usize + at + 32768) & 65535);
            if bytes > left {
                at += left;
            }
        }
        if at + bytes <= first {
            Some((at, at + bytes))
        } else {
            at = end;
            None
        }
    })
}

/// One whitespace-separated decimal record per scene in manifest order.
/// Pool base, scene used, coverage used, art reserve (bytes), light, full,
/// retired (- if inapplicable), nine pack sectors, then each code image size, then optionally `|` and the pool
/// bytes each after-entry module's own chunk reserves.
/// Collect all rows before printing so failure cannot emit a partial table.
fn parse_room(line: &str) -> Option<Room> {
    let mut fields = line.split_whitespace();
    let base: u32 = fields.next()?.parse().ok()?;
    let scene_used = fields.next()?.parse().ok()?;
    let coverage_used = fields.next()?.parse().ok()?;
    let art = fields.next()?.parse().ok()?;
    let budgets = [fields.next()?.parse().ok()?, fields.next()?.parse().ok()?];
    let retired = match fields.next()? {
        "-" => None,
        s => Some(s.parse().ok()?),
    };
    let mut sectors = [0; 9];
    for n in &mut sectors {
        *n = fields.next()?.parse().ok()?;
    }
    let rest: Vec<&str> = fields.collect();
    let (code, after) = match rest.iter().position(|&f| f == "|") {
        Some(k) if k + 1 < rest.len() => (&rest[..k], &rest[k + 1..]),
        Some(_) => return None,
        None => (&rest[..], &[][..]),
    };
    let code = code.iter().map(|f| f.parse()).collect::<Result<Vec<_>, _>>().ok()?;
    let after = after.iter().map(|f| f.parse()).collect::<Result<Vec<_>, _>>().ok()?;
    if base % 4 != 0 || base.checked_add((POOL * SECTOR) as u32).is_none() {
        return None;
    }
    let (cold_end, after_end) = room_ends(base, &code, art, &after)?;
    Some(Room {
        cold_end,
        after_end,
        scene_used,
        coverage_used,
        budgets,
        retired,
        sectors,
    })
}

pub(crate) fn plan(input: &str) -> Result<Vec<[u8; 11]>, String> {
    let mut lines = input.lines().peekable();
    // The cook reserves exactly the largest aligned coverage bank. A complete
    // report can establish that capacity, but a single hand-entered row cannot.
    let header = lines.peek().and_then(|line| line.strip_prefix("banks "));
    let (count, coverage) = if let Some(header) = header {
        lines.next();
        let (n, bytes) = header.split_once(' ').ok_or("invalid bank header")?;
        let n: usize = n.parse().map_err(|_| "invalid bank count")?;
        let bytes = bytes.parse().map_err(|_| "invalid coverage capacity")?;
        (Some(n), bytes)
    } else {
        (None, COVERAGE)
    };
    let rooms = lines
        .enumerate()
        .map(|(i, s)| parse_room(s).ok_or_else(|| format!("scene {i}: invalid inputs")))
        .collect::<Result<Vec<_>, _>>()?;
    if rooms.is_empty() {
        return Err("empty scene list".into());
    }
    if let Some(count) = count {
        // Keep the same hard ceiling as hk-cook's scene_certificates.
        if coverage > 83_700
            || rooms.len() != count
            || rooms.iter().map(|r| r.coverage_used).max() != Some(coverage)
        {
            return Err("bank count or coverage capacity mismatch".into());
        }
    }
    rooms
        .iter()
        .enumerate()
        .map(|(i, room)| {
            room.plan_with_coverage(coverage)
                .ok_or_else(|| format!("scene {i}: no safe placement"))
        })
        .collect()
}

fn main() -> Result<(), String> {
    let input = std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())?;
    let rows = plan(&input)?;
    println!("{rows:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan_line(line: &str) -> Option<[u8; 11]> {
        parse_room(line)?.plan()
    }

    #[test]
    fn catalogue_zero_only_fits_after_sharing_references() {
        let row = "2149412608 351404 45240 2048 19 4 - 15 3 3 12 6 11 6 4 7 6260 2756 12900 8304 16436 6236 7316";
        let compact = plan(&format!("banks 1 45240\n{row}")).expect("compact bank");
        assert_eq!(compact[0][10], 28);
        assert!(plan(&format!("banks 2 45240\n{row}")).is_err());
        assert!(plan(&format!("banks 1 59724\n{row}")).is_err());
        let old = row.replace("351404 45240", "401080 59724");
        assert_eq!(
            plan(&format!("banks 1 59724\n{old}")).expect_err("overflow"),
            "scene 0: no safe placement"
        );
    }
    #[test]
    fn hornet_and_shade_keep_both_retired_grants() {
        let base = 0x801d6f00u32;
        assert_eq!(cold_end(base, &[6236, 55052, 15472], 16384), Some(97496));
        let line =
            format!("{base} 236004 17076 16384 3 3 30 15 3 3 12 6 11 6 4 7 6236 55052 15472");
        assert_eq!(
            plan_line(&line),
            Some([64, 51, 51, 79, 91, 97, 128, 108, 134, 51, 48])
        );
        assert!(plan_line(&line.replace("236004", "423936")).is_none());
        assert!(plan_line(&line.replace("55052", "65540")).is_none());
    }

    #[test]
    fn crossroads_can_only_share_inside_the_pool() {
        let line = format!(
            "{} 374184 13772 26624 21 6 - 15 3 3 12 6 11 6 4 7 18572 6236 4976",
            0x801d6f00u32
        );
        assert_eq!(
            plan_line(&line),
            Some([36, 33, 33, 64, 128, 36, 134, 29, 47, 29, 12])
        );
    }

    #[test]
    fn exact_fit_and_a_word_over() {
        let mut room = Room {
            cold_end: 51 * SECTOR,
            after_end: 51 * SECTOR,
            scene_used: SCENE - 48 * SECTOR,
            coverage_used: COVERAGE - 13 * SECTOR,
            budgets: [3, 3],
            retired: Some(30),
            sectors: [15, 3, 3, 12, 6, 11, 6, 4, 7],
        };
        assert!(room.plan().is_some());
        room.cold_end += 4;
        room.after_end += 4;
        assert!(room.plan().is_none());
    }

    #[test]
    fn after_entry_code_waits_for_the_gate_and_then_needs_its_place() {
        let base = 0x801d6f00u32;
        // The gate: the after-entry module is not in the cold install, so the gate's layout is the same as a room
        // without it.
        let (cold, after) = room_ends(base, &[6236, 55052, 15472], 16384, &[4096]).expect("fits");
        assert_eq!(cold, cold_end(base, &[6236, 55052, 15472], 16384).unwrap());
        // After entry: it lands at the lowest place one window holds, beside the cold placement. Here the
        // windows leave a hole below the cold end that holds it, so the pool's end does not move.
        assert_eq!(after, cold);
        let (_, after) = room_ends(base, &[6236, 55052, 15472], 16384, &[4096, 8192]).expect("fits");
        assert_eq!(after, cold + 8192, "the second one finds no hole and goes past the cold end");
        // The packs leave room for it: a room with an exact fit before it no longer fits with it.
        let line = format!("{base} 236004 17076 16384 3 3 30 15 3 3 12 6 11 6 4 7 6236 55052 15472");
        let with = format!("{line} | 4096");
        let a = plan_line(&line).expect("room without after-entry code");
        let b = plan_line(&with).expect("room with after-entry code");
        assert_eq!(a[9] as usize - b[9] as usize, 0, "the pool's free sectors hold it");
        let full = Room {
            cold_end: 51 * SECTOR,
            after_end: 51 * SECTOR + 4,
            scene_used: SCENE - 48 * SECTOR,
            coverage_used: COVERAGE - 13 * SECTOR,
            budgets: [3, 3],
            retired: Some(30),
            sectors: [15, 3, 3, 12, 6, 11, 6, 4, 7],
        };
        assert!(full.plan().is_none(), "after-entry code past the packs' place is refused");
    }

    #[test]
    fn after_entry_code_takes_a_hole_the_gate_left() {
        // A window boundary leaves a hole below the cold end: the after-entry module fills it, as `gap_in` would.
        // The signed low half's window starts 0x1000 bytes into the pool.
        let base = 0x80400000u32 - 0x9000;
        let placed = cold_layout(base, &[0xf000], 0).unwrap();
        let (cold, after) = room_ends(base, &[0xf000], 0, &[2048]).unwrap();
        assert_eq!(placed, vec![(0x1000, 0x10000)], "the image skips to the next window");
        assert_eq!((cold, after), (0x10000, 0x10000), "the module sits in the hole below it");
    }

    #[test]
    fn after_entry_rows_parse_strictly() {
        let base = 0x801d6f00u32;
        let line = format!("{base} 236004 17076 16384 3 3 30 15 3 3 12 6 11 6 4 7 6236 55052 15472");
        assert!(parse_room(&format!("{line} |")).is_none(), "a bar with nothing after it");
        assert!(parse_room(&format!("{line} | 100")).is_none(), "not whole sectors");
        assert!(parse_room(&format!("{line} | 4096 | 2048")).is_none());
        assert_eq!(parse_room(&format!("{line} | 4096")).unwrap().cold_end, parse_room(&line).unwrap().cold_end);
    }
}
