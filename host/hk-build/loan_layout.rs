//! Fixed carried-art placement for the 2 MiB loan experiment. No guest writes.
//! Inputs are from the final link and transport, including decode padding.
//! Offsets in the pool count from its base, offsets in the other arenas count
//! from the end of the resident prefix. All offsets are in 2048-byte sectors.

const SECTOR: usize = 2048;
const POOL: usize = 54;
/// The pool bytes every room keeps free beside its cold code and the packs it
/// places in the pool: the publisher's 4 KiB window fence (module_publish.rs
/// `limit`, pool - 0x1000), checked here per room instead of as a flat sum.
pub(crate) const RESERVE: usize = 4096;
pub(crate) const SCENE: usize = 423936;
const SHADE: usize = 0;
const DEATH: usize = 1;
const WAKE: usize = 2;
const SPELL: usize = 5;
const LATE: usize = 8;
const ABSENT: u8 = 255;

pub struct Room {
    /// End of cold first-fit placement including signed relocation windows and room art.
    pub cold_end: usize,
    pub scene_used: usize,
    pub coverage_used: usize,
    /// HK_FX_FIT sectors without Shade, with Shade, and after retirement if applicable.
    pub budgets: [u8; 2],
    pub retired: Option<u8>,
    /// Carried module order from Shade through late art, in sectors.
    pub sectors: [u8; 9],
}

impl Room {
    /// Plan a room against the coverage arena its scene list establishes (`plan`'s `banks` header).
    pub fn plan(&self, coverage: usize) -> Option<[u8; 11]> {
        if [self.cold_end, self.scene_used, self.coverage_used]
            .iter()
            .any(|n| n % 4 != 0)
            || self.scene_used == 0
            || self.coverage_used == 0
            || self.sectors.contains(&0)
        {
            return None;
        }
        let free = [
            POOL.checked_sub((self.cold_end + RESERVE).div_ceil(SECTOR))?,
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
            .filter(|row| self.keeps_reserve(row) && places_owned(row))
    }

    /// The row's cold limit (row[9] sectors) leaves `RESERVE` bytes above the
    /// room's cold code, and every pack the row puts in the pool sits at or
    /// above that limit. Checked on the finished row, apart from the search.
    pub fn keeps_reserve(&self, row: &[u8; 11]) -> bool {
        let limit = usize::from(row[9]);
        let mut sizes = self.sectors.map(usize::from);
        sizes[DEATH] = sizes[DEATH].max(sizes[WAKE]);
        limit <= POOL
            && limit * SECTOR >= self.cold_end + RESERVE
            && (0..9).all(|k| {
                let at = usize::from(row[k]);
                at >= 64 || (at >= limit && at + sizes[k] <= POOL)
            })
    }
}

/// The four owned packs (`art_fx`, `art_fx_spell`, `art_thorns`, `art_womb`), which the guest's `fx_fit`
/// grants whenever they are asked for (`granted | (wants & 15)`), have a slot in every row.
const OWNED: [usize; 4] = [3, 4, 6, 7];
pub fn places_owned(row: &[u8; 11]) -> bool {
    OWNED.iter().all(|&k| row[k] != ABSENT) && row[SHADE] != ABSENT && row[DEATH] != ABSENT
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
        let mut at = 0;
        let mut gaps = placed
            .iter()
            .copied()
            .chain([(POOL * SECTOR, POOL * SECTOR)]);
        let (start, end) = gaps.find_map(|(first, end)| {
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
        })?;
        placed.push((start, end));
        placed.sort_unstable();
    }
    Some(placed.last().map_or(0, |&(_, end)| end))
}

/// One whitespace-separated decimal record per scene in manifest order.
/// Pool base, scene used, coverage used, art reserve (bytes), light, full,
/// retired (- if inapplicable), nine pack sectors, then each code image size.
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
    let code = fields.map(str::parse).collect::<Result<Vec<_>, _>>().ok()?;
    if base % 4 != 0 || base.checked_add((POOL * SECTOR) as u32).is_none() {
        return None;
    }
    Some(Room {
        cold_end: cold_end(base, &code, art)?,
        scene_used,
        coverage_used,
        budgets,
        retired,
        sectors,
    })
}

/// hk-cook's `scene_certificates::ARENA_CEILING`: no coverage arena, cooked or planned, passes it.
pub(crate) const COVERAGE_CEILING: usize = 83_700;

/// A loan table and the coverage arena it was planned against, which the guest must link at exactly that size.
#[derive(Debug, PartialEq)]
pub(crate) struct Plan {
    pub coverage: usize,
    pub rows: Vec<[u8; 11]>,
}

impl Plan {
    /// The `HK_ROOM_LOANS_RS` source the guest includes (game/src/modules.rs): the coverage arena in bytes, then
    /// the rows. The guest sizes its coverage buffer from the first field, so the two cannot be linked apart.
    pub fn source(&self) -> String {
        format!("({}, {:?})\n", self.coverage, self.rows)
    }
}

/// The smallest coverage arena at which `room` places, searched from `largest` (the cooked arena, the scene list's
/// largest bank) up to the ceiling. A room's coverage loan space is `(arena - coverage_used) / SECTOR` whole
/// sectors, so the only arenas that can change its plan are `largest` and `coverage_used + k * SECTOR`.
fn smallest_arena(room: &Room, largest: usize) -> Option<usize> {
    let first = (largest - room.coverage_used) / SECTOR + 1;
    std::iter::once(largest)
        .chain((first..).map(|k| room.coverage_used + k * SECTOR))
        .take_while(|&arena| arena <= COVERAGE_CEILING)
        .find(|&arena| room.plan(arena).is_some())
}

/// Plan every room. The header gives the room count and the cooked coverage arena, which must be the rows' largest
/// bank. The planned coverage arena is the smallest at or above it at which every room places: each room's own
/// smallest arena, the largest of those, and every room planned again at that one arena. A room with no plan at
/// any arena up to the ceiling is refused by name.
pub(crate) fn plan(input: &str) -> Result<Plan, String> {
    let mut lines = input.lines().peekable();
    // The room count and the cooked coverage arena come only from that report's header: a row without one has no
    // arena to be planned against.
    let header = lines
        .next()
        .and_then(|line| line.strip_prefix("banks "))
        .ok_or("missing bank header: the room count and coverage come from the cooked scene list")?;
    let (count, largest) = {
        let (n, bytes) = header.split_once(' ').ok_or("invalid bank header")?;
        let n: usize = n.parse().map_err(|_| "invalid bank count")?;
        let bytes: usize = bytes.parse().map_err(|_| "invalid coverage capacity")?;
        (n, bytes)
    };
    let rooms = lines
        .enumerate()
        .map(|(i, s)| parse_room(s).ok_or_else(|| format!("scene {i}: invalid inputs")))
        .collect::<Result<Vec<_>, _>>()?;
    if rooms.is_empty() {
        return Err("empty scene list".into());
    }
    if largest > COVERAGE_CEILING
        || largest % 4 != 0
        || rooms.len() != count
        || rooms.iter().map(|r| r.coverage_used).max() != Some(largest)
    {
        return Err("bank count or coverage capacity mismatch".into());
    }
    // Every unplaced scene is named in the one refusal, so a run shows the whole list.
    let arenas: Vec<_> = rooms.iter().map(|room| smallest_arena(room, largest)).collect();
    let unplaced: Vec<String> = arenas
        .iter()
        .enumerate()
        .filter(|(_, arena)| arena.is_none())
        .map(|(i, _)| format!("scene {i}: no safe placement"))
        .collect();
    if !unplaced.is_empty() {
        return Err(unplaced.join("; "));
    }
    let coverage = arenas.into_iter().flatten().max().unwrap_or(largest);
    let rows: Vec<_> = rooms.iter().map(|room| room.plan(coverage)).collect();
    let unplaced: Vec<String> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.is_none())
        .map(|(i, _)| format!("scene {i}: no safe placement at the {coverage} B coverage arena"))
        .collect();
    if !unplaced.is_empty() {
        return Err(unplaced.join("; "));
    }
    Ok(Plan { coverage, rows: rows.into_iter().flatten().collect() })
}

fn main() -> Result<(), String> {
    let input = std::io::read_to_string(std::io::stdin()).map_err(|e| e.to_string())?;
    print!("{}", plan(&input)?.source());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The compact trial's coverage arena, which these rows were measured against.
    const COVERAGE: usize = 45240;
    fn plan_line(line: &str) -> Option<[u8; 11]> {
        parse_room(line)?.plan(COVERAGE)
    }

    #[test]
    fn catalogue_zero_only_fits_after_sharing_references() {
        let row = "2149412608 351404 45240 2048 19 4 - 15 3 3 12 6 11 6 4 7 6260 2756 12900 8304 16436 6236 7316";
        let compact = plan(&format!("banks 1 45240\n{row}")).expect("compact bank");
        assert_eq!(compact.coverage, 45240, "a room that places at its own bank keeps the cooked arena");
        let compact = compact.rows;
        // 28 scene sectors before the 4 KiB reserve was planned per room; keeping it moves
        // packs out of the pool into the scene suffix.
        assert_eq!(compact[0][10], 35);
        assert!(usize::from(compact[0][9]) * SECTOR >= parse_room(row).unwrap().cold_end + RESERVE);
        // A room the header counts but the list misses, one row the header does not count, a coverage figure
        // that is not the list's own largest bank, and a row with no header at all.
        assert!(plan(&format!("banks 2 45240\n{row}")).is_err());
        let big = row.replace("351404", "423936");
        assert_eq!(
            plan(&format!("banks 3 45240\n{big}\n{row}\n{big}")).expect_err("two unplaced"),
            "scene 0: no safe placement; scene 2: no safe placement"
        );
        assert!(plan(&format!("banks 1 45240\n{row}\n{row}")).is_err());
        assert!(plan(&format!("banks 1 45264\n{row}")).is_err());
        assert!(plan(row).is_err());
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
            // Before the per-room 4 KiB reserve: [36, 33, 33, 64, 128, 36, 134, 29, 47, 29, 12].
            // Thorns leaves the reserve for the scene suffix.
            Some([36, 33, 33, 64, 128, 36, 134, 76, 47, 33, 16])
        );
    }

    #[test]
    fn exact_fit_and_a_word_over() {
        let mut room = Room {
            cold_end: 51 * SECTOR - RESERVE,
            scene_used: SCENE - 48 * SECTOR,
            coverage_used: COVERAGE - 13 * SECTOR,
            budgets: [3, 3],
            retired: Some(30),
            sectors: [15, 3, 3, 12, 6, 11, 6, 4, 7],
        };
        assert!(room.plan(COVERAGE).is_some());
        room.cold_end += 4;
        assert!(room.plan(COVERAGE).is_none());
    }

    #[test]
    fn every_room_keeps_the_four_kib_reserve() {
        // The same room one word into the reserve has no plan, and a row whose
        // limit leaves less than 4 KiB above the cold code is refused.
        let room = Room {
            cold_end: 30 * SECTOR,
            scene_used: SCENE - 48 * SECTOR,
            coverage_used: COVERAGE - 13 * SECTOR,
            budgets: [3, 3],
            retired: Some(30),
            sectors: [15, 3, 3, 12, 6, 11, 6, 4, 7],
        };
        let row = room.plan(COVERAGE).expect("room with slack");
        assert!(room.keeps_reserve(&row));
        assert!(usize::from(row[9]) * SECTOR >= room.cold_end + RESERVE);
        let mut tight = row;
        tight[9] = (room.cold_end + RESERVE).div_ceil(SECTOR) as u8 - 1;
        assert!(!room.keeps_reserve(&tight));
        // A pool slot below the limit (into the reserve or the cold code).
        let mut low = row;
        if let Some(k) = (0..9).find(|&k| row[k] < 64) {
            low[k] = row[9] - 1;
            assert!(!room.keeps_reserve(&low));
        }
        // The boundary itself is `exact_fit_and_a_word_over`: the Death slot
        // fills the pool to exactly the reserve, and one more word has no plan.
    }

    #[test]
    fn every_row_places_the_owned_packs() {
        let line = format!(
            "{} 374184 13772 26624 21 6 - 15 3 3 12 6 11 6 4 7 18572 6236 4976",
            0x801d6f00u32
        );
        let row = plan_line(&line).expect("crossroads");
        assert!(places_owned(&row));
        for k in OWNED {
            let mut gone = row;
            gone[k] = ABSENT;
            assert!(!places_owned(&gone), "pack {k}");
        }
        // Spell and late art may be left out by budget, the owned packs never: a zero
        // budget still places all four.
        let poor = Room { budgets: [0, 0], retired: None, ..parse_room(&line).unwrap() };
        let row = poor.plan(COVERAGE).expect("owned packs still fit");
        assert!(places_owned(&row) && row[SPELL] == ABSENT && row[LATE] == ABSENT);
    }

    /// Crossroads_ShamanTemple (scene 1) of the full-feature cook of 16 December, with the five corpses: one
    /// sector short at the cooked 45,240 B arena, so the plan grows the coverage arena to the smallest size at which
    /// it gains that sector (its own bank plus 15 sectors) and plans every room again there. A word less has no plan.
    #[test]
    fn the_coverage_arena_grows_to_the_tightest_rooms_sector() {
        let shaman = "2149412608 351916 15160 0 14 0 - 15 3 3 12 6 11 6 4 7 5884 6912 7276 6256 12960 8304 16436 6236 1364";
        let largest = "2149412608 351452 45240 2048 16 1 - 15 3 3 12 6 11 6 4 7 5884 2756 12960 8304 16436 6236 7704 1468 4152";
        let room = parse_room(shaman).unwrap();
        assert!(room.plan(45240).is_none());
        let planned = plan(&format!("banks 2 45240\n{shaman}\n{largest}")).expect("grown arena");
        assert_eq!(planned.coverage, room.coverage_used + 15 * SECTOR);
        assert_eq!(planned.coverage, 45880);
        assert!(room.plan(planned.coverage - 4).is_none());
        assert_eq!(planned.rows[0], room.plan(planned.coverage).unwrap());
        assert_eq!(planned.rows[1], parse_room(largest).unwrap().plan(planned.coverage).unwrap());
        assert!(planned.source().starts_with("(45880, [["));
        // The cooked figure must still be the rows' largest bank: under it, over it, or past the ceiling is refused.
        assert!(plan(&format!("banks 2 45236\n{shaman}\n{largest}")).is_err());
        assert!(plan(&format!("banks 2 45880\n{shaman}\n{largest}")).is_err());
        let huge = largest.replace(" 45240 ", " 83704 ");
        assert!(plan(&format!("banks 2 83704\n{shaman}\n{huge}")).is_err());
        // A room that places at no arena up to the ceiling is named.
        let full = shaman.replace("351916", "423936");
        assert_eq!(
            plan(&format!("banks 2 45240\n{full}\n{largest}")).expect_err("no arena"),
            "scene 0: no safe placement"
        );
    }
}
