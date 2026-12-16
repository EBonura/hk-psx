//! Rebuild the experimental cold planner's inputs from the actual scene banks
//! and finalized module transports. No guest writes or overrides of the pool guard.
//! With --verify-guest, compare the regenerated placement against both the
//! linked ELF and the assembled runtime before emitting any planner inputs.
mod loan_guest;
mod loan_history;
#[allow(dead_code)]
mod loan_layout;
mod loan_probe;
use psx_residency::overlay::Package;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SECTOR: usize = 2048;
const POOL: usize = 54 * SECTOR;
/// Code modules a retail transport may ship nowhere: in no room and in no chunk, so never installed. Only
/// fsm3_steer: its ops (shared/hk-sim fsm3_steer.rs `TRANSFORM`, `AI`) are used by no retail room's trees, and
/// host/code_modules.py puts it in neither BOOT_MODULES nor ON_DEMAND. The title (boot) and dev_reset (on demand)
/// have no room either and must have their chunk.
const CHUNKLESS: &[&str] = &["fsm3_steer"];
const PACKS: [&str; 9] = [
    "art_shade",
    "art_death",
    "art_wake",
    "art_fx",
    "art_fx_spell",
    "art_spell",
    "art_thorns",
    "art_womb",
    "art_late",
];

fn number(v: &Value) -> Result<usize> {
    Ok(usize::try_from(
        v.as_u64().ok_or("expected nonnegative integer")?,
    )?)
}

fn list(v: &Value) -> Result<&[Value]> {
    Ok(v.as_array().ok_or("expected array")?)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn fnv(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c9dc5, |h, b| {
        (h ^ u32::from(*b)).wrapping_mul(0x01000193)
    })
}

fn bank(root: &Path, row: &Value, prefix: &str, hash: &str) -> Result<Vec<u8>> {
    let file = root.join(row[format!("{prefix}_path")].as_str().ok_or("bank path")?);
    let bytes = fs::read(&file)?;
    if row[format!("{prefix}_len")] != bytes.len()
        || row[format!("{prefix}_sha256")] != digest(&bytes)
        || row[hash] != fnv(&bytes)
    {
        return Err(format!("bank mismatch: {}", file.display()).into());
    }
    Ok(bytes)
}

// Mirror modules.rs reserve_bytes, including the in-place decode margin.
fn sectors(raw: usize, stored: usize) -> usize {
    if raw == stored {
        raw.div_ceil(SECTOR)
    } else {
        (raw + (stored >> 8) + 64).max(stored).div_ceil(SECTOR)
    }
}

#[derive(Default)]
struct Room {
    modules: BTreeMap<usize, usize>,
    art_sectors: usize,
}

// Room-local art, including the approach animations, precedes the carried
// packages. Their IDs move when a room package is added. The order must not.
pub(crate) fn pack_start(config: &Value, code: usize) -> Result<usize> {
    let names = list(&config["names"])?;
    let first = names
        .len()
        .checked_sub(PACKS.len())
        .ok_or("missing carried packs")?;
    if first < code
        || names.len() > 64
        || names[first..] != PACKS
        || config["carried"] != json!([first, first + 1, first + 2])
        || config["optional"]
            != json!([
                first + 3,
                first + 4,
                first + 6,
                first + 7,
                first + 5,
                first + 8
            ])
    {
        return Err("unexpected carried pack order".into());
    }
    Ok(first)
}

/// The after-entry code modules (host/code_modules.py `AFTER_ENTRY`): rooms name them, their own chunk carries
/// them, and no room's code chunk does. A transport without the field has none.
fn after_entry(config: &Value, code: usize) -> Result<BTreeSet<usize>> {
    let ids = match &config["after_entry"] {
        Value::Null => return Ok(BTreeSet::new()),
        v => list(v)?.iter().map(number).collect::<Result<BTreeSet<_>>>()?,
    };
    if ids.iter().any(|&m| m >= code) {
        return Err("an after-entry module is not code".into());
    }
    Ok(ids)
}

/// The chunk list the transport must hold, derived from its rooms rather than read from the list: one
/// code chunk per room with gate code (its code less the after-entry modules), one art chunk per room with
/// room art, one chunk per carried pack, exactly one chunk of its own for each after-entry module, and
/// exactly one boot or on-demand chunk for each other code module no room carries, except the modules
/// in `CHUNKLESS`. A missing or extra chunk is refused.
fn check_chunk_list(config: &Value, code: usize, first: usize) -> Result<()> {
    let names = list(&config["names"])?;
    let late = after_entry(config, code)?;
    let mut expected = PACKS.len();
    let mut roomless: BTreeSet<usize> = (0..code).collect();
    // The exact (kind, room) set the rooms need: a count alone would pass one
    // room's art chunk swapped for a second code chunk.
    // Room k is scene `room_scenes[k]`, the index chunks carry.
    let scenes = list(&config["room_scenes"])?;
    let rooms = list(&config["rooms"])?;
    if scenes.len() != rooms.len() {
        return Err("room table length".into());
    }
    let mut wanted = BTreeSet::new();
    for (scene, room) in scenes.iter().zip(rooms) {
        let i = number(scene)?;
        let ids = list(room)?.iter().map(number).collect::<Result<Vec<_>>>()?;
        if ids.iter().any(|&m| m < code && !late.contains(&m)) {
            wanted.insert(("code", i));
        }
        if ids.iter().any(|&m| (code..first).contains(&m)) {
            wanted.insert(("art", i));
        }
        for m in &ids {
            roomless.remove(m);
        }
    }
    expected += wanted.len();
    let chunks = list(&config["chunks"])?;
    let mut found = BTreeSet::new();
    for chunk in chunks {
        if let Some(kind @ ("code" | "art")) = chunk["kind"].as_str() {
            let room = number(&chunk["scene_index"])?;
            if !found.insert((kind, room)) {
                return Err(format!("room {room} has a second {kind} chunk").into());
            }
        }
    }
    if found != wanted {
        let extra: Vec<_> = found.difference(&wanted).collect();
        let missing: Vec<_> = wanted.difference(&found).collect();
        return Err(format!("room chunks differ from the rooms: unexpected {extra:?}, missing {missing:?}").into());
    }
    let mut alone = BTreeSet::new();
    for chunk in chunks {
        if matches!(chunk["kind"].as_str(), Some("data" | "boot")) {
            let ids = list(&chunk["modules"])?;
            if let [id] = ids {
                let id = number(id)?;
                if id < code && (!(roomless.contains(&id) || late.contains(&id)) || !alone.insert(id)) {
                    return Err(format!("code module {id} has a second chunk").into());
                }
            }
        }
    }
    if let Some(id) = late.difference(&alone).next() {
        return Err(format!("after-entry module {id} has no chunk of its own").into());
    }
    if let Some(id) = late.iter().find(|m| roomless.contains(m)) {
        return Err(format!("after-entry module {id} is in no room").into());
    }
    for &id in roomless.difference(&alone) {
        let name = names.get(id).and_then(Value::as_str).ok_or("module name")?;
        if !CHUNKLESS.contains(&name) {
            return Err(format!("code module {name} is in no room and has no boot or on-demand chunk").into());
        }
    }
    expected += alone.len();
    if chunks.len() != expected {
        return Err(format!("transport has {} chunks, its rooms and packs need {expected}", chunks.len()).into());
    }
    Ok(())
}

fn read_chunks(
    config: &Value,
    dir: &Path,
    rooms: &mut [Room],
    history: &mut loan_history::Inputs,
    code: usize,
    late: &mut BTreeMap<usize, usize>,
) -> Result<([usize; 9], [usize; 3])> {
    let first = pack_start(config, code)?;
    check_chunk_list(config, code, first)?;
    let late_ids = after_entry(config, code)?;
    let mut packs = [0; 9];
    let mut legacy = [0; 3];
    let mut chunks = BTreeSet::new();
    let mut room_chunks = BTreeSet::new();
    let mut module_hashes = BTreeMap::new();
    for chunk in list(&config["chunks"])? {
        let stem = chunk["stem"].as_str().ok_or("chunk stem")?;
        let kind = chunk["kind"].as_str().ok_or("chunk kind")?;
        if stem.is_empty()
            || !stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || !chunks.insert(stem)
        {
            return Err(format!("invalid or duplicate chunk {stem}").into());
        }
        if matches!(kind, "art" | "code")
            && !room_chunks.insert((kind, number(&chunk["scene_index"])?))
        {
            return Err(format!("multiple {kind} chunks for one room").into());
        }
        let raw = fs::read(dir.join(format!("{stem}.raw")))?;
        let stored = fs::read(dir.join(format!("{stem}.hkmd")))?;
        if stored != raw {
            let binding: Value =
                serde_json::from_slice(&fs::read(dir.join(format!("{stem}.binding.json")))?)?;
            if kind == "code"
                || stored.len() >= raw.len()
                || stored.get(..4) != Some(b"HLZC")
                || stored.get(4..8) != Some(&(raw.len() as u32).to_le_bytes())
                || binding["raw_sha256"] != digest(&raw)
                || binding["stored_sha256"] != digest(&stored)
            {
                return Err(format!("compressed chunk mismatch: {stem}").into());
            }
        }
        let reserve = sectors(raw.len(), stored.len());
        let words: Vec<_> = raw
            .chunks_exact(4)
            .map(|x| u32::from_le_bytes(x.try_into().expect("word")))
            .collect();
        let mut rest = &words[..];
        let ids = list(&chunk["modules"])?;
        for id in ids {
            let id = number(id)?;
            let start = words.len() - rest.len();
            let (pkg, tail) = Package::parse(rest).map_err(|e| format!("{stem}: {e:?}"))?;
            rest = tail;
            // A module repeated across scenes must be exactly the same package,
            // including its fixups. Mixed builds can otherwise look size-compatible.
            let end = words.len() - rest.len();
            let hash = Sha256::digest(&raw[4 * start..4 * end]);
            if module_hashes
                .insert(id, hash)
                .is_some_and(|previous| previous != hash)
            {
                return Err(format!("inconsistent module {id} in {stem}").into());
            }
            let bytes = pkg.image.len() * 4;
            *history.sizes.get_mut(id).ok_or("module out of range")? = bytes;
            if id != pkg.id as usize
                || pkg.anywhere
                || (id >= code && (pkg.code_end != 0 || !pkg.fixups.is_empty()))
            {
                return Err(format!("invalid package {stem} module {id}").into());
            }
            match kind {
                "code" | "art" if id < first && (id < code) == (kind == "code") => {
                    let scene = number(&chunk["scene_index"])?;
                    let room = rooms.get_mut(scene).ok_or("bad room index")?;
                    if room.modules.insert(id, bytes).is_some() {
                        return Err("duplicate module".into());
                    }
                    if kind == "art" {
                        room.art_sectors = reserve;
                    }
                }
                "data" if (first..first + PACKS.len()).contains(&id) && ids.len() == 1 => {
                    let i = id - first;
                    if packs[i] != 0 {
                        return Err("duplicate carried package".into());
                    }
                    packs[i] = reserve;
                    history.chunks[i] =
                        (id, raw.len(), if raw == stored { 0 } else { stored.len() });
                    // The legacy publisher charges raw sectors for Shade and the two clips.
                    if i < 3 {
                        legacy[i] = (bytes + 20).div_ceil(SECTOR);
                    }
                }
                // An after-entry module: the pool bytes its own chunk reserves, which is where it runs.
                "data" if late_ids.contains(&id) && ids.len() == 1 => {
                    late.insert(id, reserve);
                }
                "data" | "boot" if id < code => {}
                _ => return Err(format!("unexpected package {stem}").into()),
            }
        }
        if ids.is_empty() || !rest.is_empty() || raw.len() % 4 != 0 {
            return Err(format!("invalid chunk {stem}").into());
        }
    }
    if packs.contains(&0) {
        return Err("missing carried package".into());
    }
    Ok((packs, legacy))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [flag, python, work, banks, report] = args.as_slice() {
        if flag == "--probe" {
            return loan_probe::run(python, Path::new(work), banks, report);
        }
        if flag == "--publish" || flag == "--publish-dev" {
            return loan_probe::publish(python, Path::new(work), banks, report, flag == "--publish-dev");
        }
    }
    let usage = "usage: hk-loan-inputs CONFIG CHUNKS BANK_ROOT COVERAGE_REPORT [--verify-guest ELF RUNTIME_EXE [--history]]";
    let [config, dir, root, coverage, options @ ..] = args.as_slice() else {
        return Err(usage.into());
    };
    let guest = match options {
        [] => None,
        [flag, elf, exe] if flag == "--verify-guest" => Some((elf, exe, false)),
        [flag, elf, exe, mode] if flag == "--verify-guest" && mode == "--history" => {
            Some((elf, exe, true))
        }
        _ => return Err(usage.into()),
    };
    let root = Path::new(root);
    let source = fs::read(root.join(".hkpsx/packed-scenes.json"))?;
    let packed: Value = serde_json::from_slice(&source)?;
    let coverage: Value = serde_json::from_slice(&fs::read(coverage)?)?;
    let config: Value = serde_json::from_slice(&fs::read(config)?)?;
    let base = number(&config["pool_base"])?;
    let names = list(&config["names"])?;
    // Module ids follow host/code_modules.py: code modules first, so the count and Hornet's id are read, not pinned.
    let code = number(&config["code_count"])?;
    let hornet = names
        .iter()
        .position(|n| n.as_str() == Some("hornet"))
        .ok_or("no hornet module")?;
    if config["pool"] != POOL
        || hornet >= code
        || config["retire"] != json!([hornet])
        || config["owned"] != 4
    {
        return Err("unsupported trial module layout".into());
    }
    let scenes = list(&packed["scenes"])?;
    let meta = list(&packed["world_metadata"])?;
    let bundles = list(&coverage["bundles"])?;
    let source_hashes = coverage["source_sha256"]
        .as_object()
        .ok_or("missing coverage bindings")?;
    if packed["format"] != "HKPACKEDSCENES02"
        || !source_hashes.iter().any(|(path, hash)| {
            Path::new(path).ends_with(".hkpsx/packed-scenes.json") && *hash == digest(&source)
        })
        || scenes.is_empty()
        || scenes.len() != meta.len()
        || scenes.len() != bundles.len()
    {
        return Err("coverage does not bind the packed scenes".into());
    }
    let mut rooms: Vec<Room> = (0..scenes.len()).map(|_| Room::default()).collect();
    let mut history = loan_history::Inputs::new(names.len());
    let mut late = BTreeMap::new();
    let (packs, legacy) = read_chunks(&config, Path::new(dir), &mut rooms, &mut history, code, &mut late)?;
    let mut expected = vec![Vec::new(); scenes.len()];
    let indices = list(&config["room_scenes"])?;
    let sets = list(&config["rooms"])?;
    if indices.len() != sets.len() {
        return Err("room table length".into());
    }
    for (index, set) in indices.iter().zip(sets) {
        let ids = expected.get_mut(number(index)?).ok_or("invalid room")?;
        if !ids.is_empty() || list(set)?.is_empty() {
            return Err("duplicate or empty room".into());
        }
        *ids = list(set)?.iter().map(number).collect::<Result<Vec<_>>>()?;
        ids.sort_unstable();
    }
    // A room's after-entry modules are in its set but not in its chunks: the gate leaves them to the pool fetch.
    let after: Vec<Vec<usize>> = expected
        .iter()
        .map(|ids| ids.iter().copied().filter(|m| late.contains_key(m)).collect())
        .collect();
    for ids in &mut expected {
        ids.retain(|m| !late.contains_key(m));
    }
    let cap = number(&coverage["arena_bytes"])?;
    let mut rows = format!("banks {} {cap}\n", scenes.len());
    let mut seen = BTreeSet::new();
    let mut max_coverage = 0;
    for (i, room) in rooms.iter().enumerate() {
        let (s, m, c) = (&scenes[i], &meta[i], &bundles[i]);
        let id = number(&s["scene_id"])?;
        let raw = bank(root, s, "resident_raw", "resident_raw_fnv")?;
        let world = bank(Path::new("."), m, "raw", "bank_fnv")?;
        let cert = bank(root, c, "raw", "raw_fnv")?;
        let used = raw.len().next_multiple_of(4) + world.len();
        max_coverage = max_coverage.max(cert.len().next_multiple_of(4));
        if !seen.insert(id)
            || s["arena_capacity"] != packed["arena_bytes"]
            || s["scene_index"] != i
            || c["scene_index"] != i
            || m["scene_id"] != id
            || c["scene_id"] != id
            || c["scene_raw_fnv"] != s["resident_raw_fnv"]
            || s["ram_offset"] != 0
            || used > number(&s["arena_capacity"])?
            || cert.len() > cap
            || cert.get(8..12) != Some(&(id as u32).to_le_bytes())
            || cert.get(12..16) != Some(&fnv(&raw).to_le_bytes())
            || room.modules.keys().copied().ne(expected[i].iter().copied())
        {
            return Err(
                format!("scene {i} catalogue {id} does not match transport or coverage").into(),
            );
        }
        // The room's budgets count its after-entry code too: once it lands it sits beside the room's packs.
        let need = room.modules.values().sum::<usize>()
            + after[i].iter().map(|&m| history.sizes[m]).sum::<usize>();
        let clips = legacy[1].max(legacy[2]);
        let budget = |own, carried| (POOL - 4096).saturating_sub(own + carried * SECTOR) / SECTOR;
        let hornet = room.modules.get(&hornet);
        let roomless = room.modules.is_empty() && after[i].is_empty();
        let light = if roomless {
            255
        } else {
            budget(need, clips)
        };
        let full = if hornet.is_some() || roomless {
            light
        } else {
            budget(need, clips + legacy[0])
        };
        let retired = hornet.map_or_else(
            || "-".to_owned(),
            |size| budget(need - size, clips).to_string(),
        );
        let art = room.art_sectors * SECTOR;
        history.room(
            [used, cert.len()],
            art,
            light,
            full,
            hornet.map(|size| budget(need - size, clips)),
            packs,
        );
        rows.push_str(&format!(
            "{base} {used} {} {art} {light} {full} {retired}",
            cert.len()
        ));
        for n in packs.iter().chain(
            room.modules
                .range(..code)
                .map(|(_, n)| n)
                .filter(|&&n| n != 0),
        ) {
            rows.push_str(&format!(" {n}"));
        }
        // After the gate code, what the room's after-entry chunks reserve in the pool (loan_layout.rs places it).
        if !after[i].is_empty() {
            rows.push_str(" |");
            for m in &after[i] {
                rows.push_str(&format!(" {}", late[m] * SECTOR));
            }
        }
        rows.push('\n');
    }
    if max_coverage != cap || cap > number(&coverage["arena_ceiling"])? {
        return Err("coverage capacity mismatch".into());
    }
    if let Some((elf, exe, warm)) = guest {
        let linked = fs::read(elf)?;
        let (modules, count) = loan_guest::linked_modules(&linked)?;
        let names: Vec<&str> = names.iter().map(|n| n.as_str().unwrap_or("")).collect();
        loan_guest::check_linked(&names, code, &history.sizes, &modules, count)?;
        let plan = loan_layout::plan(&rows)?;
        let expected: Vec<u8> = plan.iter().flatten().copied().collect();
        let (remaining, addresses) = loan_guest::verify(
            &linked,
            &fs::read(exe)?,
            base.try_into()?,
            cap.try_into()?,
            &expected,
        )?;
        eprintln!(
            "verified cold placement {}, {remaining} resident bytes free",
            digest(&expected)
        );
        if warm {
            return history.emit(&config, &plan, addresses, cap);
        }
    }
    eprintln!("{} scenes, coverage arena {cap} bytes", scenes.len());
    print!("{rows}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_art_shifts_ids_but_not_pack_order() {
        let mut names = vec!["room"; 43];
        names.push("art_approach");
        names.extend(PACKS);
        let mut config =
            json!({"names":names, "carried":[44,45,46], "optional":[47,48,50,51,49,52]});
        assert_eq!(pack_start(&config, 37).expect("current pack order"), 44);
        config["carried"] = json!([43, 44, 45]);
        assert!(pack_start(&config, 37).is_err());
    }

    fn transport() -> Value {
        // Codes 0 to 2 (2 is the title, a boot chunk), room art 3, then the nine packs.
        let mut names = vec!["shop", "drip", "title", "art_room"];
        names.extend(PACKS);
        let mut chunks = vec![
            json!({"kind":"code","scene_index":0,"modules":[0,1]}),
            json!({"kind":"art","scene_index":0,"modules":[3]}),
            json!({"kind":"code","scene_index":1,"modules":[1]}),
            json!({"kind":"boot","scene_index":null,"modules":[2]}),
        ];
        for i in 0..PACKS.len() {
            chunks.push(json!({"kind":"data","scene_index":null,"modules":[4 + i]}));
        }
        json!({"names":names, "rooms":[[0,1,3],[1]], "room_scenes":[0,1], "chunks":chunks})
    }

    #[test]
    fn the_chunk_list_matches_the_rooms_and_packs() {
        let config = transport();
        assert!(check_chunk_list(&config, 3, 4).is_ok());
        let mut missing = config.clone();
        missing["chunks"].as_array_mut().unwrap().remove(2);
        assert!(check_chunk_list(&missing, 3, 4).is_err());
        let mut doubled = config.clone();
        let again = doubled["chunks"][3].clone();
        doubled["chunks"].as_array_mut().unwrap().push(again);
        assert!(check_chunk_list(&doubled, 3, 4).is_err());
        let mut extra_room_chunk = config.clone();
        let again = extra_room_chunk["chunks"][0].clone();
        extra_room_chunk["chunks"].as_array_mut().unwrap().push(again);
        assert!(check_chunk_list(&extra_room_chunk, 3, 4).is_err());
        let mut no_title = config.clone();
        no_title["chunks"].as_array_mut().unwrap().remove(3);
        assert!(check_chunk_list(&no_title, 3, 4).is_err(), "a dropped title chunk");
        let mut steer = config.clone();
        steer["names"][2] = json!("fsm3_steer");
        steer["chunks"].as_array_mut().unwrap().remove(3);
        assert!(check_chunk_list(&steer, 3, 4).is_ok(), "fsm3_steer ships nowhere in retail");
        let mut no_dev_reset = config.clone();
        no_dev_reset["names"][2] = json!("dev_reset");
        no_dev_reset["chunks"].as_array_mut().unwrap().remove(3);
        assert!(check_chunk_list(&no_dev_reset, 3, 4).is_err(), "a dropped dev_reset chunk");
        let mut no_pack = config.clone();
        no_pack["chunks"].as_array_mut().unwrap().pop();
        assert!(check_chunk_list(&no_pack, 3, 4).is_err());
        let mut swapped = config.clone();
        swapped["chunks"][1] = json!({"kind":"code","scene_index":0,"modules":[0,1]});
        assert!(check_chunk_list(&swapped, 3, 4).is_err(), "room 0's art chunk swapped for a second code chunk");
        let mut moved = config.clone();
        moved["chunks"][1] = json!({"kind":"art","scene_index":1,"modules":[3]});
        assert!(check_chunk_list(&moved, 3, 4).is_err(), "room 0's art chunk carried by room 1");
        let mut art_for_code = config.clone();
        art_for_code["chunks"][2] = json!({"kind":"art","scene_index":1,"modules":[3]});
        assert!(check_chunk_list(&art_for_code, 3, 4).is_err(), "room 1's code chunk swapped for an art chunk");
        let mut reordered = config.clone();
        reordered["rooms"] = json!([[1],[0,1,3]]);
        reordered["room_scenes"] = json!([1,0]);
        assert!(check_chunk_list(&reordered, 3, 4).is_ok(), "chunks follow room_scenes, not the room order");
        reordered["room_scenes"] = json!([0,1]);
        assert!(check_chunk_list(&reordered, 3, 4).is_err(), "room 0's art chunk on the wrong scene");
        let mut room_code_alone = config;
        room_code_alone["chunks"].as_array_mut().unwrap().push(json!({"kind":"data","scene_index":null,"modules":[1]}));
        assert!(check_chunk_list(&room_code_alone, 3, 4).is_err());
    }

    #[test]
    fn after_entry_code_rides_its_own_chunk_only() {
        // drip (1) is after-entry: room 0's code chunk carries only the shop, room 1 has no code chunk, and drip
        // has one chunk of its own.
        let mut config = transport();
        config["after_entry"] = json!([1]);
        config["chunks"][0] = json!({"kind":"code","scene_index":0,"modules":[0]});
        config["chunks"].as_array_mut().unwrap().remove(2);
        config["chunks"].as_array_mut().unwrap().push(json!({"kind":"data","scene_index":null,"modules":[1]}));
        assert!(check_chunk_list(&config, 3, 4).is_ok());
        let mut no_own = config.clone();
        no_own["chunks"].as_array_mut().unwrap().pop();
        assert!(check_chunk_list(&no_own, 3, 4).is_err(), "an after-entry module without its own chunk");
        let mut twice = config.clone();
        twice["chunks"].as_array_mut().unwrap().push(json!({"kind":"data","scene_index":null,"modules":[1]}));
        assert!(check_chunk_list(&twice, 3, 4).is_err(), "two chunks of its own");
        let mut gate_chunk = config.clone();
        gate_chunk["chunks"].as_array_mut().unwrap().push(json!({"kind":"code","scene_index":1,"modules":[1]}));
        assert!(check_chunk_list(&gate_chunk, 3, 4).is_err(), "a room code chunk for after-entry code alone");
        let mut not_code = config.clone();
        not_code["after_entry"] = json!([3]);
        assert!(check_chunk_list(&not_code, 3, 4).is_err(), "art is never after-entry code");
        let mut roomless = config;
        roomless["rooms"] = json!([[0, 3]]);
        roomless["room_scenes"] = json!([0]);
        let err = check_chunk_list(&roomless, 3, 4).expect_err("after-entry code no room names").to_string();
        assert!(err.contains("is in no room"), "{err}");
    }

    #[test]
    fn reserve_decode_padding_only_when_compressed() {
        assert_eq!(sectors(4096, 4096), 2);
        assert_eq!(sectors(4028, 1024), 2);
        assert_eq!(sectors(4032, 1024), 3);
    }
}
