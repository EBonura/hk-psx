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
//!
//! A floor several hops below the take-off is often out of the search's reach although the chain itself climbs out of it:
//! the y 58.39 floor 31b starts on, five hops under d31b-h010 (a knockdown there aborted walk-new-game-to-hornet on kdfix
//! disc 7e9c1c65a85e, 12-05). For such a floor the way back is the chain's own (`chain_route`): from the latest earlier
//! loop that knows the floor (it takes off from it, or has a block for it), the fragment's lines again up to this loop,
//! with the copied loops renamed. `--only NAME,...` gives new blocks to the named loops alone and copies the rest as they
//! are, so one section of a fragment is regenerated without searching the whole room again.

use std::path::PathBuf;

use crate::hop::Floor;
use crate::{load_edges, load_hazards, search, set_hazards, standing, units, walk_lines, Edge, EXPAND_LIMIT};

/// States a search for the way back from a chain floor may expand: the first try is the miss recoveries' budget, the
/// second allows a climb through the whole room.
const QUICK: usize = 1_500;
const FULL: usize = 60_000;

fn usage() -> String {
    "usage: hk-walkplan recover SCENE FILE [--open X0,Y0,X1,Y1]... [--only NAME,...]".to_string()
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
    let mut only: Vec<String> = Vec::new();
    let mut it = rest.iter();
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--open" => {
                let b: Vec<f64> = it.next().ok_or_else(usage)?.split(',').filter_map(|v| v.parse().ok()).collect();
                open.push(<[f64; 4]>::try_from(b).map_err(|_| usage())?);
            }
            "--only" => only.extend(it.next().ok_or_else(usage)?.split(',').map(str::to_string)),
            _ => return Err(usage()),
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let edges: Vec<Edge> = load_edges(&root, scene, &open)?;
    set_hazards(load_hazards(&root, scene)?);
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let out = recover(&edges, &lines, &only)?;
    std::fs::write(file, out.join("\n") + "\n").map_err(|e| format!("{file}: {e}"))?;
    Ok(())
}

fn recover(edges: &[Edge], lines: &[String], only: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    // The loops written so far, for the chain's own way back (`chain_route`).
    let mut written: Vec<Written> = Vec::new();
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
                let selected = only.is_empty() || only.iter().any(|o| o == name);
                let (lines, home, bare) = rewrite(edges, name, &lines[i..=end], now, landing, &chain, selected, &out, &written)?;
                written.push(Written { name: name.to_string(), home, start: out.len(), bare });
                out.extend(lines);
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
#[allow(clippy::too_many_arguments)]
fn rewrite(
    edges: &[Edge],
    name: &str,
    block: &[String],
    home: Option<Floor>,
    landing: Option<Floor>,
    chain: &[Floor],
    selected: bool,
    out: &[String],
    written: &[Written],
) -> Result<(Vec<String>, Option<Floor>, Option<u32>), String> {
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
        return Ok((block.to_vec(), None, None));
    };
    let Ok(stand) = standing(edges, x, home.y) else { return Ok((block.to_vec(), None, None)) };
    let home = Floor::of(edges, stand);
    if !selected {
        return Ok((block.to_vec(), Some(home), None));
    }
    let known: Vec<(f64, f64, f64)> = body.iter().filter(|l| l.starts_with("if ")).flat_map(|l| block_floors(l)).collect();
    // Floors the search found no way back from, for the chain's own route.
    let mut unreached: Vec<(Floor, &str)> = Vec::new();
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
            unreached.push((*floor, kind));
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
    // The chain's own way back, one block for each earlier loop that knows some of the floors left.
    let mut routes: Vec<(usize, Vec<(Floor, &str)>)> = Vec::new();
    for (floor, kind) in unreached {
        match chain_from(&floor, out, written) {
            Some(from) => match routes.iter_mut().find(|r| r.0 == from) {
                Some(r) => r.1.push((floor, kind)),
                None => routes.push((from, vec![(floor, kind)])),
            },
            None => eprintln!("{name}: no way back from {kind} at y {:.2} (x {:.1} to {:.1})", floor.y, floor.lo, floor.hi),
        }
    }
    // The loop's time limit without chain routes: what a copy of it in a later chain route keeps.
    let limit = |extra: u32| {
        let words: Vec<&str> = block[0].split_whitespace().collect();
        let at = words.iter().rposition(|w| *w == "timeout")?;
        Some(words.get(at + 1)?.parse::<u32>().ok()? + extra)
    };
    let bare = limit(blocks.iter().map(|b| b.2).max().unwrap_or(0));
    for (from, floors) in routes {
        let width = edges.iter().flat_map(|e| [units(e[0]), units(e[2])]).fold(f64::MIN, f64::max)
            - edges.iter().flat_map(|e| [units(e[0]), units(e[2])]).fold(f64::MAX, f64::min);
        let (lines, ticks) = chain_route(name, &floors, &out[written[from].start..], &written[from].name, width, written)?;
        let top = floors.iter().map(|f| f.0.y).fold(f64::MIN, f64::max);
        eprintln!("{name}: {} floor(s) back by the chain from {}, {ticks} ticks at most", floors.len(), written[from].name);
        blocks.push((lines, top, ticks));
    }
    // Highest floor first: a fall during one block's climb is met by the block of a lower floor in the same pass.
    blocks.sort_by(|a, b| b.1.total_cmp(&a.1));
    let longest = blocks.iter().map(|b| b.2).max().unwrap_or(0);
    let mut head = block[0].clone();
    if let (true, Some(wanted)) = (longest > 0, limit(longest)) {
        head = with_timeout(&head, wanted);
    }
    let mut out = vec![head];
    for (lines, ..) in blocks {
        out.extend(lines);
    }
    out.extend(hop.iter().cloned());
    out.push(block[block.len() - 1].clone());
    Ok((out, Some(home), bare))
}

/// A `loop` line with another time limit.
fn with_timeout(line: &str, timeout: u32) -> String {
    let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
    match words.iter().rposition(|w| *w == "timeout") {
        Some(at) => format!("{} timeout {timeout}", words[..at].join(" ")),
        None => line.to_string(),
    }
}

/// A loop already written: its name, the floor it takes off from and its first line in the output.
struct Written {
    name: String,
    home: Option<Floor>,
    start: usize,
    /// Its time limit without the chain routes it was given (they are not copied with it).
    bare: Option<u32>,
}

/// The comment of a block that is the chain's own way back.
const BY_CHAIN: &str = "by the chain from";

/// Every floor a recovery block is for, from its comment (a chain route names several).
fn block_floors(line: &str) -> Vec<(f64, f64, f64)> {
    line.split("back from the floor at y ").skip(1).filter_map(|tail| block_floor(&format!("back from the floor at y {tail}"))).collect()
}

/// The latest written loop that knows `floor`: it takes off from it, or one of its own blocks (not a chain route) is for it.
fn chain_from(floor: &Floor, out: &[String], written: &[Written]) -> Option<usize> {
    written.iter().enumerate().rev().find_map(|(i, w)| {
        let end = written.get(i + 1).map_or(out.len(), |n| n.start);
        let takes_off = w.home.is_some_and(|h| same(floor, (h.y, h.lo, h.hi)));
        let lines = &out[w.start..end];
        // Its own blocks only: a chain route, and the blocks copied inside one, are not copied with it.
        let mut own: Vec<(f64, f64, f64)> = Vec::new();
        let mut k = 0;
        while k < lines.len() {
            if lines[k].starts_with("if ") && lines[k].contains(BY_CHAIN) {
                k = closing(lines, k).map_or(lines.len(), |e| e + 1);
                continue;
            }
            if lines[k].starts_with("if ") {
                own.extend(block_floors(&lines[k]));
            }
            k += 1;
        }
        (takes_off || own.into_iter().any(|k| same(floor, k))).then_some(i)
    })
}

/// The most ticks one line of a fragment can take once host/hk-build/walk.rs has expanded it, for a line outside any loop
/// (a loop is bounded by its own `timeout`). The macros' figures are the sums of the time limits of their expansion,
/// compiled from the forms Fungus1_31's fragments use (hk-psx-build walk, 12-05): `clear` 46,680, `fight 4` 12,640,
/// `guard 2` 2,080, `snipe` 920, `strike` 560, `retreat` 536, `heal` 480. A walk holds toward its goal with a limit
/// of 300 + 40 per unit of the distance (at least 8), once each way; here the distance is at most the room's `width`.
fn line_ticks(words: &[&str], width: f64) -> Result<u32, String> {
    let walk = 2 * (300 + (40.0 * width.max(8.0)) as u32);
    let count = |at: usize, default: u32| words.get(at).and_then(|n| n.parse::<u32>().ok()).unwrap_or(default);
    if let Some(at) = words.iter().position(|w| *w == "timeout") {
        return Ok(count(at + 1, 0));
    }
    Ok(match words {
        [] | ["end"] | ["if", ..] => 0,
        ["wait", n] => n.parse().unwrap_or(0),
        ["hold" | "press", _, "for", n, ..] => n.parse().unwrap_or(0),
        ["walk", ..] => walk,
        ["stand", ..] => walk + 600,
        ["drop", ..] => walk + 600,
        ["at", ..] => 900,
        ["clear", ..] => 46_680,
        ["fight", ..] => 3_160 * count(1, 4),
        ["guard", ..] => 1_040 * count(1, 2),
        ["snipe"] => 920,
        ["strike"] => 560,
        ["retreat", ..] => 536,
        ["heal"] => 480,
        _ => return Err(format!("no tick bound for `{}` in a chain route", words.join(" "))),
    })
}

/// A block that walks the fragment again from an earlier loop (`lines` from that loop's first line up to this loop): the
/// copied loops are renamed for this one, and chain routes inside them are left out (each is copied anew where needed).
/// Its ticks at most: a copied loop's time limit, and `line_ticks` of every line outside the copied loops. The gate
/// stops a loop the moment its time limit runs out, in the middle of a pass too (a 400-tick pass of a loop with a
/// 100-tick limit aborted at 100, 12-05), so the loop this block sits in needs all of them.
fn chain_route(
    name: &str,
    floors: &[(Floor, &str)],
    lines: &[String],
    from: &str,
    width: f64,
    written: &[Written],
) -> Result<(Vec<String>, u32), String> {
    let q = |v: f64| (v * 65536.0).round() as i64;
    let cond: Vec<String> = floors.iter().map(|(f, _)| format!("({})", f.expr(&q))).collect();
    let named: Vec<String> = floors.iter().map(|(f, kind)| format!("back from the floor at y {:.2} (x {:.1} to {:.1}), {kind}", f.y, f.lo, f.hi)).collect();
    let mut route = vec![format!("if expr {}   # {name}: {}, {BY_CHAIN} {from}", cond.join(" || "), named.join("; "))];
    let mut ticks = 0u32;
    // Lines left of the loop being copied, when inside one: its own limit bounds them.
    let mut inside = 0usize;
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        if line.starts_with("if ") && line.contains(BY_CHAIN) {
            let next = closing(lines, i).map_or(lines.len(), |e| e + 1);
            inside = inside.saturating_sub(next - i);
            i = next;
            continue;
        }
        // A copied loop that was given chain routes keeps the time limit it had without them.
        let bare = match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["loop", copied, ..] => written.iter().find(|w| w.name == *copied).and_then(|w| w.bare),
            _ => None,
        };
        let line = &bare.map_or_else(|| line.clone(), |t| with_timeout(line, t));
        let words: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        if inside == 0 {
            ticks += line_ticks(&words, width)?;
        }
        match words.first() {
            Some(&"loop") if inside == 0 => inside = closing(lines, i).map_or(lines.len(), |e| e - i),
            _ if inside > 0 => inside -= 1,
            _ => {}
        }
        match words.as_slice() {
            // One loop can get routes from several earlier loops whose fragments overlap: the source keeps the copies apart.
            ["loop", copied, rest @ ..] => route.push(format!("loop {copied}-for-{name}-via-{from} {}", rest.join(" "))),
            _ => route.push(line.clone()),
        }
        i += 1;
    }
    route.push("end".to_string());
    Ok((route, ticks))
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

    fn floor(y: f64, lo: f64, hi: f64) -> Floor {
        Floor { y, lo, hi, on: hk_sim::Player::spawn(0, 0) }
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    #[test]
    fn a_chain_route_replays_the_fragment_from_the_loop_that_knows_the_floor() {
        let out = lines(
            "loop a until expr A max 3 timeout 900\n\
             if expr F   # a: back from the floor at y 58.39 (x 2.3 to 29.2)\n\
             walk 4.60\n\
             end\n\
             walk 4.17   # take-off\n\
             end\n\
             clear b-arc 9.0 72.0\n\
             loop b until expr B max 6 timeout 1800\n\
             if expr G   # b: back from the floor at y 63.01 (x 3.9 to 5.7), a chain floor; back from the floor at y 50.00 (x 1.0 to 2.0), a fall floor, by the chain from z\n\
             if expr H   # z: back from the floor at y 58.39 (x 2.2 to 24.0)\n\
             walk 1.0\n\
             end\n\
             end\n\
             walk 3.25   # take-off\n\
             end\n\
             wait until HK_WALK_READY == 1 timeout 300",
        );
        let written = [
            Written { name: "a".into(), home: Some(floor(63.01, 3.9, 5.7)), start: 0, bare: None },
            Written { name: "b".into(), home: Some(floor(67.4, 3.2, 3.3)), start: 7, bare: Some(1200) },
        ];
        // b knows 58.39 only inside a chain route (copied from z), which never counts: a knows the floor.
        assert_eq!(chain_from(&floor(58.39, 2.2, 24.0), &out, &written), Some(0));
        assert_eq!(chain_from(&floor(63.01, 4.0, 5.0), &out, &written), Some(0));
        assert_eq!(chain_from(&floor(40.0, 1.0, 2.0), &out, &written), None);
        let (route, ticks) = chain_route("c", &[(floor(58.39, 2.2, 24.0), "a chain floor")], &out, "a", 10.0, &written).unwrap();
        assert!(route[0].contains("# c: back from the floor at y 58.39 (x 2.2 to 24.0), a chain floor, by the chain from a"), "{route:?}");
        assert_eq!(block_floors(&route[0]), vec![(58.39, 2.2, 24.0)]);
        assert_eq!(route.iter().filter(|l| l.starts_with("loop a-for-c-via-a until") || l.starts_with("loop b-for-c-via-a until")).count(), 2, "{route:?}");
        assert!(!route.iter().any(|l| l.contains("by the chain from z")), "a chain route is never copied: {route:?}");
        assert_eq!(route.last().map(String::as_str), Some("end"));
        // The two loops at their limits (b's without its chain route), the clear's bound and the last wait.
        assert!(route.iter().any(|l| l == "loop b-for-c-via-a until expr B max 6 timeout 1200"), "{route:?}");
        assert_eq!(ticks, 900 + 46_680 + 1200 + 300);
        // A second route for the same loop from a later source copies b again under another name (one walk, no duplicate block).
        let (later, _) = chain_route("c", &[(floor(63.01, 4.0, 5.0), "a chain floor")], &out[7..], "b", 10.0, &written).unwrap();
        assert!(later.iter().any(|l| l.starts_with("loop b-for-c-via-b until")), "{later:?}");
        assert!(!later.iter().any(|l| route.contains(l) && l.starts_with("loop ")), "{later:?}");
        assert!(chain_route("c", &[(floor(58.39, 2.2, 24.0), "a chain floor")], &lines("jump 3"), "a", 10.0, &written).is_err());
    }

    #[test]
    fn the_landing_is_read_from_the_loop_condition() {
        let line = "loop a until expr (abs(i32(HK_PLAYER_X) - 1858601) <= 58982) && abs(i32(HK_PLAYER_Y) - 2536899) <= 19661 max 3 timeout 900";
        assert!((after(line, "abs(i32(HK_PLAYER_X) - ").unwrap() - 28.36).abs() < 0.01);
        assert!((after(line, "abs(i32(HK_PLAYER_Y) - ").unwrap() - 38.71).abs() < 0.01);
    }
}
