//! Measure actual display-start changes in a VBlank tick log. Run alongside the
//! journey assertions (which independently verify the fight and its outcome).
use serde_json::json;
use std::collections::BTreeMap;

pub fn check(text: &str) -> Result<bool, String> {
    let mut lines = text.lines();
    let header: Vec<_> = lines.next().ok_or("empty log")?.split(',').collect();
    let mut columns = Vec::new();
    for name in [
        "boot",
        "tick",
        "flipped",
        "HK_HORNET_ENCOUNTERS",
        "HK_HORNET_HP",
        "HK_FLIP_TIMEOUTS",
    ] {
        columns.push(
            header
                .iter()
                .position(|h| *h == name)
                .ok_or_else(|| format!("missing {name}"))?,
        );
    }
    let mut previous = None;
    let mut active = false;
    let mut finished = false;
    let mut last_flip = None;
    let mut histogram = BTreeMap::<u64, u64>::new();
    let (mut frames, mut total, mut slow, mut worst, mut worst_tick) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut edge = 0;
    for line in lines {
        let mut row = [0u64; 6];
        let fields: Vec<_> = line.split(',').collect();
        for (out, &index) in row.iter_mut().zip(&columns) {
            *out = fields
                .get(index)
                .ok_or("short row")?
                .parse()
                .map_err(|_| "invalid number")?;
        }
        let [boot, tick, flip, enc, hp, timeouts] = row;
        if flip > 1 || timeouts != 0 {
            return Err(format!("invalid flip or timeout at {tick}"));
        }
        if previous.is_none() && enc != 0 {
            return Err("missing pre-encounter baseline".into());
        }
        if let Some((b, t)) = previous {
            if boot != b || tick != t + 1 {
                return Err(format!("discontinuous log at {tick}"));
            }
        }
        previous = Some((boot, tick));
        if enc == 0 || hp == 0 {
            if active {
                if enc == 0 {
                    return Err("encounter reset".into());
                }
                finished = true;
                active = false;
            }
            continue;
        }
        if finished {
            return Err("multiple fight windows".into());
        }
        if !active {
            active = true;
            last_flip = None;
        }
        // The first and last intervals are censored. Count their visible
        // portions against the deadline, but exclude them from the mean.
        edge += 1;
        if flip == 1 {
            if let Some(start) = last_flip {
                let dt = tick - start;
                *histogram.entry(dt).or_default() += 1;
                frames += 1;
                total += dt;
                slow += u64::from(dt > 3);
                if dt > worst {
                    worst = dt;
                    worst_tick = start;
                }
            } else if edge > 3 {
                slow += 1;
            }
            last_flip = Some(tick);
            edge = 0;
        }
    }
    if frames == 0 || !finished {
        return Err("no complete Hornet sample".into());
    }
    let pass = slow == 0 && edge < 3;
    println!(
        "{}",
        json!({"complete_intervals":frames,"fps_at_60hz":60.0*frames as f64/total as f64,
        "vblanks":histogram,"longest_complete":worst,"worst_start_tick":worst_tick,
        "misses_including_edges":slow+u64::from(edge>=3),"meets_20fps":pass})
    );
    Ok(pass)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn log(pattern: &str) -> String {
        let mut s =
            String::from("boot,tick,flipped,HK_HORNET_ENCOUNTERS,HK_HORNET_HP,HK_FLIP_TIMEOUTS\n");
        s.push_str("1,0,0,0,0,0\n");
        for (i, c) in pattern.chars().enumerate() {
            let i = i + 1;
            let flip = u8::from(c == '1');
            let hp = u8::from(c != 'x');
            s.push_str(&format!("1,{i},{flip},1,{hp},0\n"));
        }
        s
    }
    #[test]
    fn cadence() {
        assert!(check(&log("1001001x")).unwrap());
        assert!(!check(&log("111100001x")).unwrap());
        assert!(!check(&log("000110x")).unwrap());
        assert!(!check(&log("11000x")).unwrap());
    }
    #[test]
    fn rejects_incomplete_logs() {
        for pattern in ["x", "11", "1x", "11x11"] {
            assert!(check(&log(pattern)).is_err());
        }
        assert!(check(&log("11x").replace("1,1,1,1,1,0", "1,5,1,1,1,0")).is_err());
        assert!(check(&log("11x").replace("1,0,0,0,0,0\n", "")).is_err());
        assert!(check(&log("11x").replace("1,1,1,1,1,0", "1,1,1,1,1,1")).is_err());
    }
}
