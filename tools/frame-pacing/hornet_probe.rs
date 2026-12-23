//! Diagnostic only. Reuse a gate CPU checkpoint for neutral-pad timing trials
//! on one earned-card disc. Always run the ordinary walk to verify outcomes.
//! Build with rustc --edition=2021 -O tools/frame-pacing/hornet_probe.rs
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Row = BTreeMap<String, i64>;
const WATCH: &[&str] = &[
    "HK_FRAMES_PRESENTED",
    "HK_FRAME_VBLANKS_SUM",
    "HK_INPUT_POLLS",
    "HK_HORNET_HP",
    "HK_HORNET_PHASE",
    "HK_PLAYER_X",
    "HK_PLAYER_Y",
    "HK_HEALTH",
    "HK_HORNET_X",
    "HK_HORNET_Y",
    "HK_HORNET_STATE",
    "HK_HORNET_AGE",
    "HK_DEATHS",
    "HK_CHEATS",
    "HK_INPUT_MISSED_VBLANKS",
    "HK_INPUT_FAULT",
];
// Match only the canonical expanded loop. If the controller generator
// changes, stop until the new shape is reviewed against a full run.
const FIGHT: &str = r#"block = "hornet-fight"
max_iter = 25000
timeout = 60000
[step.until]
kind = "expr"
expr = "u32(HK_HORNET_PHASE) >= 2 || u32(HK_DEATHS) > 0""#;

fn prefix(text: &str) -> Result<&str> {
    let (before, after) = text
        .split_once(FIGHT)
        .ok_or("expected generated Hornet fight loop")?;
    if !before.contains("checkpoint = \"sealed\"")
        || !before.contains("card_fixture = ")
        || !after.starts_with("\n\n[[step]]")
        || after.contains(FIGHT)
        || text.contains("checkpoint = \"probe-")
    {
        return Err("unrecognized or ambiguous fixture/loop/checkpoints".into());
    }
    Ok(before)
}

fn write_trial(file: &mut File, before: &str, start: u32, end: u32, delay: u32) -> Result<()> {
    file.rewind()?;
    file.set_len(0)?;
    write!(file, "{before}")?;
    for (poll, name) in [(start, "start"), (end, "end")] {
        if poll == end {
            writeln!(file,"[[step]]\nsync = \"poll\"\ncheckpoint = \"probe-measure\"\ngolden = false\nno_matrix = true\n")?;
            if delay != 0 {
                writeln!(file, "[[step]]\nsync = \"poll\"\nwait = {delay}\n")?;
            }
            writeln!(file, "[[step]]")?;
        }
        writeln!(
            file,
            "{} || u32(HK_INPUT_POLLS) >= {poll}\"\n",
            FIGHT.trim_end_matches('"')
        )?;
        writeln!(file,"[[step]]\nsync = \"poll\"\ncheckpoint = \"probe-{name}\"\ngolden = false\nno_matrix = true\n")?;
    }
    file.flush()?;
    Ok(())
}

fn cold_matches(csv: &str, rows: &[Row]) -> Result<()> {
    let mut lines = csv.lines();
    let fields: Vec<_> = lines.next().ok_or("empty log")?.split(',').collect();
    let mut wanted = rows.iter();
    let mut row = wanted.next().ok_or("empty window")?;
    for line in lines {
        let values: Vec<_> = line.split(',').collect();
        if values.get(1).ok_or("missing tick")?.parse::<i64>()? != row["tick"] {
            continue;
        }
        for (key, value) in row {
            let i = fields
                .iter()
                .position(|name| *name == key)
                .ok_or_else(|| format!("cold log missing {key}"))?;
            if values.get(i).ok_or("short row")?.parse::<i64>()? != *value {
                return Err(format!("cold mismatch at {}: {key}", row["tick"]).into());
            }
        }
        let Some(next) = wanted.next() else {
            return Ok(());
        };
        row = next;
    }
    Err("missing cold boundaries".into())
}

fn sample(line: &str) -> Result<Row> {
    let mut row = Row::new();
    for field in line.split_whitespace().skip(2) {
        let (k, v) = field.split_once('=').ok_or("bad watch field")?;
        row.insert(k.to_owned(), v.parse()?);
    }
    for key in WATCH.iter().copied().chain(["tick", "polls"]) {
        if !row.contains_key(key) {
            return Err(format!("missing observation {key}").into());
        }
    }
    if row["HK_HORNET_PHASE"] != 1
        || row["HK_HORNET_HP"] <= 0
        || row["HK_HEALTH"] <= 0
        || [
            "HK_DEATHS",
            "HK_CHEATS",
            "HK_INPUT_MISSED_VBLANKS",
            "HK_INPUT_FAULT",
        ]
        .iter()
        .any(|k| row[*k] != 0)
    {
        return Err("not a healthy active fight".into());
    }
    Ok(row)
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 7 {
        return Err("usage: hornet_probe GATE JOURNEY COLD_TICKS NEW_TOML BEGIN_INPUT_POLL END_INPUT_POLL [NEUTRAL_POLLS ...]".into());
    }
    let (start, end) = (args[5].parse::<u32>()?, args[6].parse::<u32>()?);
    let mut delays = args[7..]
        .iter()
        .map(|n| n.parse::<u32>())
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if end <= start || delays.iter().any(|&d| d >= end - start) || args[4].contains(['\n', '\r']) {
        return Err("invalid range, delay or path".into());
    }
    delays.push(0); // Verify a pristine restore after any changed controls.
    let input = fs::read_to_string(&args[2])?;
    let before = prefix(&input)?;
    let csv = fs::read_to_string(&args[3])?;
    let mut file = File::create_new(&args[4])?;
    write_trial(&mut file, before, start, end, 0)?;
    let mut cmd = Command::new(&args[1]);
    cmd.env("PSOXIDE_CHECK_GPU_LL_FIFO", "1").args([
        "probe-suffix",
        "--stdin",
        "--after",
        "probe-start",
        "--through",
        "probe-end",
    ]);
    for name in WATCH {
        cmd.arg("--watch").arg(format!("{name}={name}"));
    }
    let mut timer = Instant::now();
    let mut child = cmd
        .arg(&args[4])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<()> {
        let mut stdin = child.stdin.take().unwrap();
        let mut observations = Vec::new();
        let mut rows = Vec::<Row>::new();
        let mut delay = 0;
        let mut submitted = 0;
        let mut digest = String::new();
        let mut anchor = None;
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            let line = line?;
            if line.starts_with("probe step=") {
                rows.push(sample(&line)?);
            }
            if line.starts_with("probe Observation ") {
                if !line.contains("failure: None")
                    || rows.len() != if delay == 0 { 3 } else { 4 }
                    || rows[rows.len() - 2] != rows[rows.len() - 1]
                {
                    return Err("invalid suffix observations".into());
                }
                let a = &rows[0];
                let b = &rows[rows.len() - 1];
                if anchor.get_or_insert_with(|| a.clone()) != a
                    || a["HK_INPUT_POLLS"] < start as i64
                    || a["HK_INPUT_POLLS"] >= end as i64
                    || b["HK_INPUT_POLLS"] < end as i64
                {
                    return Err("anchor or end outside window".into());
                }
                if delay == 0 {
                    if digest.is_empty() {
                        cold_matches(&csv, &[a.clone(), b.clone()])?;
                        digest = line.clone();
                    }
                    if digest != line {
                        return Err("control state diverged".into());
                    }
                }
                let frames = b["HK_FRAMES_PRESENTED"] - a["HK_FRAMES_PRESENTED"];
                let vb = b["HK_FRAME_VBLANKS_SUM"] - a["HK_FRAME_VBLANKS_SUM"];
                if frames <= 0 || vb <= 0 {
                    return Err("empty presentation window".into());
                }
                let report = format!(
                    "trial={} delay={delay} ticks={}..{} frames={frames} vblanks={vb} \
                     hz={:.3} boss={}..{} masks={}..{} wall={:.3}s",
                    observations.len(),
                    a["tick"],
                    b["tick"],
                    frames as f64 * 59.94 / vb as f64,
                    a["HK_HORNET_HP"],
                    b["HK_HORNET_HP"],
                    a["HK_HEALTH"],
                    b["HK_HEALTH"],
                    timer.elapsed().as_secs_f64()
                );
                println!("{line}");
                observations.push(report);
                rows.clear();
                timer = Instant::now();
            }
            if line.starts_with("probe ready for candidate path") {
                if observations.len() != submitted + 2 {
                    return Err("missing restored control or candidate".into());
                }
                let Some(&next) = delays.get(submitted) else {
                    break;
                };
                delay = next;
                // The gate has parsed the previous trial and is waiting for
                // a path. Reuse only our own new file for the next variant.
                write_trial(&mut file, before, start, end, delay)?;
                writeln!(stdin, "{}", args[4])?;
                submitted += 1;
            }
        }
        drop(stdin);
        if observations.len() != delays.len() + 2 || !child.wait()?.success() {
            return Err("incomplete probe or gate failure".into());
        }
        println!("DIAGNOSTIC ONLY. Control boundaries match cold ticks. Repeat controls match live state.");
        for report in observations {
            println!("{report}")
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
fn main() -> Result<()> {
    run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_one_earned_card_fight() {
        let fixture =
            format!("card_fixture = {{}}\ncheckpoint = \"sealed\"\n[[step]]\n{FIGHT}\n\n[[step]]");
        assert!(prefix(&fixture).is_ok());
        for bad in [
            fixture.replace("card_fixture", "no_card"),
            fixture.replace("sealed", "not_here"),
            fixture.replace("25000", "2"),
            fixture.repeat(2),
        ] {
            assert!(prefix(&bad).is_err());
        }
    }

    #[test]
    fn reject_cold_boundary_mismatches() {
        let rows = [(1, 10), (3, 7)]
            .map(|(tick, hp)| Row::from([("tick".to_owned(), tick), ("hp".to_owned(), hp)]));
        let csv = "boot,tick,hp\n1,1,10\n1,2,8\n1,3,7";
        cold_matches(csv, &rows).unwrap();
        for bad in [
            csv.replace('7', "8"),
            csv.replace("hp", "masks"),
            csv.replace("1,3,7", ""),
        ] {
            assert!(cold_matches(&bad, &rows).is_err());
        }
    }

    #[test]
    fn reject_unhealthy_or_incomplete_watch_data() {
        let mut line = "probe step=1 tick=5 polls=4".to_owned();
        for name in WATCH {
            let v = match *name {
                "HK_HORNET_PHASE" | "HK_HORNET_HP" | "HK_HEALTH" => 1,
                _ => 0,
            };
            line.push_str(&format!(" {name}={v}"));
        }
        sample(&line).unwrap();
        for name in [
            "HK_DEATHS",
            "HK_CHEATS",
            "HK_INPUT_MISSED_VBLANKS",
            "HK_INPUT_FAULT",
        ] {
            assert!(sample(&line.replace(&format!("{name}=0"), &format!("{name}=1"))).is_err());
        }
        assert!(sample(&line.replace("HK_HEALTH=1", "HK_HEALTH=0")).is_err());
        assert!(sample(&line.replace("HK_HORNET_HP=1", "")).is_err());
    }
}
