//! `hk-walkplan recover SCENE FILE [--open X0,Y0,X1,Y1]...`: gives every retry loop of a planned fragment a way back from
//! each floor of the chain below its take-off, and rewrites the fragment in place. The hops themselves are not touched.
//!
//! `hop::misses` names the floors one disturbance can put the Knight on (a hit at the take-off, a recoil in the air). A
//! room with foes that shoot (Fungus1_31's Obbles) does worse: a hit throws him off the landing, the recovery from that
//! floor is hit in turn, and he ends two or three floors lower, on a floor no block of the loop names (2026-12-01: after
//! d31a-h009 he fell from y 34.39 to 23.31 and, in that floor's recovery, on to 11.39, where the loop walked into a wall).
//! Every floor the chain has stood on before the hop is a floor such a fall can end on, and the room's own search finds
//! the way up from it. So is every floor a fall from near the take-off reaches (`fall_floors`), whether or not the chain
//! stood on it. The blocks are ordered from the highest floor down, so a fall in the middle of one recovery is met
//! by the block of the floor it ends on in the same pass. A loop whose new recoveries are long gets their ticks added to
//! its time limit.

use std::path::PathBuf;

use crate::hop::Floor;
use crate::{load_edges, load_hazards, search, set_hazards, standing, units, walk_lines, Edge, EXPAND_LIMIT};

/// States a search for the way back from a chain floor may expand: the first try is the miss recoveries' budget, the
/// second allows a climb through the whole room.
const QUICK: usize = 1_500;
const FULL: usize = 60_000;

fn usage() -> String {
    "usage: hk-walkplan recover SCENE FILE [--open X0,Y0,X1,Y1]...".to_string()
}

/// A number after `key` in a gate expression such as `abs(i32(HK_PLAYER_Y) - 2536899)`.
fn after(text: &str, key: &str) -> Option<f64> {
    let at = text.find(key)? + key.len();
    let digits: String = text[at..].chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    digits.parse::<f64>().ok().map(|v| v / 65536.0)
}

/// The floor a recovery block is for, from its comment (`back from the floor at y Y (x LO to HI)`).
fn block_floor(line: &str) -> Option<(f64, f64, f64)> {
    let tail = line.split("back from the floor at y ").nth(1)?;
    let words: Vec<&str> = tail.split(|c: char| c.is_whitespace() || c == '(' || c == ')').filter(|w| !w.is_empty()).collect();
    match words.as_slice() {
        [y, "x", lo, "to", hi, ..] => Some((y.parse().ok()?, lo.parse().ok()?, hi.parse().ok()?)),
        _ => None,
    }
}

fn same(f: &Floor, (y, lo, hi): (f64, f64, f64)) -> bool {
    (f.y - y).abs() < 0.3 && f.lo <= hi + 0.1 && lo <= f.hi + 0.1
}

/// Index of the `end` closing the block opened at `open`.
fn closing(lines: &[String], open: usize) -> Result<usize, String> {
    let mut depth = 0;
    for (i, line) in lines.iter().enumerate().skip(open) {
        let word = line.split_whitespace().next().unwrap_or("");
        if word == "loop" || word == "if" {
            depth += 1;
        } else if word == "end" {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    Err(format!("line {}: block never closed", open + 1))
}

/// How far either side of a take-off a knock-off is looked for (a hit's recoil and the drift of the fall), and the step
/// of the samples across it, world units.
const FALL_REACH: f64 = 6.0;
const FALL_STEP: f64 = 0.5;
const FALL_WIDTH: f64 = 0.8;

/// Every floor a fall from near a take-off can end on: the first floor under each sample across FALL_REACH either side
/// of `x` at the take-off's height, then, again and again, the first floor under each end of a floor found. A knock-off
/// in Fungus1_31's 31b dropped the Knight from d31b-h010 to the floor at y 58.39, which neither the chain nor
/// `hop::misses` names (kdfix disc 7e9c1c65a85e, 12-05), and its loop had no way back.
fn fall_floors(edges: &[Edge], home: &Floor, x: f64) -> Vec<Floor> {
    let mut found: Vec<Floor> = Vec::new();
    let samples = (2.0 * FALL_REACH / FALL_STEP) as i32;
    let mut queue: Vec<(f64, f64)> = (0..=samples).map(|i| (x - FALL_REACH + f64::from(i) * FALL_STEP, home.y)).collect();
    while let Some((sx, sy)) = queue.pop() {
        let Ok(on) = standing(edges, sx, sy) else { continue };
        let floor = Floor::of(edges, on);
        // A sliver narrower than FALL_WIDTH is a wall's corner or a slope's step the fall brushed, not a floor he stays on.
        if floor.y > home.y - 0.3 || floor.hi - floor.lo < FALL_WIDTH || found.iter().any(|f| same(f, (floor.y, floor.lo, floor.hi))) {
            continue;
        }
        queue.push((floor.lo - 0.6, floor.y));
        queue.push((floor.hi + 0.6, floor.y));
        found.push(floor);
    }
    found
}

/// The recovery blocks a fragment's loop gains: (block lines, its floor's y, ticks of the way back).
type Block = (Vec<String>, f64, u32);

pub fn run(args: &[String]) -> Result<(), String> {
    let [scene, file, rest @ ..] = args else { return Err(usage()) };
    let mut open = Vec::new();
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--open" => {
                let b: Vec<f64> = it.next().ok_or_else(usage)?.split(',').filter_map(|v| v.parse().ok()).collect();
                open.push(<[f64; 4]>::try_from(b).map_err(|_| usage())?);
            }
            _ => return Err(usage()),
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let edges: Vec<Edge> = load_edges(&root, scene, &open)?;
    set_hazards(load_hazards(&root, scene)?);
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let out = recover(&edges, &lines)?;
    std::fs::write(file, out.join("\n") + "\n").map_err(|e| format!("{file}: {e}"))?;
    Ok(())
}

fn recover(edges: &[Edge], lines: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    // The floors the chain has stood on so far, and the one it stands on now.
    let mut chain: Vec<Floor> = Vec::new();
    let mut now: Option<Floor> = None;
    let note = |floor: Floor, chain: &mut Vec<Floor>| {
        if !chain.iter().any(|f| same(f, (floor.y, floor.lo, floor.hi))) {
            chain.push(floor);
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        match words.as_slice() {
            ["at" | "drop", x, y] => {
                if let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>()) {
                    if let Ok(on) = standing(edges, x, y) {
                        let floor = Floor::of(edges, on);
                        note(floor, &mut chain);
                        now = Some(floor);
                    }
                }
            }
            ["if", ..] => {
                let end = closing(lines, i)?;
                out.extend(lines[i..=end].iter().cloned());
                i = end + 1;
                continue;
            }
            ["loop", name, "until", ..] => {
                let end = closing(lines, i)?;
                let (ex, ey) = (after(line, "abs(i32(HK_PLAYER_X) - "), after(line, "abs(i32(HK_PLAYER_Y) - "));
                let landing = match (ex, ey) {
                    (Some(x), Some(y)) => standing(edges, x, y).ok().map(|p| Floor::of(edges, p)),
                    _ => None,
                };
                out.extend(rewrite(edges, name, &lines[i..=end], now, landing, &chain)?);
                if let Some(floor) = landing {
                    note(floor, &mut chain);
                    now = Some(floor);
                }
                i = end + 1;
                continue;
            }
            _ => {}
        }
        out.push(line.clone());
        i += 1;
    }
    Ok(out)
}

/// One loop (`loop` to its `end`) with recovery blocks from the chain floors it lacks, every block ordered from the highest
/// floor down.
fn rewrite(edges: &[Edge], name: &str, block: &[String], home: Option<Floor>, landing: Option<Floor>, chain: &[Floor]) -> Result<Vec<String>, String> {
    let body = &block[1..block.len() - 1];
    // The body: recovery blocks first, then the hop.
    let mut blocks: Vec<Block> = Vec::new();
    let mut k = 0;
    while k < body.len() && body[k].starts_with("if ") && block_floor(&body[k]).is_some() {
        let end = closing(body, k)?;
        let floor = block_floor(&body[k]).unwrap_or_default();
        blocks.push((body[k..=end].to_vec(), floor.0, 0));
        k = end + 1;
    }
    let hop = &body[k..];
    let take_off = hop.iter().rev().find(|l| l.contains("# take-off")).and_then(|l| {
        let words: Vec<&str> = l.split_whitespace().collect();
        (words.first() == Some(&"walk")).then(|| words.get(1)?.parse::<f64>().ok()).flatten()
    });
    let (Some(home), Some(x)) = (home, take_off) else {
        return Ok(block.to_vec());
    };
    let Ok(stand) = standing(edges, x, home.y) else { return Ok(block.to_vec()) };
    let home = Floor::of(edges, stand);
    let known: Vec<(f64, f64, f64)> = body.iter().filter_map(|l| if l.starts_with("if ") { block_floor(l) } else { None }).collect();
    let falls = fall_floors(edges, &home, x);
    let mut floors: Vec<(Floor, &str)> = chain.iter().map(|f| (*f, "a chain floor")).collect();
    for f in falls {
        if !floors.iter().any(|(g, _)| same(g, (f.y, f.lo, f.hi))) {
            floors.push((f, "a fall floor"));
        }
    }
    for (floor, kind) in &floors {
        let floor = &*floor;
        let covered = same(floor, (home.y, home.lo, home.hi))
            || landing.is_some_and(|t| same(floor, (t.y, t.lo, t.hi)))
            || known.iter().any(|k| same(floor, *k));
        // A fall ends lower, never higher.
        if covered || floor.y > home.y + 0.3 {
            continue;
        }
        let goal = (units(stand.x), units(stand.y));
        let found = [QUICK, FULL].into_iter().find_map(|limit| {
            EXPAND_LIMIT.with(|l| l.set(limit));
            let plan = search(edges, floor.on, goal, 0.5, true);
            EXPAND_LIMIT.with(|l| l.set(400_000));
            plan
        });
        let Some(plan) = found else {
            eprintln!("{name}: no way back from {kind} at y {:.2} (x {:.1} to {:.1})", floor.y, floor.lo, floor.hi);
            continue;
        };
        let q = |v: f64| (v * 65536.0).round() as i64;
        let mut lines = vec![format!(
            "if expr {}   # {name}: back from the floor at y {:.2} (x {:.1} to {:.1}), {kind}",
            floor.expr(&q),
            floor.y,
            floor.lo,
            floor.hi
        )];
        lines.extend(walk_lines(&plan, edges, &floor.on).into_iter().filter(|l| !l.starts_with("at ") && !l.starts_with("wait until y between")));
        lines.push("end".to_string());
        let ticks = plan.nodes[plan.goal].cost;
        eprintln!("{name}: way back from y {:.2} (x {:.1} to {:.1}), {ticks} ticks", floor.y, floor.lo, floor.hi);
        blocks.push((lines, floor.y, ticks));
    }
    // Highest floor first: a fall during one block's climb is met by the block of a lower floor in the same pass.
    blocks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let longest = blocks.iter().map(|b| b.2).max().unwrap_or(0);
    let mut head = block[0].clone();
    if longest > 0 {
        let words: Vec<&str> = head.split_whitespace().collect();
        if let Some(at) = words.iter().rposition(|w| *w == "timeout") {
            if let Some(t) = words.get(at + 1).and_then(|t| t.parse::<u32>().ok()) {
                let wanted = t + longest;
                head = format!("{} timeout {wanted}", words[..at].join(" "));
            }
        }
    }
    let mut out = vec![head];
    for (lines, ..) in blocks {
        out.extend(lines);
    }
    out.extend(hop.iter().cloned());
    out.push(block[block.len() - 1].clone());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_comment_names_its_floor() {
        let line = "if expr x   # d31a-h009: back from the floor at y 23.31 (x 25.9 to 28.5)";
        assert_eq!(block_floor(line), Some((23.31, 25.9, 28.5)));
        let chained = "if expr x   # d31a-h009: back from the floor at y 11.39 (x 26.2 to 28.4), a chain floor";
        assert_eq!(block_floor(chained), Some((11.39, 26.2, 28.4)));
    }

    #[test]
    fn the_landing_is_read_from_the_loop_condition() {
        let line = "loop a until expr (abs(i32(HK_PLAYER_X) - 1858601) <= 58982) && abs(i32(HK_PLAYER_Y) - 2536899) <= 19661 max 3 timeout 900";
        assert!((after(line, "abs(i32(HK_PLAYER_X) - ").unwrap() - 28.36).abs() < 0.01);
        assert!((after(line, "abs(i32(HK_PLAYER_Y) - ").unwrap() - 38.71).abs() < 0.01);
    }
}
