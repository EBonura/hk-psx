//! Walk scripts: a route written as goals, compiled to a `psoxide-gate` journey.
//!
//! A walk script drives the pad from game state, the way hl-psx's chain does, and plays no
//! recorded input. Every step either holds buttons until a RAM word crosses a value
//! (`hold_until`), waits on one (`wait_until`), or presses for a fixed handful of ticks (a
//! single tap or swing; nothing in a walk script is timed through a load or a fight). The gate
//! plays the steps in order, so a walk is a straight line of goals with tolerances: a hold
//! whose condition already holds ends at once, which is what lets a goal be written twice
//! (a dead band) and what makes every goal safe to repeat.
//!
//! One directive a line; `#` starts a comment, and the comment after a directive is its label
//! in the report. Positions are world units (`x 12.5`), converted to the Q16 words the game
//! publishes.
//!
//! ```text
//! name       NAME                        journey id (required, first)
//! title      TEXT                        report title
//! max_ticks  N                           hard stop
//! sym        ALIAS SYMBOL [signed] [units]  another name for a telemetry word (`units`: constants are world units, as for x)
//! wait       N                           N ticks of rest
//! wait       until COND [timeout N]      run until the condition holds
//! press      BUTTONS [for N] [rest N]    tap (3 ticks, no rest unless told)
//! hold       BUTTONS until COND [timeout N]
//! if         COND   ... `end`           the lines between run once, and only when COND holds at the moment the walk reaches the
//!                                        line (the gate's `when`): no time at all when it does not. A recovery that applies only on the
//!                                        floor a miss ended on, or one try of a hop that did not land yet. Same rules as `loop` for the body
//! include    FILE [times N]              the lines of FILE (N times over, for a round of reactions)
//! loop       NAME until COND max N timeout T   ... `end`   the lines between are a block the gate repeats until COND (checked before
//!                                        every pass), at most N passes and T ticks (psoxide-gate 358eae9a "Loops and blocks"); a fight
//!                                        is one round of reactions in a loop instead of N copies. No probe, check, card or reboot inside
//! def        NAME EXPRESSION             name an expression; `$NAME` stands for it in later lines
//! def        NAME blocker-dead SOURCE    the dead bit for one Elder Baldur, e.g. level50:4585
//! hold       BUTTONS for N               hold for N ticks
//! rounds     NAME N ... end              issue the same block N times, preserving every hold and wait, even after victory
//! repeat     N press BUTTONS [for H] [rest R]
//! probe      NAME WORD [WORD...]         checkpoint that reports each word (never passes; hk-walkplan room reads its log lines)
//! show       NAME WORD [WORD...]         checkpoint that records each word and passes (XFAIL: the value is in the report page)
//! check      NAME COND [; COND...]       checkpoint whose conditions must hold
//! needs      intro                       refuse a disc built without the opening movies (no `intro_cook` in its provenance record)
//! needs      dev                         a walk for a development disc only (8 MiB): refused on a shipping disc, and left out of a run there
//! dev        check | show ...            a line that reads what only a development disc counts (HK_WALKER_TREE_TICKS and its like). On
//!                                        a shipping disc it is left out, and the journey's title says how many were; the rest is played
//! sync       poll                        from here on, every wait/hold/press acts on the game's own pad polls (`sync = "poll"`,
//!                                        psoxide-gate 03b72e6f or later) instead of video frames; HK polls once per simulation tick
//! lockstep   off | on                    while sync is poll, every step also holds L3+R3 (waits become holds of those two), which
//!                                        on a dev disc puts the game in the walk lockstep (game/src/input.rs): each gameplay poll is
//!                                        taken by the tick that consumes it, so every reaction reads the state of the tick before it on
//!                                        any layout. On by default; `lockstep off` for a walk that measures frame time (walk-perf-far-*)
//! snapshot                               hand the memory card to the next journey
//! reboot                                 power the console off and on again with the memory card as it stands (a save made earlier
//!                                        in the walk is reloaded from Continue); `HK_SCENE_LOADS` constants after it count from the reload
//! card       FILE [loads N]              boot from tools/cards/FILE (a resume point: a bench save a `snapshot` took);
//!                                        `loads N` takes N off every HK_SCENE_LOADS constant that follows (the loads the card's run had made)
//! raw        TOML                        one verbatim line of step TOML (rare)
//! ```
//!
//! `BUTTONS` are the gate's names joined by `+` (`right+cross`). `COND` is `WORD OP VALUE`,
//! `WORD between LO HI`, `resident MODULE` (e.g. `wait until resident ART_FX timeout 1800`, using the
//! disc build's generated `data/modules.rs`), `title-card EVENT` (e.g. `title-card HORNET`, from the disc build's
//! `data/title_cards.rs`), or `expr EXPRESSION` (an integer expression over guest RAM the gate evaluates, see
//! the emulator's TESTING.md, "Expression conditions"); `OP` is `eq ne lt le gt ge` (or `== != < <= > >=`). `WORD` is
//! `x`, `y`, a `sym` alias, or any `HK_` telemetry symbol. A value on `x` or `y` is in world
//! units and may be fractional; any other value is an integer.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

type Result<T> = std::result::Result<T, String>;

/// One world unit in the Q16 words the game publishes.
const ONE: i64 = 65_536;
/// A hold waits this long for its condition unless the line says otherwise (60 ticks a second).
const DEFAULT_TIMEOUT: u64 = 1_800;

/// How far the Knight walks in one tick (a speed of 8.3 units a second, a tick a sixtieth).
const WALK_PER_TICK: f64 = 0.138;
/// A hold that stops at a floor's end (`fight LO HI`, `retreat LO HI`) stops this far inside it. The walk moves in whole
/// ticks of `WALK_PER_TICK`, so a stop exactly at the bound lets one more step carry the Knight off the ledge (hk-walk
/// 2026-11-15: a landing 0.00006 inside the bound, one step, a 13 unit fall).
const EDGE_BAND: f64 = 0.15;
/// A fight's close on a foe (`fight LO HI`) stops this far inside the floor's end: the hold is let go when the Knight
/// reaches it, and a held walk runs on after that, four steps and more on the catch-up ticks of a busy room (Fungus1_31,
/// 2026-12-04: let go at x 25.80 against a bound of 25.57, he stopped at 26.35, off the ledge that ends at 26.27, and fell
/// eleven units). The same room a step off a volley's line keeps (`DODGE_BAND`).
const CLOSE_BAND: f64 = 0.5;
/// Room kept behind the Knight before a swing on a known floor: a nail hit's recoil carries him about 0.7 units.
const RECOIL_ROOM: f64 = 0.8;
/// How far short of a floor's end a step off a volley's line stops (a held walk overshoots by up to 0.41).
const DODGE_BAND: f64 = 0.5;
/// `stand X` walks in to this far short of X before it taps: a held walk's overshoot (a poll late, plus a catch-up step) is
/// at most three steps, 0.41, so it never carries the Knight past X.
const STAND_APPROACH: f64 = 0.6;
/// `stand X` ends within this of X: half a walk step and a little, so one of the Knight's step positions is always inside.
const STAND_BAND: f64 = 0.07;
/// Rounds of `fight`/`snipe` a `clear` makes at most.
const CLEAR_ROUNDS: u32 = 10;
/// After a hop's pass that missed: the rounds of `clear` played again, and the ticks waited first (`macros`, `retry`).
const RETRY_ROUNDS: u32 = 4;
const RETRY_WAIT: u32 = 30;
/// Waits for a volley to pass a `clear` makes at most (each ends with the volley, a shot's line crossing the
/// Knight, or a multiple of 128 pad polls).
const VOLLEY_WAITS: u32 = 6;
/// Waits for a hop's landing to come clear a `clear` makes at most (each ends as it does or at a multiple of 128 pad
/// polls), the box around the landing a foe must be out of (units either side in x and y), and a buried Moss Walker's
/// `Wake Range` (shared/hk-sim moss_walker.rs `WAKE_RADIUS`, 8.27 units, taken as a box).
const LANDING_WAITS: u32 = 4;
/// Passes of `clear`'s wait for a foe closing in before the hop (each ends at a multiple of 128 gameplay polls).
const CLOSE_WAITS: u32 = 3;
/// Steps the pad poll count off a multiple of 128 before a pass's wait. A pass waits until the next multiple, and the
/// pass after one that ended there would otherwise end at once (12-11: landing passes 2 to 4 of d06b2-h002 took no tick).
const OFF_BOUNDARY: &str = "wait until expr (u32(HK_WALK_POLLS) & 127) != 0 timeout 8";
const LANDING_X: f64 = 2.0;
const LANDING_Y: f64 = 1.5;
const WALKER_WAKE: i64 = 541_983;
/// How far before its take-off a leap lets go of the walk (see `macros`).
const LEAP_EARLY: f64 = 0.3;

/// What the compiled journey boots.
pub struct Setup<'a> {
    pub disc: &'a Path,
    pub symbols: &'a Path,
    /// Where `card FILE` finds its card (`tools/cards`).
    pub cards: &'a Path,
}

#[derive(Clone)]
struct Word {
    symbol: String,
    /// The word is in world units on the script's side (a Q16 position).
    units: bool,
    signed: bool,
    /// Subtracted from every constant compared with it (`card FILE loads N`: a resumed game counts its scene loads from a later start).
    offset: i64,
}

struct Cond {
    word: Word,
    op: &'static str,
    value: i64,
    high: Option<i64>,
    /// An integer expression over guest RAM, evaluated by the gate (`kind = "expr"`); the other fields are unused.
    expr: Option<String>,
}

fn alias_table() -> BTreeMap<String, Word> {
    let mut table = BTreeMap::new();
    // The words the game publishes in world units (Q16): a constant compared with them is in world units too.
    for (alias, symbol) in [
        ("x", "HK_PLAYER_X"),
        ("y", "HK_PLAYER_Y"),
        ("HK_FK_DX", "HK_FK_DX"),
    ] {
        table.insert(
            alias.to_string(),
            Word { symbol: symbol.to_string(), units: true, signed: true, offset: 0 },
        );
    }
    table
}

fn operator(text: &str) -> Option<&'static str> {
    Some(match text {
        "eq" | "==" | "=" => "eq",
        "ne" | "!=" => "ne",
        "lt" | "<" => "lt",
        "le" | "<=" => "le",
        "gt" | ">" => "gt",
        "ge" | ">=" => "ge",
        "between" => "between",
        _ => return None,
    })
}

/// A value as the gate wants it: world units become Q16, anything else stays an integer.
fn value(text: &str, units: bool) -> Result<i64> {
    if units {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let whole: i64 = whole.parse().map_err(|_| format!("bad number `{text}`"))?;
        let mut scaled = whole * ONE;
        if !fraction.is_empty() {
            let numerator: i64 = fraction.parse().map_err(|_| format!("bad number `{text}`"))?;
            let denominator = 10i64.pow(fraction.len() as u32);
            scaled += (numerator * ONE + denominator / 2) / denominator;
        }
        Ok(if negative { -scaled } else { scaled })
    } else {
        text.replace('_', "").parse().map_err(|_| format!("bad number `{text}`"))
    }
}

/// `HK_SIM_TICKS` is published once per simulated frame, and a frame can consume more than one
/// input sample, so it can step by two or more between pad polls. A condition on its exact value
/// or on a modulus of it (`== N`, `& 7`, `% 8`) can therefore be skipped for as long as a hold
/// lasts (walk-new-game-to-hornet aborted on one). `HK_WALK_POLLS` advances once per poll, and a
/// threshold (`>=`) cannot be skipped.
///
/// `HK_INPUT_POLLS` counts scene-load polls too, which run on the VBlank clock, so a pass count or
/// cap on it lands on another tick on every layout: walk conditions use `HK_WALK_POLLS` (gameplay
/// polls only, dev discs) instead.
fn refuse_exact_counter(expression: &str) -> Result<()> {
    if expression.contains("HK_INPUT_POLLS") {
        return Err("HK_INPUT_POLLS counts load polls, which differ per layout: use HK_WALK_POLLS in a walk condition".into());
    }
    let mut rest = expression;
    while let Some(at) = rest.find("HK_SIM_TICKS") {
        rest = &rest[at + "HK_SIM_TICKS".len()..];
        let after = rest.trim_start_matches([' ', ')']).trim_start();
        if after.starts_with("==") || after.starts_with('%') || (after.starts_with('&') && !after.starts_with("&&")) {
            return Err("HK_SIM_TICKS can step by more than one between polls: test a threshold (>=) or use HK_WALK_POLLS, not == or a modulus".into());
        }
    }
    Ok(())
}

/// host/code_modules.py emits the numbered IDs immediately after CODE_MODULES.
/// Only those MODULE_COUNT entries are flags. Later usize constants are sizes and chunk counts.
fn resident_expr(table: &str, module: &str) -> Result<String> {
    let mut lines = table.lines();
    let count = lines.find_map(|s| s.strip_prefix("pub const MODULE_COUNT:usize="))
        .and_then(|s| s.strip_suffix(';')?.parse::<usize>().ok())
        .filter(|n| (1..=64).contains(n))
        .ok_or("missing or invalid MODULE_COUNT for HK_MODULE_RESIDENT")?;
    lines.find(|s| s.starts_with("pub const CODE_MODULES:usize=")).ok_or("missing CODE_MODULES")?;
    let mut found = None;
    for id in 0..count {
        let (name, value) = lines.next().and_then(|s| s.strip_prefix("pub const ")?.strip_suffix(';')?.split_once(":usize="))
            .ok_or_else(|| format!("missing module ID {id}"))?;
        if value.parse::<usize>() != Ok(id) {
            return Err(format!("bad module ID for {name}, expected {id}"));
        }
        if name == module && found.replace(id).is_some() {
            return Err(format!("duplicate module {module}"));
        }
    }
    let id = found.ok_or_else(|| format!("unknown module {module}"))?;
    // The guest publishes a little-endian psx_math::Mask64.
    let mask = 1u8 << (id % 8);
    Ok(format!("(u8(HK_MODULE_RESIDENT + {}) & {mask}) == {mask}", id / 8))
}

/// host/title_cards.py numbers areas before bosses. Adding an area can renumber every boss.
/// title_card::show publishes index + 1 (0 is unset and 255 is the item banner).
fn title_card_id(table: &str, event: &str) -> Result<u8> {
    let prefix = format!("pub const {event}:u8=");
    let mut matches = table.lines().filter_map(|line| line.strip_prefix(&prefix));
    let index = matches.next().and_then(|v| v.strip_suffix(';')?.parse::<u8>().ok())
        .filter(|&v| v < 254).ok_or_else(|| format!("unknown or invalid title card {event}"))?;
    if matches.next().is_some() {
        return Err(format!("duplicate title card {event}"));
    }
    Ok(index + 1)
}

fn parse_cond(tokens: &[&str], words: &BTreeMap<String, Word>) -> Result<Cond> {
    if let ["title-card", args @ ..] = tokens {
        let [event] = args else { return Err("title-card takes one event name".into()) };
        let path = crate::root().join("data/title_cards.rs");
        let table = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let id = title_card_id(&table, event).map_err(|e| format!("{}: {e}", path.display()))?;
        return parse_cond(&["expr", &format!("u32(HK_TITLE_CARD) == {id}")], words);
    }
    if let ["resident", args @ ..] = tokens {
        let [module] = args else { return Err("resident takes one module name".into()) };
        let path = crate::root().join("data/modules.rs");
        let table = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let expr = resident_expr(&table, module).map_err(|e| format!("{}: {e}", path.display()))?;
        return parse_cond(&["expr", &expr], words);
    }
    if let ["expr", rest @ ..] = tokens {
        if rest.is_empty() {
            return Err("expr takes an expression".into());
        }
        let expression = rest.join(" ");
        refuse_exact_counter(&expression)?;
        let word = Word { symbol: String::new(), units: false, signed: false, offset: 0 };
        return Ok(Cond { word, op: "", value: 0, high: None, expr: Some(expression) });
    }
    let [name, op, rest @ ..] = tokens else {
        return Err(format!("a condition is WORD OP VALUE, got `{}`", tokens.join(" ")));
    };
    let word = words.get(*name).cloned().unwrap_or_else(|| Word {
        symbol: name.to_string(),
        units: false,
        signed: false,
        offset: 0,
    });
    let op = operator(op).ok_or(format!("unknown operator `{op}`"))?;
    let (low, high) = match (op, rest) {
        ("between", [low, high]) => (value(low, word.units)?, Some(value(high, word.units)?)),
        ("between", _) => return Err("between takes LO HI".into()),
        (_, [one]) => (value(one, word.units)?, None),
        _ => return Err(format!("`{}` takes one value", op)),
    };
    let (low, high) = (low - word.offset, high.map(|h| h - word.offset));
    let signed = word.signed || low < 0 || high.is_some_and(|h| h < 0);
    Ok(Cond { word: Word { signed, ..word }, op, value: low, high, expr: None })
}

/// Why `disc` carries no opening movies, when its provenance record says so: the record of a build with
/// them has an `intro_cook` entry (disc.rs `provenance_base`). None when it has them, or when there is no
/// record to read (a disc that was not built here is taken as it is).
fn lacks_intro(disc: &Path) -> Option<String> {
    let record = disc.with_extension("provenance.json");
    let text = std::fs::read_to_string(&record).ok()?;
    if text.contains("\"intro_cook\"") {
        None
    } else {
        Some(format!("{} has no intro_cook, so the disc was built without the opening movies", record.display()))
    }
}

/// A word every development disc publishes and no shipping disc does (game/src/enemies.rs, feature `dev-ram-8m`).
const DEVELOPMENT_WORD: &str = "HK_WALKER_TREE_TICKS";

/// Whether the disc with the link map `symbols` is a development one. A map that cannot be read is taken for one, so
/// nothing is left out of a walk unless the disc is known to lack it.
pub fn development(symbols: &Path) -> bool {
    std::fs::read_to_string(symbols).map_or(true, |map| map.contains(DEVELOPMENT_WORD))
}

/// Whether the script says `needs dev`.
pub fn needs_development(text: &str) -> bool {
    text.lines().any(|l| l.split('#').next().unwrap_or("").split_whitespace().eq(["needs", "dev"]))
}

/// The script with its `dev` lines played (`development`) or blank, and how many were left out. Only what judges or
/// reports may be one: the pad gets the same presses on every disc.
fn development_lines(text: &str, development: bool) -> Result<(String, usize)> {
    let (mut out, mut left_out) = (String::new(), 0);
    for (index, line) in text.lines().enumerate() {
        match line.trim_start().strip_prefix("dev ").map(str::trim_start) {
            None => out.push_str(line),
            Some(rest) if !(rest.starts_with("check ") || rest.starts_with("show ")) => {
                return Err(format!("line {}: dev check ... | dev show ...", index + 1));
            }
            Some(rest) if development => out.push_str(rest),
            Some(_) => left_out += 1,
        }
        out.push('\n');
    }
    Ok((out, left_out))
}

/// `HK_INPUT_PENDING` at a pad poll in the steady state of the input queue: one sample in flight (the sample
/// the previous poll queued, not yet consumed). The simulation can trail the polls by a frame or two (a long
/// frame, a load), so the position read at a poll is older by every sample beyond that one; a hold that
/// releases on the stale read stops that many ticks late, and the same walk on another disc or boot phase
/// lands a fraction of a unit apart, where a take-off from the end of a ledge has a tenth of a unit to spare.
const SIM_CAUGHT_UP: u32 = 1;

/// The Knight's x travel per consumed sample while a direction is held (Q16): 0.138 of a unit, constant at
/// walking and in the air alike (the tick log of the Crossroads and Greenpath walks shows 9065 on every tick).
const STEP_Q16: i64 = 9065;

/// The condition of a poll-synchronous `hold ... until` on the Knight's position word, made independent of how far
/// the simulation trails the polls. A walk to an x (`ge` with right held, `le` with left held) reads the x the
/// Knight has once the queued samples are consumed: the stale read plus (minus) one `STEP_Q16` for every
/// sample beyond `SIM_CAUGHT_UP` still waiting, so the release lands on the same input sample on every disc.
/// Any other position condition needs the queue at `SIM_CAUGHT_UP` to count; other words are returned as they are.
fn settled(cond: Cond) -> Cond {
    let position = |text: &str| text.contains("HK_PLAYER_X") || text.contains("HK_PLAYER_Y");
    let guard = format!("u32(HK_INPUT_PENDING) == {SIM_CAUGHT_UP}");
    // An `expr` hold is a reaction (leave a volley's line, get out of a gas cloud): it ends at once when there is
    // nothing to react to, and waiting for the queue would delay it; it is left as written.
    if cond.expr.is_some() || !position(&cond.word.symbol) {
        return cond;
    }
    let word = if cond.word.signed { format!("i32({})", cond.word.symbol) } else { format!("u32({})", cond.word.symbol) };
    let behind = format!("(i32(HK_INPUT_PENDING) - {SIM_CAUGHT_UP}) * {STEP_Q16}");
    let expr = match (cond.op, cond.high, cond.word.symbol.as_str()) {
        ("ge" | "gt", None, "HK_PLAYER_X") => {
            format!("{word} + {behind} {} {}", if cond.op == "ge" { ">=" } else { ">" }, cond.value)
        }
        ("le" | "lt", None, "HK_PLAYER_X") => {
            format!("{word} - {behind} {} {}", if cond.op == "le" { "<=" } else { "<" }, cond.value)
        }
        ("between", Some(high), _) => format!("{word} >= {} && {word} <= {high} && {guard}", cond.value),
        (op, _, _) => {
            let op = match op {
                "eq" => "==",
                "ne" => "!=",
                "lt" => "<",
                "le" => "<=",
                "gt" => ">",
                _ => ">=",
            };
            format!("{word} {op} {} && {guard}", cond.value)
        }
    };
    Cond { expr: Some(expr), ..cond }
}

fn write_cond(out: &mut String, table: &str, cond: &Cond, note: Option<&str>) {
    if let Some(expr) = &cond.expr {
        let _ = writeln!(out, "[{table}]\nkind = \"expr\"\nexpr = \"{}\"", escape(expr));
        if let Some(note) = note {
            let _ = writeln!(out, "note = \"{}\"", escape(note));
        }
        return;
    }
    let _ = writeln!(out, "[{table}]\nkind = \"ram\"\nsym = \"{}\"", cond.word.symbol);
    if cond.word.signed {
        let _ = writeln!(out, "signed = true");
    }
    let _ = writeln!(out, "op = \"{}\"\nvalue = {}", cond.op, cond.value);
    if let Some(high) = cond.high {
        let _ = writeln!(out, "value_hi = {high}");
    }
    if let Some(note) = note {
        let _ = writeln!(out, "note = \"{}\"", escape(note));
    }
}

/// The two buttons a walk in lockstep holds on every step (game/src/input.rs `LOCKSTEP_ASK`).
const LOCKSTEP_ASK: &str = "\"l3\", \"r3\"";

/// `pad` (the gate's quoted names) with L3+R3 added when the walk is in lockstep.
fn with_ask(pad: String, lockstep: bool) -> String {
    if lockstep { format!("{pad}, {LOCKSTEP_ASK}") } else { pad }
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "'")
}

fn buttons(text: &str) -> Result<String> {
    const NAMES: [&str; 16] = [
        "cross", "circle", "square", "triangle", "start", "select", "up", "down", "left", "right",
        "l1", "r1", "l2", "r2", "l3", "r3",
    ];
    let mut names = Vec::new();
    for name in text.split('+') {
        if !NAMES.contains(&name) {
            return Err(format!("unknown button `{name}`"));
        }
        names.push(format!("\"{name}\""));
    }
    Ok(names.join(", "))
}

/// `key N` pairs after a directive's fixed words: `for 24 rest 10 timeout 900`.
fn options(tokens: &[&str]) -> Result<BTreeMap<String, u64>> {
    let mut found = BTreeMap::new();
    let mut at = 0;
    while at < tokens.len() {
        let key = tokens[at];
        let number = tokens.get(at + 1).ok_or(format!("`{key}` needs a number"))?;
        let number = number.parse::<u64>().map_err(|_| format!("bad number `{number}`"))?;
        found.insert(key.to_string(), number);
        at += 2;
    }
    Ok(found)
}

/// How a script's steps meet the game before any `sync` directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartSync {
    /// Steps count emulator frames.
    Frame,
    /// Steps act on the game's own pad polls (`sync = "poll"`).
    Poll,
    /// Diagnostic walk on a guest without walk-lockstep. A script may still select poll sync.
    Realtime,
}

impl StartSync {
    /// `HK_WALK_SYNC=poll` turns poll sync on for every script (a planner run or a whole validate).
    pub fn from_env() -> Self {
        if std::env::var("HK_WALK_SYNC").is_ok_and(|v| v == "poll") { StartSync::Poll } else { StartSync::Frame }
    }
}

/// Compile a walk script into the TOML journey for the disc in `setup`, starting in the sync `HK_WALK_SYNC` names.
pub fn compile(text: &str, setup: &Setup) -> Result<String> {
    compile_from(text, setup, StartSync::from_env())
}

/// The same reaction can occur at thousands of different hops. Keep the
/// label at each call site and share only byte-identical compiled actions.
/// The first use stays inline, so unique actions never add a gate block.
#[derive(Default)]
struct Reactions {
    seen: BTreeMap<String, Option<usize>>,
    count: usize,
    blocks: String,
}

impl Reactions {
    fn share(&mut self, body: &mut String, start: usize) {
        let action = &body[start..];
        if action.len() < 256 {
            return;
        }

        let Some(slot) = self.seen.get_mut(action) else {
            self.seen.insert(action.to_string(), None);
            return;
        };
        let id = *slot.get_or_insert_with(|| {
            let next = self.count;
            self.count += 1;
            let _ = writeln!(self.blocks, "\n[[block]]\nname = \"walk-shared-{next}\"\n\n[[block.step]]");
            self.blocks.push_str(&action.replace("[step.", "[block.step."));
            next
        });
        body.truncate(start);
        let _ = writeln!(body, "block = \"walk-shared-{id}\"");
    }
}

/// Compile a walk script whose steps start in `start` sync (the `sync` directive changes it per script).
pub fn compile_from(text: &str, setup: &Setup, start: StartSync) -> Result<String> {
    let development = development(setup.symbols);
    let (text, left_out) = development_lines(text, development)?;
    let text = macros(&text)?;
    let text = definitions(&text)?;
    let text = text.as_str();
    let mut words = alias_table();
    let mut name = None;
    let mut title = None;
    let mut card = None;
    let mut max_ticks = 3_000_000u64;
    let mut sync = start == StartSync::Poll;
    let mut lockstep_wanted = true;
    let mut body = String::new();
    // One body per named block, even when the script calls it thousands of times.
    enum Run {
        Guard(Cond),
        Until(Cond, u64, u64),
        Rounds(u32),
    }
    let mut blocks = String::new();
    let mut block_names = std::collections::BTreeSet::new();
    let mut reactions = Reactions::default();
    // Reserve the generated prefix only in scripts that do not already use it.
    let share = !text.contains("walk-shared-");
    let mut open: Vec<(String, Run, String, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let located = |e: String| format!("line {}: {e}", index + 1);
        let (code, comment) = match line.split_once('#') {
            Some((code, comment)) => (code.trim(), comment.trim()),
            None => (line.trim(), ""),
        };
        let tokens: Vec<&str> = code.split_whitespace().collect();
        let Some((directive, rest)) = tokens.split_first() else {
            continue;
        };
        let label = if comment.is_empty() { code } else { comment };
        let lockstep = sync && lockstep_wanted && start != StartSync::Realtime;
        // The guest counts HK_WALK_POLLS only in lockstep (game/src/input.rs): after `lockstep off` it stands still,
        // and a cap on it would never come.
        if !lockstep_wanted && code.contains("HK_WALK_POLLS") {
            return Err(located("HK_WALK_POLLS counts lockstep polls only, and this walk said `lockstep off`".into()));
        }
        // Only the reaction timeouts may follow the live poll clock. It counts loads too,
        // so a checkpoint or a loop budget on gameplay polls must never silently change.
        if start == StartSync::Realtime && code.contains("HK_WALK_POLLS") && !matches!(*directive, "hold" | "wait") {
            return Err(located("a real-time walk can only time a hold or wait with HK_WALK_POLLS".into()));
        }
        let reaction = |tokens: &[&str]| -> Result<Cond> {
            let mut cond = parse_cond(tokens, &words)?;
            if start == StartSync::Realtime && code.contains("HK_WALK_POLLS") {
                let error = "real-time walks support only masked HK_WALK_POLLS reaction limits";
                let expr = cond.expr.as_mut().ok_or(error)?;
                *expr = expr.replace("u32(HK_WALK_POLLS) & ", "u32(HK_INPUT_POLLS) & ");
                if expr.contains("HK_WALK_POLLS") {
                    return Err(error.into());
                }
            }
            Ok(cond)
        };
        let step = |out: &mut String| {
            let _ = writeln!(out, "\n[[step]]\nlabel = \"{}\"", escape(label));
        };
        match *directive {
            "name" => name = rest.first().map(|s| s.to_string()),
            "title" => title = Some(rest.join(" ")),
            "card" => {
                let (file, loads) = match rest {
                    [file] => (file, 0),
                    [file, "loads", n] => (file, n.parse::<i64>().map_err(|_| located("card FILE [loads N]".into()))?),
                    _ => return Err(located("card FILE [loads N]".into())),
                };
                if loads != 0 {
                    // The scene loads the game counted before the card was taken, less the one the resume itself makes.
                    let word = Word { symbol: "HK_SCENE_LOADS".into(), units: false, signed: false, offset: loads };
                    words.insert("HK_SCENE_LOADS".into(), word);
                }
                // Absolute: the journey runs from another directory.
                let path = setup.cards.join(file);
                let path = path.canonicalize().unwrap_or(path);
                let sha = crate::sha256_file(&path)
                    .map_err(|e| located(format!("card {}: {e}", path.display())))?;
                card = Some((path, sha));
            }
            "max_ticks" => {
                max_ticks = rest.first().and_then(|n| n.parse().ok()).ok_or(located("max_ticks N".into()))?
            }
            "sym" => {
                let [alias, symbol, flags @ ..] = rest else {
                    return Err(located("sym ALIAS SYMBOL [signed]".into()));
                };
                let word = Word {
                    symbol: symbol.to_string(),
                    units: flags.contains(&"units"),
                    signed: flags.contains(&"signed") || flags.contains(&"units"),
                    offset: 0,
                };
                words.insert(alias.to_string(), word);
            }
            // `needs intro`: the script presses through the opening movies, so a disc without them (built without
            // `--intro`: the movies are cooked into a dev disc only on request) would start playing at once and
            // every blind press and wait after it would land on the wrong screen.
            "needs" => match rest {
                ["intro"] => {
                    if let Some(reason) = lacks_intro(setup.disc) {
                        return Err(located(format!("needs intro: {reason}; rebuild with --intro (HK_BUILD_EXTRA=--intro)")));
                    }
                }
                ["dev"] => {
                    if !development {
                        return Err(located(format!("needs dev: {} is a shipping disc", setup.disc.display())));
                    }
                }
                _ => return Err(located("needs intro | dev".into())),
            },
            "sync" => match rest {
                ["poll"] => sync = true,
                ["frame"] => sync = false,
                _ => return Err(located("sync poll | frame".into())),
            },
            "lockstep" => match rest {
                ["on"] if start == StartSync::Realtime => return Err(located("a real-time walk cannot arm lockstep".into())),
                ["on"] => lockstep_wanted = true,
                ["off"] => lockstep_wanted = false,
                _ => return Err(located("lockstep on | off".into())),
            },
            "wait" => {
                step(&mut body);
                let action = body.len();
                if sync {
                    body.push_str("sync = \"poll\"\n");
                }
                match rest {
                    ["until", cond @ ..] => {
                        let at = cond.iter().position(|t| *t == "timeout");
                        let (cond, opts) = cond.split_at(at.unwrap_or(cond.len()));
                        let timeout = options(opts).map_err(located)?.get("timeout").copied();
                        let cond = reaction(cond).map_err(located)?;
                        let _ = writeln!(body, "timeout = {}", timeout.unwrap_or(DEFAULT_TIMEOUT));
                        if lockstep {
                            let _ = writeln!(body, "press = [{LOCKSTEP_ASK}]");
                            write_cond(&mut body, "step.hold_until", &cond, None);
                        } else {
                            write_cond(&mut body, "step.wait_until", &cond, None);
                        }
                    }
                    [ticks] => {
                        let ticks = ticks.parse::<u64>().map_err(|_| located("wait N".into()))?;
                        if lockstep {
                            let _ = writeln!(body, "press = [{LOCKSTEP_ASK}]\nhold = {ticks}");
                        } else {
                            let _ = writeln!(body, "wait = {ticks}");
                        }
                    }
                    _ => return Err(located("wait N | wait until COND".into())),
                }
                // Gate allows eight levels of nesting, including the new call.
                if share && open.len() < 8 {
                    reactions.share(&mut body, action);
                }
            }
            "hold" => {
                let [pad, tail @ ..] = rest else {
                    return Err(located("hold BUTTONS until COND | for N".into()));
                };
                let pad = with_ask(buttons(pad).map_err(located)?, lockstep);
                step(&mut body);
                let action = body.len();
                if sync {
                    body.push_str("sync = \"poll\"\n");
                }
                match tail {
                    ["until", cond @ ..] => {
                        let at = cond.iter().position(|t| *t == "timeout");
                        let (cond, opts) = cond.split_at(at.unwrap_or(cond.len()));
                        let timeout = options(opts).map_err(located)?.get("timeout").copied();
                        let cond = reaction(cond).map_err(located)?;
                        let cond = if sync { settled(cond) } else { cond };
                        let _ = writeln!(body, "press = [{pad}]");
                        let _ = writeln!(body, "timeout = {}", timeout.unwrap_or(DEFAULT_TIMEOUT));
                        write_cond(&mut body, "step.hold_until", &cond, None);
                    }
                    ["for", ticks] => {
                        let ticks = ticks.parse::<u64>().map_err(|_| located("for N".into()))?;
                        let _ = writeln!(body, "press = [{pad}]\nhold = {ticks}");
                    }
                    _ => return Err(located("hold BUTTONS until COND | for N".into())),
                }
                // Gate allows eight levels of nesting, including the new call.
                if share && open.len() < 8 {
                    reactions.share(&mut body, action);
                }
            }
            "press" | "repeat" => {
                let (count, rest) = if *directive == "repeat" {
                    let [n, "press", rest @ ..] = rest else {
                        return Err(located("repeat N press BUTTONS [for H] [rest R]".into()));
                    };
                    (n.parse::<u64>().map_err(|_| located("repeat N".into()))?, rest)
                } else {
                    (1, rest)
                };
                let [pad, opts @ ..] = rest else {
                    return Err(located("press BUTTONS [for H] [rest R]".into()));
                };
                let pad = with_ask(buttons(pad).map_err(located)?, lockstep);
                let opts = options_of(opts, &[("for", "for"), ("rest", "rest")]).map_err(located)?;
                step(&mut body);
                if sync {
                    body.push_str("sync = \"poll\"\n");
                }
                let _ = writeln!(body, "press = [{pad}]");
                let _ = writeln!(body, "hold = {}", opts.get("for").copied().unwrap_or(3));
                match opts.get("rest") {
                    // The rest keeps L3+R3 down, as a step of its own. A repeated tap's rests let them go, which the
                    // game's lockstep does not mind once it has been asked for.
                    Some(rest) if lockstep && count == 1 => {
                        step(&mut body);
                        let _ = writeln!(body, "sync = \"poll\"\npress = [{LOCKSTEP_ASK}]\nhold = {rest}");
                    }
                    Some(rest) => {
                        let _ = writeln!(body, "wait = {rest}");
                    }
                    None => {}
                }
                if count > 1 {
                    let _ = writeln!(body, "repeat = {count}");
                }
            }
            "probe" | "show" => {
                let [checkpoint, probes @ ..] = rest else {
                    return Err(located(format!("{directive} NAME WORD...")));
                };
                step(&mut body);
                if sync {
                    // A checkpoint on a synchronous step is taken where the previous step ended, not at the end of the frame
                    // around it (psoxide-gate b957d915): otherwise every probe between two steps moves the chain by a poll.
                    body.push_str("sync = \"poll\"\n");
                }
                let _ = writeln!(body, "checkpoint = \"{checkpoint}\"\ngolden = false\nno_matrix = true");
                for probe in probes {
                    // `probe` fails on purpose so the gate log prints the value (hk-walkplan room reads those lines).
                    // `show` asks for a range that holds no value and marks the assert an expected failure: the gate
                    // counts it XFAIL, which passes, and keeps the value in the report.
                    let cond = if *directive == "show" {
                        parse_cond(&[probe, "between", "1", "0"], &words)
                    } else {
                        parse_cond(&[probe, "eq", "-1"], &words)
                    };
                    let mut cond = cond.map_err(located)?;
                    cond.word.signed = true;
                    // The word is read in its own units: report raw words, not world units.
                    write_cond(&mut body, "[step.assert]", &cond, Some(&format!("{directive} {probe}")));
                    if *directive == "show" {
                        body.push_str("expect_fail = true\n");
                    }
                }
            }
            "check" => {
                let [checkpoint, conds @ ..] = rest else {
                    return Err(located("check NAME COND [; COND...]".into()));
                };
                step(&mut body);
                if sync {
                    body.push_str("sync = \"poll\"\n");
                }
                let _ = writeln!(body, "checkpoint = \"{checkpoint}\"\ngolden = false\nno_matrix = true");
                for cond in conds.split(|t| *t == ";") {
                    let parsed = parse_cond(cond, &words).map_err(located)?;
                    write_cond(&mut body, "[step.assert]", &parsed, Some(&cond.join(" ")));
                }
            }
            "snapshot" => {
                step(&mut body);
                let _ = writeln!(body, "[step.card]\naction = \"snapshot\"");
            }
            "reboot" => {
                step(&mut body);
                let _ = writeln!(body, "[step.card]\naction = \"reboot\"");
                // The console starts over: the loads counted so far are gone.
                words.remove("HK_SCENE_LOADS");
            }
            "raw" => {
                let _ = writeln!(body, "{}", rest.join(" "));
            }
            "loop" => {
                const USAGE: &str = "loop NAME until COND max N timeout T";
                let [loop_name, "until", cond @ ..] = rest else {
                    return Err(located(USAGE.into()));
                };
                let at = cond.iter().position(|t| *t == "max").ok_or(located(USAGE.into()))?;
                let (cond, opts) = cond.split_at(at);
                let opts = options(opts).map_err(located)?;
                let (Some(max), Some(timeout)) = (opts.get("max"), opts.get("timeout")) else {
                    return Err(located(USAGE.into()));
                };
                let cond = parse_cond(cond, &words).map_err(located)?;
                open.push((loop_name.to_string(), Run::Until(cond, *max, *timeout), std::mem::take(&mut body), label.to_string()));
            }
            "if" => {
                let cond = parse_cond(rest, &words).map_err(located)?;
                open.push((format!("if-{}", index + 1), Run::Guard(cond), std::mem::take(&mut body), label.to_string()));
            }
            "rounds" => {
                const USAGE: &str = "rounds NAME N (1..=100000)";
                let [name, count] = rest else { return Err(located(USAGE.into())) };
                let count = count.parse::<u32>().ok().filter(|n| (1..=100_000).contains(n))
                    .ok_or_else(|| located(USAGE.into()))?;
                open.push((name.to_string(), Run::Rounds(count), std::mem::take(&mut body), label.to_string()));
            }
            "end" => {
                let (loop_name, run, outer, loop_label) =
                    open.pop().ok_or(located("end without loop, if or rounds".into()))?;
                let inner = std::mem::replace(&mut body, outer);
                if inner.contains("checkpoint") || inner.contains("[step.card]") {
                    return Err(located(format!("loop {loop_name}: a loop body holds no probe, check, card or reboot")));
                }
                // A return visit may include the same sequence of named hops again.
                // Gate names span the entire journey, even across a cold reboot.
                // Keep the report label and bind each call to its own compiled body.
                let mut block_name = loop_name.clone();
                let mut visit = 1;
                while !block_names.insert(block_name.clone()) {
                    visit += 1;
                    block_name = format!("{loop_name}-{visit}");
                }
                // The body's steps are the block's: `[[step]]` and `[step.X]` become `[[block.step]]` and `[block.step.X]`.
                let _ = writeln!(blocks, "\n[[block]]\nname = \"{}\"", escape(&block_name));
                blocks.push_str(&inner.replace("[[step]]", "[[block.step]]").replace("[step.", "[block.step."));
                let call = format!("\n[[step]]\nlabel = \"{}\"\nblock = \"{}\"\n", escape(&loop_label), escape(&block_name));
                body.push_str(&call);
                match run {
                    Run::Guard(cond) => write_cond(&mut body, "step.when", &cond, None),
                    Run::Until(cond, max, timeout) => {
                        let _ = writeln!(body, "max_iter = {max}\ntimeout = {timeout}");
                        write_cond(&mut body, "step.until", &cond, None);
                    }
                    Run::Rounds(count) => {
                        for _ in 1..count {
                            body.push_str(&call);
                        }
                    }
                }
            }
            other => return Err(located(format!("unknown directive `{other}`"))),
        }
    }
    if let Some((loop_name, ..)) = open.last() {
        return Err(format!("`{loop_name}` is never closed with `end`"));
    }
    let name = name.ok_or("a walk script starts with `name NAME`")?;
    let mut title = title.unwrap_or_else(|| name.clone());
    if left_out > 0 {
        let _ = write!(title, " [shipping disc: {left_out} development lines left out]");
    }
    let mut toml = String::new();
    if start == StartSync::Realtime {
        let _ = writeln!(toml, "# Generated by cargo hk-build walk-realtime. Reaction timing depends on disc layout and loads.");
    } else {
        let _ = writeln!(toml, "# Generated by cargo hk-build walk from a walk script (docs/ROUTES.md, Walks).");
    }
    let _ = writeln!(toml, "name = \"{}\"\ntitle = \"{}\"", escape(&name), escape(&title));
    let _ = writeln!(toml, "disc = [\"{}\"]", setup.disc.display());
    let _ = writeln!(toml, "symbols = [\"{}\"]\nmax_ticks = {max_ticks}", setup.symbols.display());
    // The pad a player has: a DualShock, digital until the game asks for analog (the gate's default
    // is a forced analog pad, which no console starts with).
    let _ = writeln!(toml, "pad = \"dualshock\"");
    if let Some((path, sha)) = card {
        let _ = writeln!(toml, "card_fixture = {{ path = \"{}\", sha256 = \"{sha}\" }}", path.display());
    }
    toml.push_str(&reactions.blocks);
    toml.push_str(&blocks);
    toml.push_str(&body);
    Ok(toml)
}

/// The runnable walk scripts of `tools/walks`: the files whose first line of code is `name NAME`
/// (the others are fragments another script includes). Sorted by name.
pub fn scripts(root: &Path) -> Result<Vec<(String, std::path::PathBuf)>> {
    let dir = root.join("tools/walks");
    let mut found = Vec::new();
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "walk") {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let first = text.lines().map(|l| l.split('#').next().unwrap_or("").trim()).find(|l| !l.is_empty());
        if let Some(name) = first.and_then(|l| l.strip_prefix("name ")) {
            found.push((name.trim().to_string(), path));
        }
    }
    found.sort();
    Ok(found)
}

/// Play one walk script on the disc in `library` with `gate`, writing the journey and the gate's
/// report under `out`. Returns the gate's verdict line and whether it passed.
pub fn play(gate: &Path, library: &Path, map: &Path, out: &Path, name: &str, script: &Path) -> Result<(bool, String)> {
    play_text(gate, library, map, out, name, &expand(script)?)
}

/// `play` for a script already expanded (a phase sweep plays the same walk with another rest).
pub fn play_text(gate: &Path, library: &Path, map: &Path, out: &Path, name: &str, text: &str) -> Result<(bool, String)> {
    let dir = out.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let cue = crate::disc::disc_cue(library);
    let cards = crate::root().join("tools/cards");
    let toml = compile(text, &Setup { disc: &cue, symbols: map, cards: &cards })?;
    let file = dir.join(format!("{name}.toml"));
    std::fs::write(&file, toml).map_err(|e| e.to_string())?;
    let output = std::process::Command::new(gate)
        .current_dir(&dir)
        .arg("run")
        .arg(&file)
        .arg("--disc")
        .arg(&cue)
        .args(["--no-hw", "--out"])
        .arg(dir.join("report"))
        .output()
        .map_err(|e| format!("{}: {e}", gate.display()))?;
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    std::fs::write(dir.join("gate.log"), &text).map_err(|e| e.to_string())?;
    let headline = text
        .lines()
        .find(|l| l.starts_with("PASS ") || l.starts_with("FAIL ") || l.starts_with("ABORT "))
        .unwrap_or("no verdict from psoxide-gate")
        .to_string();
    let failures = text.lines().any(|l| l.trim_start().starts_with("FAIL ") && !l.starts_with("FAIL "));
    Ok((output.status.success() && headline.starts_with("PASS ") && !failures, headline))
}

/// True while a volley shot (HK_VOLLEY_SHOT) is in the box of a hop from where the Knight stands to (TX, TY), in Q16
/// units: the arc 1.5 units either side and below and 4 above, or within 4 units of that box and moving toward its
/// middle (HK_VOLLEY_SHOT_DIR bit 0: the shot moves right).
fn shot_across(tx: i64, ty: i64) -> String {
    format!(
        "any(j in 0..8: let ax = i32($vrow), ay = i32($vrow + 4), sx = (u8(HK_VOLLEY_SHOT_DIR + j) & 1) * 2 - 1, \
         x0 = (i32(HK_PLAYER_X) < {tx} ? i32(HK_PLAYER_X) : {tx}) - 98304, x1 = (i32(HK_PLAYER_X) > {tx} ? i32(HK_PLAYER_X) : {tx}) + 98304, \
         y0 = (i32(HK_PLAYER_Y) < {ty} ? i32(HK_PLAYER_Y) : {ty}) - 98304, y1 = (i32(HK_PLAYER_Y) > {ty} ? i32(HK_PLAYER_Y) : {ty}) + 262144 \
         in ax != 2147483647 && ax >= x0 - 262144 && ax <= x1 + 262144 && ay >= y0 - 262144 && ay <= y1 + 262144 \
         && ((ax >= x0 && ax <= x1 && ay >= y0 && ay <= y1) || sx * (x0 + x1 - 2 * ax) > 0))"
    )
}

/// A position in world units, written as the gate's two-decimal text.
fn units(value: f64) -> String {
    format!("{value:.2}")
}

/// Swing at a foe on `side` if one is inside the swing's box and the nail is ready, then wait for the
/// nail. Both steps take no time when there is nothing to strike: the `strike_*` expression (walk-prelude.walk)
/// is false once the swing has started or there is no foe.
/// Cast Vengeful Spirit at a shielded foe on `side` (`cast_*`, walk-prelude.walk): face it, then a tap of at most 8 polls
/// (a longer hold is a Focus). No time at all when there is none or SOUL does not pay.
fn cast_one(out: &mut String, label: &str, side: &str) {
    let toward = if side == "right" { "i32(HK_PLAYER_FACING) < 0" } else { "i32(HK_PLAYER_FACING) > 0" };
    let _ = writeln!(out, "hold {side} until expr !($cast_{side} && {toward}) timeout 10 # {label}: face the shield {side}");
    let _ = writeln!(out, "hold circle until expr !$cast_{side} || (u32(HK_WALK_POLLS) & 7) == 0 timeout 30 # {label}: cast {side}");
    let _ = writeln!(out, "wait until HK_NAIL_BUSY == 0 timeout 90");
}

fn strike_one(out: &mut String, label: &str, side: &str, floor: Option<(f64, f64)>) {
    // On a known floor, a hit's recoil (about 0.7 units, away from the foe) must not carry him off the
    // edge behind him (12-11: a strike left at x 117.9 on the 114.91..118.06 vine platform recoiled him
    // to 118.6 and off, Fungus1_06 d06v-swing). With a foe in reach he first steps toward it until the
    // edge behind is RECOIL_ROOM away; with none in reach he does not move.
    if let Some((lo, hi)) = floor {
        if hi - lo >= 2.0 * RECOIL_ROOM {
            let (cmp, edge) = match side {
                "left" => ("<=", hi - RECOIL_ROOM),
                _ => (">=", lo + RECOIL_ROOM),
            };
            let edge = (edge * ONE as f64).round() as i64;
            let _ = writeln!(out, "hold {side} until expr !$strike_{side} || i32(HK_PLAYER_X) {cmp} {edge} timeout 30 # {label}: room for the recoil");
        }
    }
    // A tick of the pad turns him to face the foe, and none at all when he already does (a ledge a unit
    // wide has no room for a step); the swing is then the button alone, so the wait for the nail to
    // start (a Knight in recoil cannot swing for a few ticks) never walks him anywhere.
    let _ = writeln!(out, "hold {side} until expr !$turn_{side} timeout 10 # {label}: face {side}");
    let _ = writeln!(out, "hold square until expr !$strike_{side} timeout 90 # {label}: strike {side}");
    let _ = writeln!(out, "wait until HK_NAIL_BUSY == 0 timeout 90");
}

fn strike_both(out: &mut String, label: &str, floor: Option<(f64, f64)>) {
    // Overhead first: a hit above gives no sideways recoil, which on a small platform is the difference.
    let _ = writeln!(out, "hold up+square until expr !$strike_up timeout 90 # {label}: strike up");
    let _ = writeln!(out, "wait until HK_NAIL_BUSY == 0 timeout 90");
    strike_one(out, label, "right", floor);
    strike_one(out, label, "left", floor);
}

/// Jump at a foe that hangs above the swing's reach (a Vengefly over a ledge): hold jump until the `jumpstrike`
/// expression is false (the top of the rise, or the foe gone; no time at all when no foe is above), swing there,
/// and wait for the ground.
fn snipe(out: &mut String, label: &str, floor: Option<(f64, f64)>) {
    // Not into a volley: a jump cannot step off a shot's line, so none starts (and a rise ends) while a thrower near him
    // is due within 90 ticks or a volley shot is within 8 units (a jump at an Obble right after its volley is the safe one).
    let _ = writeln!(out, "hold cross until expr !$jumpstrike || $volley_near || $shot_near timeout 60 # {label}: jump at a foe above");
    strike_both(out, label, floor);
    let _ = writeln!(out, "wait until HK_WALK_READY == 1 timeout 300 # {label}: back on the ground");
}

/// Focus while masks are missing and SOUL pays for a heal and no foe is close: the `focus` expression is false
/// otherwise, so the step takes no time when Focus is not wanted.
fn heal(out: &mut String, label: &str, floor: Option<(f64, f64)>) {
    // Only on a known floor does a volley end the Focus (the step off its line follows); elsewhere there is no step.
    let fire = if floor.is_some() { " || $under_fire" } else { "" };
    // A full vessel (99) pays for three heals in one hold: the 15-tick hold, then about 70 ticks a heal and the
    // 14-tick finish, 242 ticks measured (Fungus1_21, 11-28). 240 ran out on the third heal's finish with SOUL 0 and
    // Focus still locked, which read as a stuck Focus; 360 covers the chain with room to spare.
    let _ = writeln!(out, "hold circle until expr !$focus{fire} timeout 360 # {label}: focus");
    // The heal's release still owns the Knight for a few ticks: a jump pressed in them is lost.
    let _ = writeln!(out, "wait until HK_FOCUS_LOCKED == 0 timeout 120 # {label}: focus over");
    dodge(out, label, floor);
}

/// Off the line of a volley (`fire_dir`, walk-prelude.walk): walk the way out while a volley shot's line or a
/// thrower's wind-up crosses the Knight, never past the floor under him (LO and HI, as `fight` takes them). At
/// the floor's end he stays: turning back would cross the line (on a floor under a unit wide that made him pace
/// to and fro under the shot). No time at all with nothing thrown near, and nothing without
/// a known floor (the Knight is not walked off an unknown platform). Each hold ends on game state: a wind-up ends
/// in its volley within 48 ticks and a shot passes him within a few more.
fn dodge(out: &mut String, label: &str, floor: Option<(f64, f64)>) {
    let Some((lo, hi)) = floor else { return };
    let (lo_end, hi_end) = ((lo * ONE as f64).round() as i64, (hi * ONE as f64).round() as i64);
    // A held walk runs on up to 0.41 past where it is let go, so the step stops half a unit short of an end.
    let lo = ((lo + DODGE_BAND) * ONE as f64).round() as i64;
    let hi = ((hi - DODGE_BAND) * ONE as f64).round() as i64;
    let _ = writeln!(out, "hold right until expr !($fire_dir > 0 && i32(HK_PLAYER_X) < {hi}) timeout 120 # {label}: off a volley's line, right");
    let _ = writeln!(out, "hold left until expr !($fire_dir < 0 && i32(HK_PLAYER_X) > {lo}) timeout 120 # {label}: off a volley's line, left");
    // Away from a gassing Shaker that is off this floor (one the fight cannot reach), only where the floor reaches past
    // its cloud (5.6 units from it). A Shaker on the floor is fought as before (walk-shaker-fight): stepping away from
    // it whenever it winds up would never let the nail reach it.
    let _ = writeln!(out, "hold right until expr let g = $gas_x, x = i32(HK_PLAYER_X) in !(g != 2147483647 && (g < {lo_end} || g > {hi_end}) && g <= x && g + 367002 < {hi} && x < {hi}) timeout 120 # {label}: out of a gas cloud, right");
    let _ = writeln!(out, "hold left until expr let g = $gas_x, x = i32(HK_PLAYER_X) in !(g != 2147483647 && (g < {lo_end} || g > {hi_end}) && g > x && g - 367002 > {lo} && x > {lo}) timeout 120 # {label}: out of a gas cloud, left");
}

/// The standing expressions of `walk-prelude.walk`, defined before every script.
const PRELUDE: &str = include_str!("walk-prelude.walk");

/// The guest ORs a bit for each Elder Baldur, in the cook's placement order.
/// Scene admission can change that order. Match the level-qualified source,
/// and refuse stale metadata instead of mistaking another room's kill for this one.
fn blocker_mask(report: &str, guest: &str, source: &str) -> Result<u32> {
    let data: serde_json::Value = serde_json::from_str(report).map_err(|e| e.to_string())?;
    let rows = data["blockers"].as_array().filter(|rows| rows.len() <= 8)
        .ok_or("invalid blocker table")?;
    let mut entries = String::new();
    let mut found = None;
    for (index, row) in rows.iter().enumerate() {
        let scene = row["scene"].as_u64().ok_or("missing blocker scene")?;
        let actor = row["source"].as_str().ok_or("missing blocker source")?;
        let id = actor.split_once(':').and_then(|(_, n)| n.parse::<u32>().ok())
            .ok_or("invalid blocker source")?;
        let _ = write!(entries, "({scene},{id}),");
        if actor == source && found.replace(1u32 << index).is_some() {
            return Err(format!("duplicate blocker {source}"));
        }
    }
    let expected = format!("pub static SOURCES:&[(u16,u32)]=&[{entries}];");
    if !guest.lines().any(|line| line == expected) {
        return Err("blocker-terrain.json disagrees with data/blocker_terrain.rs".into());
    }
    found.ok_or_else(|| format!("unknown blocker {source}"))
}

/// `def NAME EXPRESSION` names an expression; a later `$NAME` is replaced with it in parentheses (longest names
/// first, so `$roller_x` is not read as `$roller`). The `def` lines themselves are dropped.
fn definitions(text: &str) -> Result<String> {
    let mut defs: Vec<(String, String)> = Vec::new();
    // The standing expressions every script may use (`strike_left`, `focus`, `gap_right`...).
    for line in PRELUDE.lines() {
        if let Some((name, body)) = line.strip_prefix("def ").and_then(|r| r.split_once(char::is_whitespace)) {
            let mut body = body.trim().to_string();
            for (known, text) in &defs {
                body = body.replace(&format!("${known}"), &format!("({text})"));
            }
            defs.push((name.to_string(), body));
            defs.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        }
    }
    let standing: Vec<String> = defs.iter().map(|(name, _)| name.clone()).collect();
    let replacements = |defs: &[(String, String)]| {
        defs.iter().map(|(name, body)| (format!("${name}"), format!("({body})"))).collect::<Vec<_>>()
    };
    let mut subs = replacements(&defs);
    let mut out = String::new();
    for (index, line) in text.lines().enumerate() {
        let code = line.split('#').next().unwrap_or("").trim();
        if let Some(rest) = code.strip_prefix("def ") {
            let Some((name, body)) = rest.trim().split_once(char::is_whitespace) else {
                return Err(format!("line {}: def NAME EXPRESSION", index + 1));
            };
            // A script's own name over a standing one would change what every macro means in it: refuse.
            if standing.iter().any(|s| s == name) {
                return Err(format!("line {}: `{name}` is a standing definition of walk-prelude.walk; pick another name", index + 1));
            }
            let mut body = body.trim().to_string();
            if let Some(source) = body.strip_prefix("blocker-dead ") {
                let read = |name: &str| std::fs::read_to_string(crate::root().join(name))
                    .map_err(|e| format!("{name}: {e}"));
                let mask = blocker_mask(&read(".hkpsx/blocker-terrain.json")?,
                                        &read("data/blocker_terrain.rs")?, source.trim())?;
                body = format!("(u32(HK_BLOCKERS_DEAD) & {mask}) != 0");
            }
            for (known, text) in &defs {
                body = body.replace(&format!("${known}"), &format!("({text})"));
            }
            // The first definition of a name wins everywhere (the substitution finds it first), so a second one with another
            // body silently changes nothing: a chain that includes two scripts' defs (Baldur's and Hornet's `reach_left`) played
            // the Hornet round on Baldur's meaning and never swung. Same body again (a file included twice) is harmless.
            if defs.iter().any(|(n, b)| n == name && *b != body) {
                return Err(format!("line {}: `{name}` is already defined with another body; pick another name", index + 1));
            }
            if !defs.iter().any(|(n, _)| n == name) {
                defs.push((name.to_string(), body));
                defs.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
                subs = replacements(&defs);
            }
            out.push('\n');
            continue;
        }
        let mut expanded = std::borrow::Cow::Borrowed(line);
        for (token, value) in &subs {
            if !expanded.contains('$') {
                break;
            }
            if expanded.contains(token) {
                expanded = std::borrow::Cow::Owned(expanded.replace(token, value));
            }
        }
        out.push_str(&expanded);
        out.push('\n');
    }
    Ok(out)
}

/// Rewrite the walk macros into base directives. The compiler keeps the Knight's expected
/// position (`at` sets it, every `walk` and `hop` moves it), so a goal names where to go and
/// the direction to press follows from where the last goal left him:
///
/// ```text
/// at    X Y                  he stands here (the first goal after a load); waits for his control first
/// walk  X [tol T]            walk to X from either side, to within T (0.1)
/// stand X                    walk in short of X, then taps of one poll until within 0.07 of it: a tight take-off
/// drop  X Y                  walk to x X and fall off the edge to the ground at knight height Y (a jump pressed in
///                            mid-air does nothing, so a leap after a ledge starts from a `drop`). Every landing
///                            (`hop`, `leap`, `drop`) waits for `HK_WALK_READY`: on the ground, no hard-landing lock
/// hop   X Y [lead F] [apex A]  jump to a platform at x X, knight height Y: across F (0.75) of the way while
///                            rising, up until Y clears (or knight height A, for a gap),
///                            steer to X, land
/// leap  TX left|right N X Y [cross C] [strike]  walk to take-off x TX, optionally swinging during the run-up,
///                            jump with the direction held for N ticks in all (24, or C, with the jump),
///                            land at x X, knight height Y
/// bash  [N]                  N rounds (6) of leaning on whatever is ahead and swinging at it: a breakable wall
/// strike                     swing at a foe in reach on either side (nothing happens with none)
/// snipe                      jump at a foe above the swing's reach and swing at the top (a ledge with room under it; not part of `guard`)
/// heal                       Focus while masks are missing and SOUL allows and no foe is close
/// guard [N [X]]             N rounds of strike and heal where he stands (a small platform)
/// fight [N] [noheal]        N rounds of: close on the nearest foe on the right until a swing reaches
///                            it, strike, the same on the left, heal
/// ```
///
/// A `hop` that cannot rise as far as its platform times out in the rise, naming the height.
pub fn macros(text: &str) -> Result<String> {
    let mut out = String::new();
    let (mut at_x, mut at_y): (Option<f64>, Option<f64>) = (None, None);
    // The floor under the Knight (its x ends) as the last `fight N LO HI`, `retreat LO HI` or `clear ... LO HI`
    // named it, for the macros that stay on it (`guard`, `heal`, `snipe`); any other line may move him off it.
    let mut floor: Option<(f64, f64)> = None;
    // A hop's second chance (`clear` then its `loop`): the box's foe rounds, kept for the end of every pass that missed.
    let mut retry: Option<String> = None;
    // Blocks open in the script's own lines (`loop`, `if`), and the depth and guard of each hop loop that takes one.
    let mut depth = 0usize;
    let mut guards: Vec<(usize, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let located = |e: String| format!("line {}: {e}", index + 1);
        let (code, comment) = match line.split_once('#') {
            Some((code, comment)) => (code.trim(), comment.trim()),
            None => (line.trim(), ""),
        };
        let tokens: Vec<&str> = code.split_whitespace().collect();
        let label = if comment.is_empty() { code } else { comment };
        let number = |token: Option<&&str>| -> Result<f64> {
            token
                .and_then(|t| t.parse::<f64>().ok())
                .ok_or_else(|| located(format!("`{code}` needs a number")))
        };
        let (right, left) = ("right", "left");
        // Both ways round: a hold whose condition already holds ends at once, so whichever side of
        // `to` the Knight stands on, one of the two walks him in and the other does nothing. That
        // keeps a goal true after a fight has moved him, which a direction chosen when the script
        // was compiled cannot.
        let walk_to = |out: &mut String, from: f64, to: f64, tol: f64, label: &str| {
            let timeout = 300 + (40.0 * (to - from).abs().max(8.0)) as u64;
            let _ = writeln!(
                out,
                "hold right until x ge {} timeout {timeout} # {label}",
                units(to - tol)
            );
            let _ = writeln!(
                out,
                "hold left until x le {} timeout {timeout} # {label}",
                units(to + tol)
            );
        };
        if !matches!(tokens.first(), Some(&("fight" | "snipe" | "guard" | "retreat" | "heal" | "clear" | "strike")) | None) {
            floor = None;
        }
        // A hop that missed is tried again from where it left the Knight, and in a deterministic world the same try from
        // the same place misses the same way: a buried Moss Walker that surfaced at the landing turns him back three times
        // over (walk-fungus1-31 d31b-h027, 12-05). So the end of each pass whose goal does not hold yet waits a moment
        // (the world moves on: a foe surfaces, wakes or walks off) and plays the `clear` rounds again. A pass that landed
        // skips it in no time, so a walk whose hops land is played exactly as before.
        match tokens.first() {
            Some(&"loop") => {
                depth += 1;
                if let Some(rounds) = retry.take() {
                    let goal = code.split_once(" until expr ").map(|(_, rest)| rest).and_then(|rest| rest.split(" max ").next());
                    if let (Some(goal), Some(name)) = (goal, tokens.get(1)) {
                        guards.push((depth, format!("if expr !({goal}) # {name}: missed, a moment and the hop's box again\nwait {RETRY_WAIT}\n{rounds}end\n")));
                    }
                }
            }
            Some(&("if" | "rounds")) => depth += 1,
            Some(&"end") => {
                if guards.last().is_some_and(|(d, _)| *d == depth) {
                    let (_, guard) = guards.pop().unwrap_or_default();
                    out.push_str(&guard);
                }
                depth = depth.saturating_sub(1);
            }
            Some(&"clear") => {}
            Some(_) => retry = None,
            None => {}
        }
        match tokens.as_slice() {
            ["at", x, y] => {
                at_x = Some(number(Some(x))?);
                at_y = Some(number(Some(y))?);
                // A gate entry owns the pad until it has run its settle, its fade and its walk: nothing
                // pressed before then takes, so the first goal in a room waits for the Knight's control.
                let _ = writeln!(out, "wait until HK_WALK_READY == 1 timeout 900 # {label}: in control");
            }
            ["walk", x, rest @ ..] => {
                let to = number(Some(x))?;
                let tol = match rest {
                    ["tol", t] => number(Some(t))?,
                    [] => 0.1,
                    _ => return Err(located("walk X [tol T]".into())),
                };
                let from = at_x.unwrap_or(to);
                walk_to(&mut out, from, to, tol, label);
                at_x = Some(to);
            }
            // `stand X`: a take-off the planner could only fit tightly (its jump lands from a window narrower than a
            // `walk`'s error). A held walk stops a poll after its goal and a catch-up tick can add a second step, so it
            // ends up to three steps (0.41) past the goal: off the end of Fungus1_31's ledge at hop 16 of 31b (hk-fix
            // 2026-11-20). Here the walk in stops STAND_APPROACH short, and then taps of one poll each move the Knight a
            // step (two on a catch-up tick) until he stands within STAND_BAND of X, which a step of 0.138 always reaches.
            ["stand", x] => {
                let to = number(Some(x))?;
                let from = at_x.unwrap_or(to);
                let timeout = 300 + (40.0 * (to - from).abs().max(8.0)) as u64;
                let _ = writeln!(out, "hold right until x ge {} timeout {timeout} # {label}: in from the left", units(to - STAND_APPROACH));
                let _ = writeln!(out, "hold left until x le {} timeout {timeout} # {label}: in from the right", units(to + STAND_APPROACH));
                let target = (to * ONE as f64).round() as i64;
                let band = (STAND_BAND * ONE as f64).round() as i64;
                let _ = writeln!(
                    out,
                    "loop stand-{} until expr abs(i32(HK_PLAYER_X) - {target}) <= {band} max 24 timeout 600 # {label}",
                    index + 1
                );
                let _ = writeln!(out, "if expr i32(HK_PLAYER_X) < {} # {label}: a step right", target - band);
                let _ = writeln!(out, "press right for 1\nwait 3\nend");
                let _ = writeln!(out, "if expr i32(HK_PLAYER_X) > {} # {label}: a step left", target + band);
                let _ = writeln!(out, "press left for 1\nwait 3\nend");
                let _ = writeln!(out, "end");
                at_x = Some(to);
            }
            ["drop", x, y] => {
                let (to_x, to_y) = (number(Some(x))?, number(Some(y))?);
                let from = at_x.unwrap_or(to_x);
                walk_to(&mut out, from, to_x, 0.1, label);
                let _ = writeln!(
                    out,
                    "wait until y between {} {} timeout 300 # {label}: down",
                    units(to_y - 0.15),
                    units(to_y + 0.15)
                );
                let _ = writeln!(out, "wait 6");
                let _ = writeln!(out, "wait until HK_WALK_READY == 1 timeout 300 # {label}: on the ground");
                at_x = Some(to_x);
                at_y = Some(to_y);
            }
            ["hop", x, y, rest @ ..] => {
                let (to_x, to_y) = (number(Some(x))?, number(Some(y))?);
                let (mut lead, mut apex) = (0.75, None);
                for pair in rest.chunks(2) {
                    match pair {
                        ["lead", f] => lead = number(Some(f))?,
                        ["apex", a] => apex = Some(number(Some(a))?),
                        _ => return Err(located("hop X Y [lead F] [apex A]".into())),
                    }
                }
                let (from_x, from_y) = at_x.zip(at_y).ok_or_else(|| located("hop needs an `at X Y` first".into()))?;
                // The platform's own x: a hop lands where the knight is let go, not short of it.
                let (dir, op, target) =
                    if to_x >= from_x { (right, "ge", to_x) } else { (left, "le", to_x) };
                if apex.is_some() || to_y - from_y > 0.3 {
                    let top = apex.unwrap_or(to_y + 0.35);
                    if lead > 0.0 {
                        // Most of the way across while the jump starts, then straight up until the
                        // feet clear the platform: pressing across all the way up carries the Knight
                        // past it, and letting go early leaves no time to cross before the fall.
                        let half = from_x + (to_x - from_x) * lead;
                        let _ = writeln!(
                            out,
                            "hold {dir}+cross until x {op} {} timeout 60 # {label}: jump across",
                            units(half)
                        );
                        let _ = writeln!(
                            out,
                            "hold cross until y ge {} timeout 120 # {label}: rise",
                            units(top)
                        );
                    } else {
                        // `lead 0`: a wall stands between, so press into it and slide up its face.
                        let _ = writeln!(
                            out,
                            "hold {dir}+cross until y ge {} timeout 120 # {label}: rise along the wall",
                            units(top)
                        );
                    }
                }
                let _ = writeln!(
                    out,
                    "hold {dir} until x {op} {} timeout 150 # {label}: steer",
                    units(target)
                );
                let _ = writeln!(
                    out,
                    "wait until y between {} {} timeout 180 # {label}: land",
                    units(to_y - 0.15),
                    units(to_y + 0.15)
                );
                let _ = writeln!(out, "wait 6");
                let _ = writeln!(out, "wait until HK_WALK_READY == 1 timeout 300 # {label}: on the ground");
                at_x = Some(to_x);
                at_y = Some(to_y);
            }
            ["leap", tx, dir, ticks, x, y, rest @ ..] => {
                let (rest, swing) = match rest {
                    [args @ .., "strike"] => (args, "+square"),
                    _ => (rest, ""),
                };
                let cross = match rest {
                    [] => 24,
                    ["cross", c] => number(Some(c))? as u64,
                    _ => return Err(located("leap TX left|right N X Y [cross C] [strike]".into())),
                };
                let (take_x, to_x, to_y) = (number(Some(tx))?, number(Some(x))?, number(Some(y))?);
                let held = match *dir {
                    "left" | "right" => *dir,
                    _ => return Err(located("leap TX left|right TICKS X Y".into())),
                };
                let from = at_x.ok_or_else(|| located("leap needs an `at X Y` first".into()))?;
                let mut ticks = number(Some(ticks))? as u64;
                // Back on the platform's own mark first: a fight may have moved him.
                walk_to(&mut out, from, from, 0.15, &format!("{label}: back on the mark"));
                if (take_x - from).abs() > 0.05 {
                    // The jump goes out a tick after the walk ends and a ledge has no room for the
                    // difference: let go 0.3 units early and cross that much longer in the air.
                    let early = take_x + if held == "left" { LEAP_EARLY } else { -LEAP_EARLY };
                    ticks += (LEAP_EARLY / WALK_PER_TICK).round() as u64;
                    let op = if held == "left" { "le" } else { "ge" };
                    let _ = writeln!(
                        out,
                        "hold {held}{swing} until x {op} {} timeout 200 # {label}: to the take-off",
                        units(early)
                    );
                }
                // The jump itself, the pad as a player gives it: jump held with the direction for
                // a rise, the direction alone for the rest of the way across. What closes the loop
                // is where it starts (take-off x) and where it must end (the landing).
                let _ = writeln!(out, "hold {held}+cross for {cross} # {label}: jump");
                if ticks > cross {
                    // Across to the landing's own x, not for a count of ticks: a take-off a few
                    // tenths off, or a hit on the way, then still ends on the platform.
                    let (op, stop) =
                        if held == "left" { ("le", to_x + 0.25) } else { ("ge", to_x - 0.25) };
                    let _ = writeln!(
                        out,
                        "hold {held} until x {op} {} timeout 200 # {label}: across",
                        units(stop)
                    );
                }
                let _ = writeln!(
                    out,
                    "wait until y between {} {} timeout 180 # {label}: land",
                    units(to_y - 0.15),
                    units(to_y + 0.15)
                );
                let _ = writeln!(out, "wait 6");
                let _ = writeln!(out, "wait until HK_WALK_READY == 1 timeout 300 # {label}: on the ground");
                at_x = Some(to_x);
                at_y = Some(to_y);
            }
            ["bash", rest @ ..] => {
                let swings = if rest.is_empty() { 6 } else { number(rest.first())? as u64 };
                // Pressed against the wall before each swing: a hit's recoil pushes him back out of reach.
                for _ in 0..swings {
                    let _ = writeln!(out, "hold right for 4 # {label}: lean on it");
                    let _ = writeln!(out, "press square for 2 rest 22");
                }
            }
            // `retreat LO HI [at N]`: with N masks or fewer (2), walk away from a foe within 5 units on either side, to
            // the platform's end (LO on the left, HI on the right) at most; no time at all when healthy or alone. The
            // limits are the floor under the Knight, so the walk never leaves it.
            ["retreat", lo, hi, rest @ ..] => {
                let (lo, hi) = (number(Some(lo))?, number(Some(hi))?);
                floor = Some((lo, hi));
                let masks = match rest {
                    [] => 2,
                    ["at", n] => number(Some(n))? as u64,
                    _ => return Err(located("retreat LO HI [at N]".into())),
                };
                let timeout = 80 + ((hi - lo).abs() / WALK_PER_TICK) as u64;
                let low = format!("u32(HK_HEALTH) <= {masks}");
                let _ = writeln!(out, "hold left until expr !({low} && $chaser_right) || i32(HK_PLAYER_X) <= {} timeout {timeout} # {label}: away from the right", ((lo + EDGE_BAND) * ONE as f64).round() as i64);
                let _ = writeln!(out, "hold right until expr !({low} && $chaser_left) || i32(HK_PLAYER_X) >= {} timeout {timeout} # {label}: away from the left", ((hi - EDGE_BAND) * ONE as f64).round() as i64);
            }
            // `clear NAME TX TY [LO HI]`: before a hop that ends at (TX, TY), react (at most CLEAR_ROUNDS rounds) while a live actor is in the hop's box:
            // the arc from where the Knight stands to the landing, 7 units either side (a Mosquito hunts from further than a jump is long), 4 below and 8 above. A Mosquito that
            // hangs over the arc dives at a Knight who jumps into it, and a hit in the air drops him a floor that no retry
            // climbs back; waiting does not move it (it idles until he is close), so each pass is a round of `fight` (LO and
            // HI: the floor he stands on; without them a strike in place) and `snipe`, which lures it down and kills it.
            // It always ends: at the next pass that starts on a multiple of 128 gameplay pad polls (`HK_WALK_POLLS`) the hop goes
            // ahead, so an actor that never comes cannot hang the walk. The hop's own retry loop and the checks after it
            // remain the judge.
            ["clear", name, tx, ty, rest @ ..] => {
                let (tx, ty) = ((number(Some(tx))? * ONE as f64).round() as i64, (number(Some(ty))? * ONE as f64).round() as i64);
                let round = match rest {
                    [] => {
                        floor = None;
                        "strike\n".to_string()
                    }
                    [lo, hi] => {
                        floor = Some((number(Some(lo))?, number(Some(hi))?));
                        format!("fight 1 {lo} {hi}\n")
                    }
                    _ => return Err(located("clear NAME TX TY [LO HI]".into())),
                };
                let hot = format!(
                    "any(i in 0..33: let ax = i32($row), ay = i32($row + 4), x0 = (i32(HK_PLAYER_X) < {tx} ? i32(HK_PLAYER_X) : {tx}) - 458752, x1 = (i32(HK_PLAYER_X) > {tx} ? i32(HK_PLAYER_X) : {tx}) + 458752, y0 = (i32(HK_PLAYER_Y) < {ty} ? i32(HK_PLAYER_Y) : {ty}) - 262144, y1 = (i32(HK_PLAYER_Y) > {ty} ? i32(HK_PLAYER_Y) : {ty}) + 524288 in $live && ax != 2147483647 && ax >= x0 && ax <= x1 && ay >= y0 && ay <= y1)"
                );
                // Rounds are unrolled behind `if`, not looped: a loop's end test at a multiple of 128 polls is skipped by any
                // round longer than a poll (a 1500 tick timeout aborted the walk at a Mosquito that hung out of reach), and a
                // loop that runs out of passes aborts too. A foe that is still there after the last round is left to the hop.
                let rounds = macros(&format!("{round}snipe\nwait 6\n"))?;
                // The landing: a foe on the ledge he hops to is landed on, and its hit throws him back off. A buried Moss
                // Walker there (HK_ACT_BURIED) that his take-off is within the wake range of surfaces while he flies (d31a-h008
                // on disc-9ef8, 12-05; d31b-h027 on 54c0b5021d6e and 99b707a12567): he waits where he stands for it to come up
                // and walk off the landing. Each wait ends at a multiple of 128 polls, so a foe that stays is left to the hop.
                let (lx, ly) = ((LANDING_X * ONE as f64).round() as i64, (LANDING_Y * ONE as f64).round() as i64);
                let landing = format!(
                    "any(i in 0..32: let ax = i32(HK_ACT + 8 * i), ay = i32(HK_ACT + 8 * i + 4), bx = i32(HK_ACT_BURIED + 8 * i), by = i32(HK_ACT_BURIED + 8 * i + 4) in (ax != 2147483647 && abs(ax - {tx}) <= {lx} && abs(ay - {ty}) <= {ly}) || (bx != 2147483647 && abs(bx - {tx}) <= {lx} && abs(by - {ty}) <= {ly} && abs(bx - i32(HK_PLAYER_X)) <= {WALKER_WAKE} && abs(by - i32(HK_PLAYER_Y)) <= {WALKER_WAKE}))"
                );
                let mut clearing = String::new();
                for pass in 1..=LANDING_WAITS {
                    let _ = writeln!(clearing, "if expr {landing} # {name}: a foe on the landing, pass {pass}");
                    let _ = writeln!(clearing, "{OFF_BOUNDARY}");
                    // The wait ends under fire for the step off the line, and what was lost in it is healed before the next: an
                    // Obble over the ledge past Fungus1_31's d31b-h027 took three masks from a Knight who stood through four
                    // of these with SOUL for a Focus, and he landed on the last one.
                    let _ = writeln!(clearing, "wait until expr !({landing}) || (u32(HK_WALK_POLLS) & 127) == 0{} timeout 300", if floor.is_some() { " || $under_fire" } else { "" });
                    dodge(&mut clearing, name, floor);
                    if let Some((lo, hi)) = floor {
                        // Hurt with SOUL for a Focus and a foe too near for one: away from the landing first, to the floor's end at most.
                        let hurt = "u32(HK_HEALTH) < u32(HK_HEALTH_MAX) && u32(HK_SOUL) >= 33 && $foe_near";
                        let (ends, timeout) = ([(lo + EDGE_BAND) * ONE as f64, (hi - EDGE_BAND) * ONE as f64], 80 + ((hi - lo).abs() / WALK_PER_TICK) as u64);
                        let _ = writeln!(clearing, "hold left until expr !({hurt} && i32(HK_PLAYER_X) <= {tx} && i32(HK_PLAYER_X) > {}) timeout {timeout} # {name}: away from the landing, left", ends[0].round() as i64);
                        let _ = writeln!(clearing, "hold right until expr !({hurt} && i32(HK_PLAYER_X) > {tx} && i32(HK_PLAYER_X) < {}) timeout {timeout} # {name}: away from the landing, right", ends[1].round() as i64);
                        heal(&mut clearing, name, floor);
                    }
                    let _ = writeln!(clearing, "end");
                }
                // A foe closing in (within 5 units at his height, `chaser_*`) is met on the ground before the hop: a Mosquito
                // that hung out of every round's reach dived while the landing passes waited, and the hop walked into it
                // (hornet-sightings d06b2-h002 on lib-q1h, 12-06: hit, thrown off the ledge to y 4.39). He waits for it to
                // come into a swing's reach and strikes; each wait ends at a multiple of 128 gameplay polls, so a foe that
                // stays off is left to the hop.
                for pass in 1..=CLOSE_WAITS {
                    let _ = writeln!(clearing, "if expr $chaser_left || $chaser_right # {name}: a foe closing in, pass {pass}");
                    let _ = writeln!(clearing, "{OFF_BOUNDARY}");
                    let _ = writeln!(clearing, "wait until expr !($chaser_left || $chaser_right) || $strike_left || $strike_right || $strike_up || (u32(HK_WALK_POLLS) & 127) == 0 timeout 300");
                    strike_both(&mut clearing, name, floor);
                    let _ = writeln!(clearing, "end");
                }
                let mut again = String::new();
                for pass in 1..=RETRY_ROUNDS {
                    let _ = writeln!(again, "if expr {hot} # {name}: again, round {pass}");
                    again.push_str(&rounds);
                    let _ = writeln!(again, "end");
                }
                again.push_str(&clearing);
                retry = Some(again);
                for pass in 1..=CLEAR_ROUNDS {
                    let _ = writeln!(out, "if expr {hot} # {name}: round {pass}");
                    out.push_str(&rounds);
                    let _ = writeln!(out, "end");
                }
                out.push_str(&clearing);
                // Last, right before the hop (after the rounds, which take time an Obble uses to wind up again): a volley
                // thrown during the run-up or the flight takes the Knight in the air, where nothing can avoid it: while a
                // thrower near him is due within 90 ticks or a volley shot is within 8 units, he waits where he stands,
                // stepping off a volley's line when one crosses him. A throw comes at least 166 ticks after the last one,
                // so a wait ends with the volley and the shots' passing. Unrolled behind `if` like the rounds, and each
                // wait also ends at the next multiple of 128 pad polls, so the clear always ends: a volley still due
                // after the last pass is left to the hop.
                // Where the floor leaves no room for a step off a line (narrower than twice DODGE_BAND plus 0.3, or not
                // known), standing through a volley is a hit as often as the hop is: there he waits only for shots
                // already in flight near him and hops while a throw is still coming (a 0.8-wide ledge under an Obble
                // took the volley while it waited for it).
                let roomy = floor.filter(|(lo, hi)| hi - lo >= 2.0 * DODGE_BAND + 0.3);
                let near = if roomy.is_some() { "$volley_near || $shot_near" } else { "$shot_near" };
                let fire = if roomy.is_some() { " || $under_fire" } else { "" };
                for pass in 1..=VOLLEY_WAITS {
                    let _ = writeln!(out, "if expr {near} # {name}: wait out a volley, pass {pass}");
                    dodge(&mut out, name, roomy);
                    let _ = writeln!(out, "{OFF_BOUNDARY}");
                    let _ = writeln!(out, "wait until expr !({near}){fire} || (u32(HK_WALK_POLLS) & 127) == 0 timeout 300");
                    let _ = writeln!(out, "end");
                }
                // A shot already in flight that is in the hop's box (the arc, 1.5 units either side and below, 4 above) or
                // within 4 units of it and coming its way is waited out on the ground, with no cap on the pad poll count:
                // the passes above end at a multiple of 128 polls, which is a different tick on every layout, and on
                // lib-p7h the last one let the hop go with an Obble shot 4 units behind the Knight moving with the arc
                // (d31b-h011: hit on the landing, thrown off the ledge). A shot passes or dies in well under the timeout,
                // and the next volley is at least 166 ticks away.
                let _ = writeln!(
                    out,
                    "wait until expr !{} timeout 400 # {name}: no shot in flight crosses the hop",
                    shot_across(tx, ty)
                );
            }
            ["strike"] => strike_both(&mut out, label, floor),
            ["snipe"] => snipe(&mut out, label, floor),
            ["heal"] => heal(&mut out, label, floor),
            ["guard", rest @ ..] => {
                let rounds = if rest.is_empty() { 2 } else { number(rest.first())? as u64 };
                // `guard N X`: back to x X after every round (a hit pushes him, a tap of the pad
                // moves him), so a small platform stays under his feet.
                let mark = match rest.get(1) {
                    Some(x) => Some(number(Some(x))?),
                    None => None,
                };
                // Stand where he is, strike whatever comes into reach on either side, heal if he
                // may: nothing here moves him anywhere that matters, so a small platform stays
                // under his feet.
                for _ in 0..rounds {
                    dodge(&mut out, label, floor);
                    strike_both(&mut out, label, floor);
                    heal(&mut out, label, floor);
                    // Time to pass: a foe that is not here yet arrives while the rounds run.
                    let _ = writeln!(out, "wait 4");
                    if let Some(x) = mark {
                        walk_to(&mut out, x, x, 0.4, &format!("{label}: back on the mark"));
                    }
                }
            }
            ["fight", rest @ ..] => {
                // `fight [N] [LO HI] [noheal]`: N rounds (3); with LO and HI the Knight never closes on a foe past
                // those x (the floor under him), so a foe across a gap or on another ledge is left alone;
                // `noheal` leaves SOUL alone (a proof that counts it).
                let heals = !rest.contains(&"noheal");
                let numbers: Vec<f64> = rest.iter().filter_map(|t| t.parse().ok()).collect();
                let (rounds, bounds) = match numbers.as_slice() {
                    [] => (3, None),
                    [n] => (*n as u64, None),
                    [n, lo, hi] => (*n as u64, Some((*lo, *hi))),
                    _ => return Err(located("fight [N] [LO HI] [noheal]".into())),
                };
                if bounds.is_some() {
                    floor = bounds;
                }
                let (stop_right, stop_left) = match bounds {
                    Some((lo, hi)) => (
                        format!(" || i32(HK_PLAYER_X) >= {}", ((hi - CLOSE_BAND) * ONE as f64).round() as i64),
                        format!(" || i32(HK_PLAYER_X) <= {}", ((lo + CLOSE_BAND) * ONE as f64).round() as i64),
                    ),
                    None => (String::new(), String::new()),
                };
                // On a known floor a close ends under fire (`under_fire` is false with nothing thrown near), for the step
                // off the line.
                // and a close never walks into the gas of a Shaker off the floor (one within 5.6 units gassing beyond LO or HI).
                let fire = match bounds {
                    Some((lo, hi)) => format!(
                        " || $under_fire || (let g = $gas_x in g != 2147483647 && (g < {} || g > {}))",
                        (lo * ONE as f64).round() as i64,
                        (hi * ONE as f64).round() as i64
                    ),
                    None => String::new(),
                };
                for round in 1..=rounds {
                    let _ = writeln!(out, "hold right until expr $gap_right == 0{stop_right}{fire} timeout 300 # {label}: round {round}, close on the right");
                    dodge(&mut out, label, bounds);
                    cast_one(&mut out, label, "right");
                    strike_one(&mut out, label, "right", bounds);
                    let _ = writeln!(out, "hold left until expr $gap_left == 0{stop_left}{fire} timeout 300 # {label}: round {round}, close on the left");
                    dodge(&mut out, label, bounds);
                    cast_one(&mut out, label, "left");
                    strike_one(&mut out, label, "left", bounds);
                    if heals {
                        heal(&mut out, label, bounds);
                    }
                }
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

/// The script at `path` with every `include FILE` line (relative to the including file) replaced by
/// that file's lines, so a prologue is written once.
pub fn expand(path: &Path) -> Result<String> {
    expand_depth(path, 0)
}

fn expand_depth(path: &Path, depth: u32) -> Result<String> {
    if depth > 8 {
        return Err(format!("{}: includes nest too deep", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = String::new();
    for line in text.lines() {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["include", file] => {
                let base = path.parent().unwrap_or(Path::new("."));
                out.push_str(&expand_depth(&base.join(file), depth + 1)?);
            }
            // A round of reactions written once and played N times (a fight is as many rounds as it takes).
            ["include", file, "times", count] => {
                let count: usize = count.parse().map_err(|_| format!("{}: include FILE times N", path.display()))?;
                let base = path.parent().unwrap_or(Path::new("."));
                let round = expand_depth(&base.join(file), depth + 1)?;
                for _ in 0..count {
                    out.push_str(&round);
                }
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

fn options_of(tokens: &[&str], allowed: &[(&str, &str)]) -> Result<BTreeMap<String, u64>> {
    let found = options(tokens)?;
    for key in found.keys() {
        if !allowed.iter().any(|(k, _)| k == key) {
            return Err(format!("unexpected `{key}`"));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frame sync at the start whatever `HK_WALK_SYNC` says (the build runs the tests with it set to poll).
    fn compile_text(text: &str) -> Result<String> {
        compile_text_from(text, StartSync::Frame)
    }

    fn compile_text_from(text: &str, start: StartSync) -> Result<String> {
        compile_from(
            text,
            &Setup { disc: Path::new("/d.cue"), symbols: Path::new("/g.map"), cards: Path::new("/cards") },
            start,
        )
    }

    #[test]
    #[ignore = "needs the disc build's data/modules.rs and HK_TEST_ART_FX_ID"]
    fn real_build_layout_check() {
        let id: usize = std::env::var("HK_TEST_ART_FX_ID").unwrap().parse().unwrap();
        let mask = 1u8 << (id % 8);
        for line in ["check pack-resident resident ART_FX", "wait until resident ART_FX timeout 1800"] {
            let out = compile_text(&format!("name test\n{line}\n")).unwrap();
            let expression = format!("expr = \"(u8(HK_MODULE_RESIDENT + {}) & {mask}) == {mask}\"", id / 8);
            assert!(out.lines().any(|s| s == expression), "{out}");
            println!("{line} -> {expression}");
        }
    }

    #[test]
    fn crossroads_baldur_does_not_accept_the_mound_kill() {
        let defs = include_str!("../../tools/walks/baldur-defs.walk");
        let source = defs.lines().find_map(|l| l.strip_prefix("def dead blocker-dead ")).unwrap();
        let cross = r#"{"scene":19,"source":"level50:4585"}"#;
        let mound = r#"{"scene":44,"source":"level76:14853"}"#;
        for (a, b, table, cross_bit, mound_bit) in [
            (cross, mound, "(19,4585),(44,14853),", 1, 2),
            (mound, cross, "(44,14853),(19,4585),", 2, 1),
        ] {
            let report = format!(r#"{{"blockers":[{a},{b}]}}"#);
            let guest = format!("pub static SOURCES:&[(u16,u32)]=&[{table}];");
            let mask = blocker_mask(&report, &guest, source).unwrap();
            assert_eq!(mask, cross_bit);
            assert_eq!(mound_bit & mask, 0);
            assert_ne!((mound_bit | cross_bit) & mask, 0);
            assert!(blocker_mask(&report, &guest, "level76:4585").is_err());
            assert!(blocker_mask(&report, &guest.replace("4585", "4586"), source).is_err());
            assert!(blocker_mask(&report.replace(mound, cross), &guest, source).unwrap_err().contains("duplicate"));
        }
        for script in [
            include_str!("../../tools/walks/chain-kings-to-greenpath.walk"),
            include_str!("../../tools/walks/walk-greenpath-west.walk"),
            include_str!("../../tools/walks/walk-baldur-spell.walk"),
            include_str!("../../tools/walks/walk-pigeon-tree.walk"),
        ] {
            assert!(script.contains("loop baldur until expr $dead "));
            assert!(!script.contains("HK_BLOCKERS_DEAD"));
        }
    }

    #[test]
    fn mound_exits_require_the_earned_gate_before_the_west_crossing() {
        let walks = crate::root().join("tools/walks");
        for (name, writes) in [
            ("walk-new-game-to-greenpath", Some(3)),
            ("walk-new-game-to-hornet", Some(3)),
            ("walk-title-pages-new-game-to-hornet", Some(3)),
            ("walk-mound-exit", Some(0)),
            ("walk-mound-no-rest", None),
        ] {
            let script = expand(&walks.join(format!("{name}.walk"))).unwrap();
            let mut lines = script.lines().map(|line| line.split('#').next().unwrap().trim());
            for needs in [
                "check spell-rising ",
                "def mound_dead blocker-dead level76:14853",
                "check victory expr $mound_dead ",
                "HK_BONE_GATE_OPENS == 0",
                "wait until HK_BONE_GATE_OPEN == 1 ",
                "HK_BONE_GATE_OPENS == 1",
                "check west-side ",
                "check mound-west ",
            ] {
                assert!(lines.any(|l| l.contains(needs)), "{name} missed {needs}");
            }
            if let Some(writes) = writes {
                assert!(script.contains(&format!("def mound_writes u32(HK_SAVE_WRITES) == {writes}")));
                for needs in ["check mound-ask ", "press down", "press cross", "check mound-declined expr $mound_writes"] {
                    assert!(lines.any(|l| l.starts_with(needs)), "{name} missed {needs}");
                }
            } else {
                assert!(!script.contains("check mound-ask "));
                assert!(script.contains("HK_BENCH_RESTS == 0 ; HK_SAVE_WRITES == 0"));
            }
        }
    }

    #[test]
    fn title_card_follows_the_generated_event_order() {
        for index in [0, 8, 9, 253] {
            let row = format!("pub const HORNET:u8={index};\n");
            assert_eq!(title_card_id(&row, "HORNET").unwrap(), index + 1);
            assert!(title_card_id(&row, "HOR").is_err());
            assert!(title_card_id(&row.repeat(2), "HORNET").is_err());
        }
        for invalid in ["254", "255", "-1", ""] {
            assert!(title_card_id(&format!("pub const HORNET:u8={invalid};"), "HORNET").is_err());
        }
        assert!(compile_text("name test\nwait until title-card\n").unwrap_err().contains("one event"));
    }

    #[test]
    fn resident_follows_the_generated_module_order() {
        for (id, byte, mask) in [(0, 0, 1), (41, 5, 2), (44, 5, 16), (63, 7, 128)] {
            let mut table = "pub const MODULE_COUNT:usize=64;\npub const CODE_MODULES:usize=0;\n".to_owned();
            for i in 0..64 {
                let name = if i == id { "ART_FX".to_owned() } else { format!("ART_FX_{i}") };
                writeln!(table, "pub const {name}:usize={i};").unwrap();
            }
            table.push_str("pub const DATA_CHUNKS:usize=5;\n");
            assert_eq!(resident_expr(&table, "ART_FX").unwrap(), format!("(u8(HK_MODULE_RESIDENT + {byte}) & {mask}) == {mask}"));
            for bad in ["ART", "CODE_MODULES", "DATA_CHUNKS"] {
                assert!(resident_expr(&table, bad).is_err());
            }
            assert!(resident_expr(&table.replace("=64;", "=65;"), "ART_FX").is_err());
            assert!(resident_expr(&table.replace("=63;", "=64;"), "ART_FX").is_err());
        }
        assert!(compile_text("name test\nwait until resident\n").unwrap_err().contains("one module"));
    }

    #[test]
    fn sim_ticks_is_refused_for_exact_values_and_moduli_but_not_thresholds() {
        for bad in [
            "hold circle until expr (u32(HK_SIM_TICKS) & 7) == 0 timeout 30",
            "wait until expr u32(HK_SIM_TICKS) == 100 timeout 30",
            "wait until expr u32(HK_SIM_TICKS) % 8 == 0 timeout 30",
        ] {
            let error = compile_text(&format!("name t\n{bad}\n")).unwrap_err();
            assert!(error.contains("HK_SIM_TICKS"), "{bad}: {error}");
        }
        let error = compile_text("name t\nwait until expr (u32(HK_INPUT_POLLS) & 7) == 0 timeout 30\n").unwrap_err();
        assert!(error.contains("HK_WALK_POLLS"), "{error}");
        for good in [
            "wait until expr u32(HK_SIM_TICKS) >= 100 timeout 30",
            "wait until expr u32(HK_SOUL) > 3 && u32(HK_SIM_TICKS) > 5 timeout 30",
            "hold circle until expr (u32(HK_WALK_POLLS) & 7) == 0 timeout 30",
        ] {
            assert!(compile_text(&format!("name t\n{good}\n")).is_ok(), "{good}");
        }
    }

    #[test]
    fn a_walk_toward_x_holds_until_the_word_crosses_in_q16() {
        let toml = compile_text("name t\nhold right until x ge 12.5 # walk\n").unwrap();
        assert!(toml.contains("press = [\"right\"]"));
        assert!(toml.contains("[step.hold_until]"));
        assert!(toml.contains("sym = \"HK_PLAYER_X\""));
        assert!(toml.contains("signed = true"));
        assert!(toml.contains("op = \"ge\"\nvalue = 819200"));
        assert!(toml.contains("label = \"walk\""));
    }

    #[test]
    fn a_poll_synchronous_position_exit_waits_for_the_simulation_to_catch_up() {
        // Frame sync reads the word as it is; poll sync adds the queue guard, to a word condition and not to a reaction expression.
        let frame = compile_text("name t\nhold right until x ge 12.5\n").unwrap();
        assert!(!frame.contains("HK_INPUT_PENDING"), "{frame}");
        let guard = format!("u32(HK_INPUT_PENDING) == {SIM_CAUGHT_UP}");
        let ram = compile_text("name t\nsync poll\nhold right until x ge 12.5\n").unwrap();
        assert!(ram.contains("expr = \"i32(HK_PLAYER_X) + (i32(HK_INPUT_PENDING) - 1) * 9065 >= 819200\""), "{ram}");
        let left = compile_text("name t\nsync poll\nhold left until x le 12.5\n").unwrap();
        assert!(left.contains("expr = \"i32(HK_PLAYER_X) - (i32(HK_INPUT_PENDING) - 1) * 9065 <= 819200\""), "{left}");
        let vertical = compile_text("name t\nsync poll\nhold up until y ge 3\n").unwrap();
        assert!(vertical.contains(&format!("i32(HK_PLAYER_Y) >= 196608 && {guard}")), "{vertical}");
        let between = compile_text("name t\nsync poll\nhold left until y between 1 2\n").unwrap();
        assert!(between.contains(&format!("i32(HK_PLAYER_Y) >= 65536 && i32(HK_PLAYER_Y) <= 131072 && {guard}")), "{between}");
        // A reaction written as an expression is left as it is.
        let expr = compile_text("name t\nsync poll\nhold left until expr i32(HK_PLAYER_X) <= 5 || i32(HK_PLAYER_Y) > 3\n").unwrap();
        assert!(!expr.contains("HK_INPUT_PENDING"), "{expr}");
        // Not a position: left alone.
        let other = compile_text("name t\nsync poll\nhold circle until HK_FOCUS_LOCKED eq 0\n").unwrap();
        assert!(!other.contains("HK_INPUT_PENDING"), "{other}");
    }

    #[test]
    fn a_walk_that_needs_the_intro_refuses_a_disc_built_without_it() {
        let dir = std::env::temp_dir().join(format!("hk-walk-intro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cue = dir.join("d.cue");
        let setup = Setup { disc: &cue, symbols: Path::new("/g.map"), cards: Path::new("/cards") };
        let text = "name t\nneeds intro\nwait 3\n";
        // No record: taken as it is.
        assert!(compile(text, &setup).is_ok());
        std::fs::write(dir.join("d.provenance.json"), "{\"artifacts\": {}}").unwrap();
        let error = compile(text, &setup).unwrap_err();
        assert!(error.contains("no intro_cook") && error.contains("--intro"), "{error}");
        std::fs::write(dir.join("d.provenance.json"), "{\"intro_cook\": {}}").unwrap();
        assert!(compile(text, &setup).is_ok());
        // A walk that does not say so is not held to it.
        std::fs::write(dir.join("d.provenance.json"), "{}").unwrap();
        assert!(compile("name t\nwait 3\n", &setup).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(compile("name t\nneeds sleep\n", &setup).unwrap_err().contains("needs intro"));
    }

    #[test]
    fn development_lines_are_left_out_of_a_shipping_disc_and_counted() {
        let dir = std::env::temp_dir().join(format!("hk-walk-dev-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("game.map");
        let compile = |text: &str| {
            compile(text, &Setup { disc: Path::new("/d.cue"), symbols: &map, cards: Path::new("/cards") })
        };
        let text = "name t\ntitle one\nwait 3\ndev check tree HK_WALKER_TREE_TICKS ge 60\ncheck alive HK_DEATHS == 0\n";
        std::fs::write(&map, "80010000 HK_DEATHS").unwrap();
        let shipping = compile(text).unwrap();
        assert!(!shipping.contains("HK_WALKER_TREE_TICKS") && shipping.contains("HK_DEATHS"), "{shipping}");
        assert!(shipping.contains("title = \"one [shipping disc: 1 development lines left out]\""), "{shipping}");
        assert!(compile("name t\nneeds dev\nwait 3\n").unwrap_err().contains("shipping disc"));
        std::fs::write(&map, "80010000 HK_WALKER_TREE_TICKS").unwrap();
        // On a development disc the prefix changes nothing.
        assert_eq!(compile(text).unwrap(), compile(&text.replace("dev check", "check")).unwrap());
        assert!(compile("name t\nneeds dev\nwait 3\n").is_ok());
        assert!(compile("name t\ndev press cross\n").unwrap_err().contains("dev check"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(needs_development("name t\nneeds dev # why\n") && !needs_development("name t\n# needs dev\nneeds intro\n"));
    }

    #[test]
    fn between_and_symbols_take_integers() {
        let toml = compile_text("name t\nwait until HK_REGION_ID == 79 timeout 900\n").unwrap();
        assert!(toml.contains("timeout = 900"));
        assert!(toml.contains("[step.wait_until]"));
        assert!(toml.contains("op = \"eq\"\nvalue = 79"));
        let toml = compile_text("name t\nwait until y between 10 11.5\n").unwrap();
        assert!(toml.contains("value = 655360\nvalue_hi = 753664"));
    }

    #[test]
    fn taps_swings_and_probes_become_steps() {
        let toml =
            compile_text("name t\nrepeat 3 press square for 2 rest 22\nprobe p x y HK_HEALTH\n").unwrap();
        assert!(toml.contains("hold = 2\nwait = 22\nrepeat = 3"));
        assert_eq!(toml.matches("[[step.assert]]").count(), 3);
        assert!(toml.contains("checkpoint = \"p\""));
    }

    #[test]
    fn a_show_records_without_failing() {
        let toml = compile_text("name t\nshow s x HK_HEALTH\n").unwrap();
        assert_eq!(toml.matches("expect_fail = true").count(), 2);
        assert_eq!(toml.matches("op = \"between\"").count(), 2);
        assert!(toml.contains("note = \"show HK_HEALTH\""));
        assert!(compile_text("name t\nloop a until x ge 1 max 3 timeout 9\nshow p x\nend\n").unwrap_err().contains("no probe"));
    }

    #[test]
    fn checks_split_on_semicolons_and_aliases_resolve() {
        let toml = compile_text("name t\nsym hp HK_HEALTH\ncheck end hp ge 3 ; x lt 40\n").unwrap();
        assert_eq!(toml.matches("[[step.assert]]").count(), 2);
        assert!(toml.contains("sym = \"HK_HEALTH\""));
    }

    #[test]
    fn a_drop_waits_for_the_ground_before_the_next_goal() {
        let toml = compile_text("name t\nat 10 12.39\ndrop 12 9.39\nleap 12 right 60 20 9.39\n").unwrap();
        // x ge 11.9, then the landing band 9.24 to 9.54 (in Q16), then the leap's own take-off press.
        let land = toml.find("value = 605553\nvalue_hi = 625213").expect("a landing band");
        let jump = toml.find("press = [\"right\", \"cross\"]").expect("a jump");
        assert!(land < jump, "{toml}");
    }

    #[test]
    fn realtime_reactions_use_live_polls_without_arming_lockstep() {
        let route = "name t\nsync poll\nhold right until expr (u32(HK_WALK_POLLS) & 7) == 0 timeout 30\nwait until expr (u32(HK_WALK_POLLS) & 127) != 0 timeout 8";
        let live = compile_text_from(route, StartSync::Realtime).unwrap();
        assert_eq!(live.matches("u32(HK_INPUT_POLLS)").count(), 2);
        assert!(live.contains("sync = \"poll\"") && live.contains("press = [\"right\"]"));
        assert!(!live.contains("l3") && !live.contains("r3"));
        let dev = compile_text_from(route, StartSync::Poll).unwrap();
        assert!(dev.contains("u32(HK_WALK_POLLS)") && dev.contains(LOCKSTEP_ASK));
        for line in ["lockstep on", "wait until expr u32(HK_WALK_POLLS) >= 123",
                     "check progress expr u32(HK_WALK_POLLS) >= 1", "wait until expr u32(HK_INPUT_POLLS) >= 2"] {
            assert!(compile_text_from(&format!("name t\n{line}"), StartSync::Realtime).is_err());
        }
    }

    #[test]
    fn leap_strike_only_swings_on_the_run_up() {
        let route = "name t\nat 46.55 6.39\nleap 48.35 right 60 56.65 6.39 cross 24";
        let plain = compile_text(route).unwrap();
        let swing = compile_text(&format!("{route} strike")).unwrap();
        let run = swing.find("press = [\"right\", \"square\"]").unwrap();
        let jump = swing.find("press = [\"right\", \"cross\"]").unwrap();
        assert!(run < jump && swing[run..jump].contains("value = 3149005\n"));
        assert_eq!(swing.matches("\"square\"").count(), 1);
        assert!(!plain.contains("\"square\""));
    }

    #[test]
    fn macros_walk_from_both_sides_and_react_for_free() {
        let toml = compile_text(
            "name t\nat 10 5.39\nwalk 20\nhop 24 9.98\nleap 24 left 36 19 14.35\nbash 3\nguard 1\nfight 1\n",
        )
        .unwrap();
        // walk 20: right until 19.9, left until 20.1, whichever side he is on.
        assert!(toml.contains("op = \"ge\"\nvalue = 1304166"), "{toml}");
        assert!(toml.contains("op = \"le\"\nvalue = 1317274"), "{toml}");
        assert!(toml.contains("press = [\"right\", \"cross\"]"));
        assert!(toml.contains("press = [\"left\", \"cross\"]"));
        assert!(toml.contains("hold = 2\nwait = 22"));
        assert!(toml.contains("press = [\"square\"]"));
        // The reactions are expressions over the raw actor table, with the standing definitions filled in.
        assert!(toml.contains("kind = \"expr\""));
        assert!(toml.contains("sym = \"HK_NAIL_BUSY\""));
        assert!(toml.contains("HK_ACT") && toml.contains("HK_PLAYER_FACING") && toml.contains("HK_SOUL"));
        assert!(!toml.contains('$'), "{toml}");
        assert!(compile_text("name t\nhop 3 3\n").unwrap_err().contains("at X Y"));
    }

    #[test]
    fn a_retreat_walks_away_from_a_close_foe_only_when_masks_are_few_and_stays_on_the_floor() {
        let toml = compile_text("name t\nat 10 5.39\nretreat 8.5 14.5\n").unwrap();
        // Left from a foe on the right until the floor's end (8.5 units = 557056), right from one on the left.
        assert!(toml.contains("u32(HK_HEALTH) <= 2"), "{toml}");
        assert!(toml.contains("i32(HK_PLAYER_X) <= 566886"), "{toml}");
        assert!(toml.contains("i32(HK_PLAYER_X) >= 940442"), "{toml}");
        assert!(!toml.contains('$'), "{toml}");
        assert!(compile_text("name t\nretreat 1 two\n").unwrap_err().contains("number"));
    }

    #[test]
    fn a_clear_reacts_while_the_hop_box_is_occupied_and_always_ends() {
        let toml = compile_text("name t\nat 10 5.39\nclear d1-arc 21.5 9.75 8.5 14.5\nwalk 12\n").unwrap();
        // Rounds behind guards, not a loop: it ends after its last round whatever the foe does.
        assert_eq!(toml.matches("[step.when]").count(), (CLEAR_ROUNDS + LANDING_WAITS + CLOSE_WAITS + VOLLEY_WAITS) as usize, "{toml}");
        // The landing waits test the box around the hop's target (21.5, 9.75), standing foes and buried walkers alike.
        assert!(toml.contains("abs(ax - 1409024) <= 131072 && abs(ay - 638976) <= 98304"), "{toml}");
        assert!(toml.contains("HK_ACT_BURIED") && toml.contains("abs(bx - i32(HK_PLAYER_X)) <= 541983"), "{toml}");
        // With a floor the volley waits step off a volley's line, never past the floor's ends.
        assert!(toml.contains("HK_VOLLEY_SHOT") && toml.contains("i32(HK_PLAYER_X) < 917504)"), "{toml}");
        assert!(!toml.contains("max_iter"), "{toml}");
        assert!(!toml.contains('$'), "{toml}");
        assert!(compile_text("name t\nclear a 1\n").unwrap_err().contains("clear"));
    }

    #[test]
    fn a_hop_that_missed_waits_and_clears_its_box_again_before_the_next_try() {
        let hop = "name t\nat 10 5.39\nclear d1-arc 21.5 9.75 8.5 14.5\nloop d1 until expr i32(HK_PLAYER_X) >= 1409024 max 3 timeout 900\nif expr i32(HK_PLAYER_X) < 0\nwalk 9\nend\nwalk 12\nhold right+cross for 12\nend\nwalk 22\n";
        let text = macros(hop).unwrap();
        // The guard closes the hop's own loop (not the `if` inside it), and the goal it tests is the loop's.
        let guard = text.find("if expr !(i32(HK_PLAYER_X) >= 1409024) # d1: missed").expect(&text);
        assert!(text[..guard].contains("hold right+cross for 12") && text[guard..].contains(&format!("wait {RETRY_WAIT}\n")), "{text}");
        assert!(text[guard..].find("end\nend\n").is_some_and(|e| text[guard + e..].contains("walk 22")), "{text}");
        assert_eq!(text.matches(": again, round ").count(), RETRY_ROUNDS as usize, "{text}");
        let toml = compile_text(hop).unwrap();
        assert!(toml.contains("max_iter = 3"), "{toml}");
        // A loop with no `clear` before it, or one that a line separates from it, takes no guard.
        for plain in [
            "name t\nloop d1 until expr i32(HK_PLAYER_X) >= 1 max 3 timeout 900\nwalk 12\nend\n",
            "name t\nat 10 5.39\nclear d1-arc 21.5 9.75 8.5 14.5\nwalk 11\nloop d1 until expr i32(HK_PLAYER_X) >= 1 max 3 timeout 900\nwalk 12\nend\n",
        ] {
            assert!(!macros(plain).unwrap().contains("missed"), "{plain}");
        }
    }

    #[test]
    fn a_bounded_fight_never_closes_past_the_floor() {
        let toml = compile_text("name t\nat 10 5.39\nfight 2 8.5 14.5\n").unwrap();
        assert!(toml.contains("i32(HK_PLAYER_X) >= 917504"), "{toml}");
        assert!(toml.contains("i32(HK_PLAYER_X) <= 589824"), "{toml}");
        let plain = compile_text("name t\nat 10 5.39\nfight 2\n").unwrap();
        assert!(!plain.contains("950272"));
        assert!(compile_text("name t\nfight 2 8.5\n").unwrap_err().contains("fight"));
    }

    #[test]
    fn sync_poll_marks_the_steps_after_it() {
        let script = "name t\nwait 3\nsync poll\nwait 4\nhold right for 2\nwait until HK_GAME_MODE == 1\npress cross\nsync frame\nwait 5\n";
        // wait 3 only when the script starts in poll sync; the four steps after the directive always; `sync frame` ends it.
        let toml = compile_text(script).unwrap();
        assert_eq!(toml.matches("sync = \"poll\"").count(), 4, "{toml}");
        let toml = compile_text_from(script, StartSync::Poll).unwrap();
        assert_eq!(toml.matches("sync = \"poll\"").count(), 5, "{toml}");
        assert!(compile_text("name t\nsync sideways\n").unwrap_err().contains("sync"));
        // A probe or check between two synchronous steps is taken where the previous step ended (it must not move the chain by a poll).
        let toml = compile_text("name t\nsync poll\nprobe p x\ncheck c x ge 0\n").unwrap();
        assert_eq!(toml.matches("sync = \"poll\"\ncheckpoint").count(), 2, "{toml}");
    }

    #[test]
    fn a_poll_walk_holds_the_lockstep_buttons_on_every_step_unless_told_not_to() {
        let script = "name t\nwait 3\nsync poll\nwait 4\nwait until HK_GAME_MODE == 1\nhold right for 2\npress cross rest 5\n\
                      lockstep off\nwait 6\nhold left for 7\nlockstep on\nsync frame\nwait 8\n";
        let toml = compile_text(script).unwrap();
        // Frame steps never hold them; poll steps do, waits become holds of the two, a tap's rest keeps them down.
        assert!(toml.contains("wait = 3\n"), "{toml}");
        assert!(toml.contains("press = [\"l3\", \"r3\"]\nhold = 4\n"), "{toml}");
        assert!(toml.contains("press = [\"l3\", \"r3\"]\n[step.hold_until]\nkind = \"ram\"\nsym = \"HK_GAME_MODE\""), "{toml}");
        assert!(toml.contains("press = [\"right\", \"l3\", \"r3\"]\nhold = 2\n"), "{toml}");
        assert!(toml.contains("press = [\"cross\", \"l3\", \"r3\"]\nhold = 3\n"), "{toml}");
        assert!(toml.contains("press = [\"l3\", \"r3\"]\nhold = 5\n"), "{toml}");
        assert!(!toml.contains("wait = 5"), "{toml}");
        // `lockstep off` (a frame-time walk) plays as before.
        assert!(toml.contains("wait = 6\n"), "{toml}");
        assert!(toml.contains("press = [\"left\"]\nhold = 7\n"), "{toml}");
        assert!(toml.contains("wait = 8\n"), "{toml}");
        assert!(compile_text("name t\nlockstep maybe\n").unwrap_err().contains("lockstep"));
        let error = compile_text("name t\nlockstep off\nwait until expr (u32(HK_WALK_POLLS) & 7) == 0 timeout 30\n").unwrap_err();
        assert!(error.contains("lockstep off"), "{error}");
    }

    #[test]
    fn a_script_cannot_redefine_a_standing_definition() {
        let err = compile_text("name t\ndef chaser_left u32(HK_FK_PHASE) == 1\n").unwrap_err();
        assert!(err.contains("standing definition"), "{err}");
    }

    #[test]
    fn a_name_defined_twice_with_another_body_is_refused() {
        let err = compile_text("name t\ndef near 1\ndef near 2\n").unwrap_err();
        assert!(err.contains("already defined"), "{err}");
        assert!(compile_text("name t\ndef near 1\ndef near 1\n").is_ok());
    }

    #[test]
    fn expressions_and_definitions_reach_the_journey_verbatim() {
        let toml = compile_text(
            "name t\ndef near i32(HK_FK_DX) < 5 * 65536\ndef both $near && u32(HK_FK_PHASE) == 1\nhold left until expr !$both timeout 90 # give ground\nwait until expr $near\n",
        )
        .unwrap();
        assert!(toml.contains("kind = \"expr\"\nexpr = \"!((i32(HK_FK_DX) < 5 * 65536) && u32(HK_FK_PHASE) == 1)\""), "{toml}");
        assert!(toml.contains("timeout = 90"));
        assert!(toml.contains("expr = \"(i32(HK_FK_DX) < 5 * 65536)\""));
        assert!(compile_text("name t\nwait until expr\n").unwrap_err().contains("expression"));
    }

    #[test]
    fn a_world_unit_word_takes_world_unit_constants() {
        let toml = compile_text("name t\nhold cross until HK_FK_DX gt 4\n").unwrap();
        assert!(toml.contains("op = \"gt\"\nvalue = 262144"), "{toml}");
    }

    #[test]
    fn a_resumed_game_counts_its_scene_loads_from_the_card() {
        let dir = std::env::temp_dir().join("hk-walk-card-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.mcd"), b"card").unwrap();
        let setup = Setup { disc: Path::new("/d.cue"), symbols: Path::new("/g.map"), cards: &dir };
        let toml = compile("name t\ncard c.mcd loads 10\nhold right until HK_SCENE_LOADS ge 12\n", &setup).unwrap();
        assert!(toml.contains("card_fixture = { path = "), "{toml}");
        assert!(toml.contains("op = \"ge\"\nvalue = 2"), "{toml}");
    }

    #[test]
    fn a_reboot_hands_the_card_over_and_restarts_the_load_count() {
        let dir = std::env::temp_dir().join("hk-walk-reboot-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.mcd"), b"card").unwrap();
        let setup = Setup { disc: Path::new("/d.cue"), symbols: Path::new("/g.map"), cards: &dir };
        let toml = compile(
            "name t\ncard c.mcd loads 10\nhold right until HK_SCENE_LOADS ge 12\nreboot\nwait until HK_SCENE_LOADS ge 1\n",
            &setup,
        )
        .unwrap();
        assert!(toml.contains("[step.card]\naction = \"reboot\""), "{toml}");
        // Before the reboot the card's offset applies (12 - 10); after it the count is the new boot's own.
        assert!(toml.contains("op = \"ge\"\nvalue = 2"), "{toml}");
        assert!(toml.contains("op = \"ge\"\nvalue = 1"), "{toml}");
    }

    #[test]
    fn a_round_is_included_as_many_times_as_asked() {
        let dir = std::env::temp_dir().join("hk-walk-times-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("round.walk"), "wait 3\n").unwrap();
        std::fs::write(dir.join("main.walk"), "name t\ninclude round.walk times 4\n").unwrap();
        let text = expand(&dir.join("main.walk")).unwrap();
        assert_eq!(text.matches("wait 3").count(), 4);
    }

    #[test]
    fn repeated_reactions_keep_labels_and_separate_pads_and_timing() {
        let expr = ["u32(HK_X) == 1"; 24].join(" || ");
        let action = |pad, timeout, label| format!("hold {pad} until expr {expr} timeout {timeout} # {label}\n");
        let mut text = String::from("name test\n");
        for pad in ["left", "right"] {
            for label in ["first", "second", "third"] {
                text.push_str(&action(pad, 90, label));
            }
        }
        text.push_str(&action("left", 91, "different"));
        let toml = compile_text(&text).unwrap();
        assert_eq!(toml.matches("[[block]]").count(), 2);
        for id in 0..2 {
            assert_eq!(toml.matches(&format!("block = \"walk-shared-{id}\"")).count(), 2);
        }
        assert_eq!(toml.matches("label = \"third\"").count(), 2);
        assert_eq!(toml.matches("timeout = 91").count(), 1);
    }

    #[test]
    fn fixed_rounds_share_one_body_and_preserve_every_call() {
        let toml = compile_text("name t\nrounds phase 2000\nhold left for 2\nwait 3\nend\nwait 4\n").unwrap();
        assert_eq!(toml.matches("[[block.step]]").count(), 2);
        assert_eq!(toml.matches("block = \"phase\"").count(), 2000);
        assert_eq!(toml.matches("[[step]]").count(), 2001);
        assert!(!toml.contains("max_iter"));
        for count in ["0", "-1", "abc", "100001"] {
            assert!(compile_text(&format!("name t\nrounds phase {count}\nwait 2\nend\n")).is_err());
        }
        assert!(compile_text("name t\nrounds phase 2\nprobe p x\nend\n").is_err());
    }

    #[test]
    fn a_return_trip_can_repeat_named_blocks_without_redirecting_calls() {
        let toml = compile_text(
            "name t\nrounds hop 2\nwait 3\nend\nrounds hop-2 1\nwait 4\nend\nreboot\nloop hop until x ge 5 max 3 timeout 60\nwait 8\nend\n",
        )
        .unwrap();
        assert_eq!(toml.matches("name = \"hop\"").count(), 1);
        assert_eq!(toml.matches("block = \"hop\"").count(), 2);
        assert!(toml.contains("name = \"hop-2\"\n\n[[block.step]]\nlabel = \"wait 4\""), "{toml}");
        assert!(toml.contains("name = \"hop-3\"\n\n[[block.step]]\nlabel = \"wait 8\""), "{toml}");
        assert!(toml.contains("block = \"hop-3\"\nmax_iter = 3"), "{toml}");
    }

    #[test]
    fn a_loop_becomes_a_block_and_one_loop_step() {
        let toml = compile_text(
            "name t\nloop fight until expr u32(HK_X) == 0 max 40 timeout 6000\nhold cross for 3\nhold left until x ge 5 timeout 9\nend\nwait 2\n",
        )
        .unwrap();
        assert!(toml.contains("[[block]]\nname = \"fight\""), "{toml}");
        assert!(toml.contains("[[block.step]]") && toml.contains("[block.step.hold_until]"), "{toml}");
        assert!(toml.contains("block = \"fight\"\nmax_iter = 40\ntimeout = 6000\n[step.until]\nkind = \"expr\""), "{toml}");
        assert!(toml.find("[[block]]").unwrap() < toml.find("block = \"fight\"").unwrap());
        assert!(toml.ends_with("wait = 2\n"), "{toml}");
        assert!(compile_text("name t\nloop a until x ge 1 max 3\nend\n").unwrap_err().contains("loop NAME"));
        assert!(compile_text("name t\nloop a until x ge 1 max 3 timeout 9\n").unwrap_err().contains("never closed"));
        assert!(compile_text("name t\nend\n").unwrap_err().contains("without"));
        assert!(compile_text("name t\nloop a until x ge 1 max 3 timeout 9\nprobe p x\nend\n").unwrap_err().contains("no probe"));
    }

    #[test]
    fn an_if_is_a_block_run_once_behind_a_when_and_may_nest_in_a_loop() {
        let toml = compile_text(
            "name t\nloop pass until x ge 5 max 3 timeout 900\nif expr u32(HK_X) == 1\nhold left for 3\nend\nhold right for 2\nend\n",
        )
        .unwrap();
        assert!(toml.contains("[[block]]\nname = \"if-3\""), "{toml}");
        assert!(toml.contains("block = \"if-3\"\n[block.step.when]\nkind = \"expr\""), "{toml}");
        assert!(!toml.contains("name = \"if-3\"\nmax_iter"), "{toml}");
        assert!(toml.contains("block = \"pass\"\nmax_iter = 3"), "{toml}");
        assert!(compile_text("name t\nif x ge 1\nprobe p x\nend\n").unwrap_err().contains("no probe"));
        assert!(compile_text("name t\nif x ge 1\nhold left for 3\n").unwrap_err().contains("never closed"));
    }

    #[test]
    fn stand_walks_in_short_and_taps_until_within_half_a_step() {
        let text = macros("at 9.76 95.39\nstand 8.10 # take-off\n").unwrap();
        assert!(text.contains("hold left until x le 8.70 timeout"), "{text}");
        assert!(text.contains("hold right until x ge 7.50 timeout"), "{text}");
        assert!(text.contains("loop stand-2 until expr abs(i32(HK_PLAYER_X) - 530842) <= 4588 max 24"), "{text}");
        assert!(text.contains("press left for 1\nwait 3\nend"), "{text}");
        assert!(text.contains("press right for 1\nwait 3\nend"), "{text}");
        let toml = compile_text(&format!("name t\nsync poll\n{text}")).unwrap();
        assert!(toml.contains("block = \"stand-2\"\nmax_iter = 24"), "{toml}");
    }

    #[test]
    fn mistakes_are_named() {
        assert!(compile_text("name t\nhold sideways for 3\n").unwrap_err().contains("sideways"));
        assert!(compile_text("name t\nwait until x ~ 3\n").unwrap_err().contains("operator"));
        assert!(compile_text("hold right for 3\n").unwrap_err().contains("name"));
        assert!(compile_text("name t\njump 3\n").unwrap_err().contains("line 2"));
    }
}
