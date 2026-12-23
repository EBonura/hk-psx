//! The disc: WORLD.PAK's chunks staged and put in read order, then mkisopsx.
//! Ported from the packaging half of `build()` in host/build_guest.py and its
//! `disc_order`, which this replaces; the chunk ids, their order and the
//! mkisopsx command line are the same, plus the XA song file where the Red Book
//! tracks were.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[path = "../../game/src/launch_key.rs"]
mod launch_key;

/// Ensure every emitted scene fits the guest's lossless seed/angle table.
fn validate_launches(effects: &Value) -> Result<()> {
    for (scene, data) in effects["scenes"].as_object().ok_or("missing effects scenes")? {
        let mut keys = std::collections::BTreeSet::new();
        for emitter in list(data, "emitters")? {
            let source = u32::try_from(int(emitter, "source")?)?;
            let angle = i32::try_from(emitter["angle_offset"].as_i64().ok_or("missing angle")?)?;
            keys.insert(launch_key::Launch::new(source, angle));
        }
        if keys.len() > launch_key::CAPACITY {
            return Err(format!(
                "Scene {scene} needs {} effect launches, guest holds {}",
                keys.len(), launch_key::CAPACITY
            ).into());
        }
    }
    Ok(())
}

/// The ADPCM banks the guest streams from the disc, in the order it uploads
/// them (the world bank is read before the title, the rest at bootstrap), and
/// the quick map's room art, which rides the same staged read.
const AUDIO_BANKS: [&str; 6] = [
    "sfx.adpcm",
    "geo-audio.adpcm",
    "runner-audio.adpcm",
    "world-sfx.adpcm",
    "game-map.bin",
    "mossman-runner-audio.adpcm",
];

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    v.get(key)
        .ok_or_else(|| format!("missing field {key}").into())
}
fn int(v: &Value, key: &str) -> Result<usize> {
    field(v, key)?
        .as_u64()
        .map(|n| n as usize)
        .ok_or_else(|| format!("{key} is not a number").into())
}
fn path_of(v: &Value, key: &str) -> Result<PathBuf> {
    Ok(PathBuf::from(
        field(v, key)?
            .as_str()
            .ok_or_else(|| format!("{key} is not a path"))?,
    ))
}
fn list<'a>(v: &'a Value, key: &str) -> Result<&'a [Value]> {
    field(v, key)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{key} is not a list").into())
}
fn json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(
        &std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
    )?)
}
fn sha256(path: &Path) -> Result<String> {
    Ok(Sha256::digest(std::fs::read(path)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The cook report and its files can agree while the game still contains
/// another cook's BANKS. That makes boot_init reject WORLD.PAK on every
/// attempt, before the title. Check the table in the actual executable.
fn scene_audio_table<'a>(image: &'a [u8], map: &str, count: usize) -> Result<&'a [u8]> {
    const SYMBOL: &str = "hk_psx::scene_sfx::BANKS";
    let mut rows = map.lines().filter(|l| l.split_whitespace().last() == Some(SYMBOL));
    let row = rows.next().ok_or("missing scene_sfx::BANKS in guest map")?;
    let fields: Vec<_> = row.split_whitespace().collect();
    if rows.next().is_some() || fields.len() != 5 || !image.starts_with(b"PS-X EXE") || image.len() < 2048 {
        return Err("invalid scene audio symbol or guest executable".into());
    }
    let address = usize::from_str_radix(fields[0], 16)?;
    let size = usize::from_str_radix(fields[2], 16)?;
    // Guest (u32 length, u32 FNV, u8 entries, u8 flags) padded to four bytes.
    if count == 0 || count.checked_mul(SCENE_AUDIO_ROW) != Some(size) {
        return Err("scene audio table does not match the scene count or row layout".into());
    }
    let load = u32::from_le_bytes(image[24..28].try_into()?) as usize;
    let start = address.checked_sub(load).ok_or("scene audio table below load address")?;
    let end = start.checked_add(size).ok_or("scene audio table overflow")?;
    if end > u32::from_le_bytes(image[28..32].try_into()?) as usize {
        return Err("scene audio table outside guest load image".into());
    }
    image[2048..].get(start..end).ok_or_else(|| "truncated scene audio table".into())
}

const SCENE_AUDIO_ROW: usize = 12;

fn verify_scene_audio(table: &[u8], scene: usize, data: &[u8]) -> Result<()> {
    let row = table.chunks_exact(SCENE_AUDIO_ROW).nth(scene).ok_or("invalid audio scene ID")?;
    let len = u32::from_le_bytes(row[..4].try_into()?) as usize;
    let hash = u32::from_le_bytes(row[4..8].try_into()?);
    let actual = hk_cook::spu::fnv(data);
    if len != data.len() || hash != actual {
        return Err(format!(
            "scene {scene} audio mismatch: guest expects {len} bytes ({hash:#010x}), staged {} bytes ({actual:#010x}). Rebuild the scene audio and guest together.",
            data.len()
        ).into());
    }
    Ok(())
}

/// The guest's link map in a build directory: the one file both the scene audio check and the room loan
/// check read.
fn guest_map(work: &Path) -> Option<PathBuf> {
    ["hk-psx-link.map", "resident.map", "hk-psx.map", "hk-psx-normal.map", "hk-psx-telemetry.map"]
        .iter()
        .map(|name| work.join(name))
        .find(|map| map.is_file())
}

fn check_staged_audio(work: &Path, exe: &Path, chunks: &Path, plan: &Plan) -> Result<()> {
    let path = guest_map(work).ok_or("missing link map for guest scene audio verification")?;
    let image = std::fs::read(exe)?;
    let table = scene_audio_table(&image, &std::fs::read_to_string(path)?, plan.rooms.len())?;
    for (room, id) in plan.rooms.iter().zip(&plan.scene_sfx_ids) {
        let scene = int(room, "scene_id")?;
        verify_scene_audio(table, scene, &std::fs::read(chunks.join(format!("chunk_{id}.scenesfx")))?)?;
    }
    Ok(())
}

/// The chunk ids of each kind, numbered by kind as the guest's manifests index them.
struct Ids {
    rooms: usize,
    clips: usize,
    atlases: usize,
}

/// The chunks of WORLD.PAK: the cooked inventories and the id each kind starts at.
pub struct Plan {
    pub rooms: Vec<Value>,
    pub clips: usize,
    pub atlases: Vec<Value>,
    pub bundles: Vec<Value>,
    pub world_banks: Vec<Value>,
    pub effect_base: usize,
    pub bank_ids: Vec<usize>,
    pub music_ids: Vec<usize>,
    pub scene_sfx_ids: Vec<usize>,
    pub menu_id: usize,
    /// Code and art chunks by id, with the scene index each one heads or ends.
    pub code_ids: Vec<(usize, usize)>,
    pub art_ids: Vec<(usize, usize)>,
    /// The stream tails of the scenes read in two parts (host/scene_bank.py `split_stream`), by id, with
    /// the scene index each one ends the group of.
    pub tail_ids: Vec<(usize, usize)>,
    /// The boot's own code chunks (the title's, modules.rs `BOOT_CODE_CHUNKS`).
    pub boot_ids: Vec<usize>,
    pub data_ids: Vec<usize>,
    /// The scene spec chunks (scene_specs.rs), by manifest scene, numbered after the stream tails.
    pub spec_ids: Vec<usize>,
}

/// WORLD.PAK chunk ids in disc order, which is read order rather than kind.
///
/// Chunk ids keep numbering the payloads by kind, as the guest's manifests
/// index them; only where each one sits changes. Boot's reads come first in
/// the order it makes them: the world bank before the title, the quick map's
/// art, the title's own code (the boot chunk) and the title art, then the SFX bank, Focus, Geo and Runner; then the
/// ambience clips, which a scene gate reads when its area first needs one. Then
/// each manifest scene gets one contiguous group with everything a scene gate
/// reads for it, in the order game/src/disc.rs `admit_scenes` reads it: its
/// code chunk, one-shot bank, coverage, effect art, atlases, the scene, its
/// world metadata and its art chunk. Last, the area music premixes, which only
/// the refill reads, and the carried data packages.
pub fn disc_order(p: &Plan) -> Result<Vec<usize>> {
    let ids = Ids {
        rooms: p.rooms.len(),
        clips: p.clips,
        atlases: p.atlases.len(),
    };
    let (clip_base, atlas_base) = (ids.rooms, ids.rooms + ids.clips);
    let focus = atlas_base + ids.atlases + 1;
    if p.bank_ids.len() != AUDIO_BANKS.len() {
        return Err("six canonical audio/map bank chunks are required".into());
    }
    if p.scene_sfx_ids.len() != p.rooms.len() {
        return Err("one scene sound bank per manifest scene".into());
    }
    let (boot, world, game_map) = (&p.bank_ids[..3], p.bank_ids[3], p.bank_ids[4]);
    // The title's code heads the title art: read first, the art follows on the very next sector.
    let mut order = vec![world, game_map];
    order.extend(&p.boot_ids);
    order.extend([p.menu_id, boot[0], focus, boot[1], boot[2]]);
    order.push(p.bank_ids[5]);
    order.extend(clip_base + 1..=clip_base + ids.clips);
    for (index, room) in p.rooms.iter().enumerate() {
        if int(room, "chunk_id")? != index + 1
            || room
                .get("scene_index")
                .map_or(Ok(index), |_| int(room, "scene_index"))?
                != index
        {
            return Err("scene chunk ids are not manifest order".into());
        }
        let mut cover = Vec::new();
        for b in &p.bundles {
            if int(b, "scene_index")? == index {
                cover.push(int(b, "chunk_id")?);
            }
        }
        let bank = p
            .world_banks
            .get(index)
            .ok_or("missing world metadata bank")?;
        if cover.len() != 1 || int(bank, "scene_id")? != int(room, "scene_id")? {
            return Err(format!("scene group does not line up: {index}").into());
        }
        order.extend(p.code_ids.iter().filter(|c| c.1 == index).map(|c| c.0));
        order.extend([
            p.scene_sfx_ids[index],
            cover[0],
            p.effect_base + int(room, "scene_id")? + 1,
        ]);
        for (i, a) in p.atlases.iter().enumerate() {
            if int(a, "scene_index")? == index {
                order.push(atlas_base + i + 1);
            }
        }
        // The scene's enemy types come before the scene chunk, so the split windows (everything but the scene and
        // its metadata, then those two) keep their shape and a prefetch holds the specs with the atlases.
        order.push(*p.spec_ids.get(index).ok_or("one spec chunk per manifest scene")?);
        order.extend([int(room, "chunk_id")?, int(bank, "chunk_id")?]);
        order.extend(p.art_ids.iter().filter(|c| c.1 == index).map(|c| c.0));
        // The stream tail follows the group (and its art), so the gate's own reads never reach it.
        order.extend(p.tail_ids.iter().filter(|c| c.1 == index).map(|c| c.0));
    }
    order.extend(&p.music_ids);
    order.extend(&p.data_ids);
    let mut seen = order.clone();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() != order.len() {
        return Err("disc order repeats a chunk".into());
    }
    Ok(order)
}

/// The opening movies of a disc: raw-sector XA files, in play order. The player
/// that reads them is a blob inside the game's boot art, not a disc program.
pub struct Intro {
    pub movies: Vec<PathBuf>,
}

/// What goes into the image besides the pack.
pub struct Songs {
    /// Raw 2336-byte-sector XA files (`mkisopsx --xa-file`).
    pub xa: Vec<PathBuf>,
    /// Red Book tracks (`--cdda-track`), for comparing against an older disc.
    pub cdda: Vec<PathBuf>,
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    std::fs::copy(from, to).map_err(|e| format!("{} -> {}: {e}", from.display(), to.display()))?;
    Ok(())
}

/// Stage every chunk of WORLD.PAK in `chunks` as `chunk_<id>.<kind>` and
/// return the plan's chunk ids. `modules` is the guest build's modules.json.
fn stage(root: &Path, chunks: &Path, modules: &Value) -> Result<Plan> {
    let packed = json(&root.join(".hkpsx/packed-scenes.json"))?;
    let rooms = list(&packed, "scenes")?.to_vec();
    let hk = root.join(".hkpsx");
    let arena = int(&packed, "scene_arena_bytes")?;
    let clips = list(&json(&hk.join("ambience.json"))?, "clips")?.to_vec();
    let atlases = list(&packed, "atlases")?.to_vec();
    let coverage = json(&hk.join("scene-certificates.json"))?;
    let bundles = list(&coverage, "bundles")?.to_vec();
    let focus = json(&hk.join("focus-audio.json"))?;
    let world_banks = packed
        .get("world_metadata")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let (nr, nc) = (rooms.len(), clips.len());
    for room in &rooms {
        copy(
            &root.join(path_of(room, "path")?),
            &chunks.join(format!("chunk_{}.hk", int(room, "chunk_id")?)),
        )?;
    }
    for (i, clip) in clips.iter().enumerate() {
        copy(
            &root.join(path_of(clip, "path")?),
            &chunks.join(format!("chunk_{}.adpcm", nr + i + 1)),
        )?;
    }
    for (i, atlas) in atlases.iter().enumerate() {
        copy(
            &root.join(path_of(atlas, "path")?),
            &chunks.join(format!("chunk_{}.atlas", nr + nc + i + 1)),
        )?;
    }
    copy(
        &root.join(path_of(&focus, "path")?),
        &chunks.join(format!("chunk_{}.focus", nr + nc + atlases.len() + 1)),
    )?;
    for bundle in &bundles {
        copy(
            &root.join(path_of(bundle, "path")?),
            &chunks.join(format!("chunk_{}.coverage", int(bundle, "chunk_id")?)),
        )?;
    }
    for bank in &world_banks {
        copy(
            &root.join(path_of(bank, "path")?),
            &chunks.join(format!("chunk_{}.worldmeta", int(bank, "chunk_id")?)),
        )?;
    }
    // One effect-art chunk per catalogue scene id, after the world metadata chunks.
    let effect_base = nr + nc + atlases.len() + 1 + bundles.len() + world_banks.len();
    let effects = json(&hk.join("break-effects/report.json"))?;
    validate_launches(&effects)?;
    let effect_chunks = list(&effects, "chunks")?;
    for entry in effect_chunks {
        copy(
            &root.join(path_of(entry, "path")?),
            &chunks.join(format!(
                "chunk_{}.effectart",
                effect_base + int(entry, "scene_id")? + 1
            )),
        )?;
    }
    // The SFX, Geo, Runner and world ADPCM banks and the map art, last by kind
    // and in the guest's AUDIO_BANKS order.
    let mut bank_ids = Vec::new();
    for (i, name) in AUDIO_BANKS.iter().enumerate() {
        let payload = root.join("data").join(name);
        if (std::fs::metadata(&payload)?.len() as usize).div_ceil(2048) * 2048 > arena {
            return Err(format!(
                "Audio bank does not fit the startup room arena: {}",
                payload.display()
            )
            .into());
        }
        bank_ids.push(effect_base + effect_chunks.len() + i + 1);
        copy(
            &payload,
            &chunks.join(format!("chunk_{}.bank", bank_ids[i])),
        )?;
    }
    // The area music premixes, after the banks: streamed, never staged.
    let area = json(&hk.join("area-music.json"))?;
    let mut music_ids = Vec::new();
    for (i, track) in list(&area, "tracks")?.iter().enumerate() {
        music_ids.push(bank_ids[bank_ids.len() - 1] + i + 1);
        copy(
            &root.join(path_of(track, "path")?),
            &chunks.join(format!("chunk_{}.music", music_ids[i])),
        )?;
    }
    // One one-shot bank per manifest scene, numbered after the music.
    let sfx = json(&hk.join("scene-sfx.json"))?;
    let mut scene_sfx_ids = Vec::new();
    let sfx_base = music_ids
        .last()
        .copied()
        .unwrap_or(bank_ids[bank_ids.len() - 1]);
    for (i, room) in rooms.iter().enumerate() {
        let id = int(room, "scene_id")?;
        let payload = root
            .join("data/scene-sfx")
            .join(format!("scene_{id}.adpcm"));
        let expected = field(
            field(field(&sfx, "scenes")?, &id.to_string())?,
            "chunk_sha256",
        )?
        .as_str()
        .unwrap_or("");
        if sha256(&payload)? != expected {
            return Err(format!(
                "Scene sound bank changed after cooking: {}",
                payload.display()
            )
            .into());
        }
        scene_sfx_ids.push(sfx_base + i + 1);
        copy(
            &payload,
            &chunks.join(format!("chunk_{}.scenesfx", scene_sfx_ids[i])),
        )?;
    }
    // The title art, numbered last so no older chunk id moved, then the rooms'
    // code chunks in manifest scene order.
    let menu_id = scene_sfx_ids[scene_sfx_ids.len() - 1] + 1;
    copy(
        &root.join("data/boot-art.hk"),
        &chunks.join(format!("chunk_{menu_id}.menu")),
    )?;
    let (mut code_ids, mut art_ids, mut boot_ids, mut data_ids) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (c, chunk) in list(modules, "chunks")?.iter().enumerate() {
        let id = menu_id + 1 + c;
        match field(chunk, "kind")?.as_str() {
            Some("data") => data_ids.push(id),
            Some("boot") => boot_ids.push(id),
            Some("code") => code_ids.push((id, int(chunk, "scene_index")?)),
            _ => art_ids.push((id, int(chunk, "scene_index")?)),
        }
        copy(
            &path_of(chunk, "path")?,
            &chunks.join(format!("chunk_{id}.hkmd")),
        )?;
    }
    // The stream tails of the scenes read in two parts, after the package chunks.
    let mut tail_ids = Vec::new();
    for (index, room) in rooms.iter().enumerate() {
        if room.get("split_gap_len").and_then(Value::as_u64).unwrap_or(0) > 0 {
            let id = menu_id + 1 + list(modules, "chunks")?.len() + tail_ids.len();
            copy(
                &root.join(path_of(room, "split_tail_stored_path")?),
                &chunks.join(format!("chunk_{id}.hktail")),
            )?;
            tail_ids.push((id, index));
        }
    }
    // One spec chunk per manifest scene, after the tails (data/scene-specs, host/hk-build/scene_specs.rs).
    let mut spec_ids = Vec::new();
    let spec_base = menu_id + 1 + list(modules, "chunks")?.len() + tail_ids.len();
    for (i, room) in rooms.iter().enumerate() {
        let id = spec_base + i;
        copy(
            &root
                .join("data/scene-specs")
                .join(format!("scene_{}.hkspec", int(room, "scene_id")?)),
            &chunks.join(format!("chunk_{id}.spec")),
        )?;
        spec_ids.push(id);
    }
    Ok(Plan {
        rooms,
        clips: nc,
        atlases,
        bundles,
        world_banks,
        effect_base,
        bank_ids,
        music_ids,
        scene_sfx_ids,
        menu_id,
        code_ids,
        art_ids,
        tail_ids,
        boot_ids,
        data_ids,
        spec_ids,
    })
}

/// The disc's name in the library: `Hollow Knight (hk-psx).bin` and `.cue`, the
/// way Half-Life's is `Half-Life (hl-psx)`. The cue's FILE line is quoted, so
/// the spaces and parentheses need no escaping. `host/paths.py` has the same name.
pub const DISC_NAME: &str = "Hollow Knight (hk-psx)";

/// HK_DEV_RAM=8 (host/dev_ram.py): the build needs a dev kit's 8 MiB and never ships.
pub fn dev_ram() -> bool {
    std::env::var("HK_DEV_RAM").is_ok_and(|v| v.trim() == "8")
}

/// The pair's name for this build: `DISC_NAME`, or with ` DEV-8MB` for a dev 8 MiB build, so that
/// such a disc can neither replace the shipping pair nor be taken for it (host/paths.py agrees).
pub fn disc_name() -> String {
    if dev_ram() {
        format!("{DISC_NAME} DEV-8MB")
    } else {
        DISC_NAME.to_string()
    }
}
/// The name the pair had before it was renamed; an install removes any pair left under it.
const LEGACY_DISC_NAME: &str = "hk-psx";
/// The GitHub repository recorded in the installed provenance.
const REPOSITORY: &str = "EBonura/hk-psx";

/// The library's data track.
pub fn disc_bin(library: &Path) -> PathBuf {
    library.join(format!("{}.bin", disc_name()))
}

/// The library's cue sheet.
pub fn disc_cue(library: &Path) -> PathBuf {
    library.join(format!("{}.cue", disc_name()))
}

/// Build the disc image from the staged guest: the pack chunks, the order they
/// are read in and the songs, into `library/Hollow Knight (hk-psx).bin` and
/// `.cue` and `Hollow Knight (hk-psx).provenance.json`, replacing the previous
/// files only once the new ones are complete and removing a pair left under the
/// old name `hk-psx` (the shared `psx-library` install). `work` holds the chunk
/// staging, the order file and the disc staging (the guest build's output directory).
///
/// `intro`: the opening movies, for a game built with the `intro` feature.
/// `route_input` is known when the caller also built the guest. Standalone repacks leave it unknown.
pub fn package(
    root: &Path,
    exe: &Path,
    work: &Path,
    library: &Path,
    songs: &Songs,
    intro: Option<&Intro>,
    route_input: Option<bool>,
) -> Result<()> {
    // A room loan guest is packed only with the image, history and chunks its passing proof was made on
    // (module_publish.rs `loan_proof`); the gate receipt written since is the only difference allowed.
    // Fails closed: modules.json must say whether the guest links room loans and the link map the audio check reads
    // must agree; a missing file refuses.
    if crate::loan_binding::links_loans(work, guest_map(work).as_deref())? || work.join("loan-proof.json").exists() {
        crate::loan_binding::check(work, &std::fs::read(exe)?, root)?;
    }
    let modules = json(&work.join("modules.json"))?;
    let chunks = work.join("disc-chunks");
    let _ = std::fs::remove_dir_all(&chunks);
    std::fs::create_dir_all(&chunks)?;
    let plan = stage(root, &chunks, &modules)?;
    check_staged_audio(work, exe, &chunks, &plan)?;
    let order = work.join("world-pack-order.txt");
    std::fs::write(
        &order,
        disc_order(&plan)?
            .iter()
            .map(|i| format!("{i}\n"))
            .collect::<String>(),
    )?;
    let temp = work.join("disc-stage");
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp)?;
    let staged = temp.join(format!("{}.bin", disc_name()));
    // The scene table (SCENES.TBL at LBA 22, the scene core's ABI): HK is one Program with one START scene. The
    // core hash is the prebuilt core's, the one the EXE carries (psx-core `link`); mkisopsx checks the EXE ends with
    // it. HK itself never switches, so it never reads the table; a launcher's core switch into HK does.
    let scenes = temp.join("hk.scenes");
    std::fs::write(&scenes, "program PSX.EXE -\nscene START PSX.EXE start\n")?;
    let mut command = Command::new("cargo");
    command
        .args(["run", "--locked", "--release", "--manifest-path"])
        .arg(root.join(".psoxide/tools/mkisopsx/Cargo.toml"))
        .arg("--")
        .arg("--exe")
        .arg(exe)
        .arg("--out")
        .arg(&staged)
        .args(["--volume", if dev_ram() { "HKDEV8" } else { "HKPSX" }, "--world-pack-extra-dir"])
        .arg(&chunks)
        .arg("--world-pack-order-file")
        .arg(&order)
        .arg("--scenes")
        .arg(&scenes)
        .arg("--core-image")
        .arg(root.join(".psoxide/sdk/crates/psx-core/prebuilt/psx-core.bin"));
    if let Some(intro) = intro {
        for movie in &intro.movies {
            command.arg("--xa-file").arg(movie);
        }
    }
    for track in &songs.cdda {
        command.arg("--cdda-track").arg(track);
    }
    for file in &songs.xa {
        command.arg("--xa-file").arg(file);
    }
    println!("+ {command:?}");
    let status = command.current_dir(root).status()?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&temp);
        return Err(format!("mkisopsx failed with {status}").into());
    }
    install_staged(
        &staged.with_extension("cue"),
        library,
        psx_library::Source::from_git(root, REPOSITORY)?,
        &provenance_base(root, intro, route_input)?,
    )?;
    std::fs::remove_dir_all(&temp)?;
    std::fs::remove_dir_all(&chunks)?;
    Ok(())
}

/// What the installed provenance records beyond the disc itself: the component pins and, for a
/// disc with the opening movies, the intro cook's record (the encoder, the ffmpeg that decoded the
/// install's movies and the SHA-256 of every input and stream, `.hkpsx/intro/cook-record.json`).
fn provenance_base(root: &Path, intro: Option<&Intro>, route_input: Option<bool>) -> Result<Value> {
    let mut base = pins(root)?;
    if let Some(enabled) = route_input {
        base["route_input"] = Value::Bool(enabled);
    }
    if let Some(dir) = intro.and_then(|i| i.movies.first()).and_then(|m| m.parent()) {
        base["intro_cook"] = json(&dir.join("cook-record.json"))?;
    }
    if dev_ram() {
        base["dev_ram"] = serde_json::json!({
            "ram_mib": 8,
            "ships": false,
            "note": "Needs a dev kit (8 MiB). Never install, burn or release this disc.",
        });
    }
    Ok(base)
}

/// The component revisions the disc was built with, for the provenance record: the guest SDK,
/// the emulator the routes replay on and the XA encoder's SDK, from the lock files.
fn pins(root: &Path) -> Result<Value> {
    let mut pins = serde_json::Map::new();
    for (key, file) in [
        ("sdk", "sdk.lock.json"),
        ("emulator", "emulator.lock.json"),
        ("xa_encoder", "xa-encoder.lock.json"),
    ] {
        pins.insert(
            key.into(),
            field(&json(&root.join(file))?, "revision")?.clone(),
        );
    }
    Ok(serde_json::json!({ "pins": pins }))
}

/// Publish the staged pair (`cue` and the bin beside it) into `library` as `DISC_NAME`, with
/// the provenance record, removing a pair left under the old name.
fn install_staged(
    cue: &Path,
    library: &Path,
    source: psx_library::Source,
    provenance_base: &Value,
) -> Result<()> {
    let installed = psx_library::install(
        &psx_library::Request::new(cue, library, &disc_name(), source)
            .with_legacy_stem(LEGACY_DISC_NAME)
            .with_provenance_base(provenance_base),
    )?;
    for path in &installed.removed {
        println!("REMOVED stale {}", path.display());
    }
    println!("INSTALLED -> {}", installed.cue.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_shares_seed_prefixes_but_never_aliases_a_ninth_launch() {
        let mut emitters: Vec<_> = (0..launch_key::CAPACITY)
            .map(|n| serde_json::json!({"source": n << 16, "angle_offset": -3932160}))
            .collect();
        emitters.push(serde_json::json!({"source": 65535, "angle_offset": -3932160}));
        let scene = |rows: &[Value]| serde_json::json!({"scenes":{"Lake":{"emitters":rows}}});
        assert!(validate_launches(&scene(&emitters)).is_ok());
        emitters.push(serde_json::json!({"source": 65535, "angle_offset": 0}));
        assert!(validate_launches(&scene(&emitters)).unwrap_err().to_string().contains("Lake"));
    }
    use serde_json::json;

    #[test]
    fn staged_audio_must_match_the_linked_guest_even_when_the_cook_is_self_consistent() {
        let mut image = vec![0u8; 2048 + 32];
        image[..8].copy_from_slice(b"PS-X EXE");
        image[24..28].copy_from_slice(&0x8001_0000u32.to_le_bytes());
        image[28..32].copy_from_slice(&32u32.to_le_bytes());
        // Only the second scene has this audio. The map offset is nonzero.
        image[2068..2072].copy_from_slice(&4u32.to_le_bytes());
        image[2072..2076].copy_from_slice(&hk_cook::spu::fnv(b"bank").to_le_bytes());
        let map = "80010008 80010008 18 1 hk_psx::scene_sfx::BANKS";
        let table = scene_audio_table(&image, map, 2).unwrap();
        verify_scene_audio(table, 1, b"bank").unwrap();
        for payload in [b"bad".as_slice(), b"stale", b"same"] {
            assert!(verify_scene_audio(table, 1, payload).is_err());
        }
        assert!(verify_scene_audio(table, 0, b"bank").is_err());
        assert!(verify_scene_audio(table, 2, b"bank").is_err());
        assert!(scene_audio_table(&image, map, 1).is_err());
        assert!(scene_audio_table(&image[..2079], map, 2).is_err());
        assert!(scene_audio_table(&image, "", 2).is_err());
        assert!(scene_audio_table(&image, &format!("{map}\n{map}"), 2).is_err());
    }


    #[test]
    fn the_library_pair_is_named_like_half_life_and_python_agrees() {
        let library = Path::new("/library");
        assert_eq!(
            disc_bin(library),
            Path::new(&format!("/library/{}.bin", disc_name()))
        );
        assert_eq!(
            disc_cue(library),
            Path::new(&format!("/library/{}.cue", disc_name()))
        );
        // HK_DEV_RAM=8 marks the pair (host/dev_ram.py); the shipping name is DISC_NAME itself.
        assert!(disc_name().starts_with(DISC_NAME));
        let paths = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../paths.py"))
            .unwrap();
        assert!(paths.contains(&format!("DISC_NAME = '{DISC_NAME}'")));
    }

    #[test]
    fn a_staged_disc_is_installed_with_a_record_and_the_old_pair_is_removed() {
        let scratch = std::env::temp_dir().join(format!("hk-disc-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let (stage, library) = (scratch.join("stage"), scratch.join("library"));
        std::fs::create_dir_all(&stage).unwrap();
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(stage.join("Hollow Knight (hk-psx).bin"), b"disc").unwrap();
        std::fs::write(
            stage.join("Hollow Knight (hk-psx).cue"),
            "FILE \"Hollow Knight (hk-psx).bin\" BINARY\n  TRACK 01 MODE2/2352\n",
        )
        .unwrap();
        std::fs::write(library.join("hk-psx.bin"), b"disc").unwrap();
        std::fs::write(library.join("hk-psx.cue"), "FILE hk-psx.bin BINARY\n").unwrap();
        let source =
            psx_library::Source::from_git(Path::new(env!("CARGO_MANIFEST_DIR")), REPOSITORY)
                .expect("the tests run in a git checkout");
        install_staged(
            &stage.join("Hollow Knight (hk-psx).cue"),
            &library,
            source,
            &json!({"pins": {"sdk": "x"}}),
        )
        .unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&library)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let name = disc_name();
        assert_eq!(
            names,
            [
                format!("{name}.bin"),
                format!("{name}.cue"),
                format!("{name}.provenance.json"),
            ]
        );
        let record: Value = serde_json::from_slice(
            &std::fs::read(library.join(format!("{name}.provenance.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(record["pins"]["sdk"], "x");
        assert_eq!(
            record["artifacts"]["bin"]["sha256"],
            sha256(&disc_bin(&library)).unwrap()
        );
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    fn plan() -> Plan {
        Plan {
            rooms: vec![
                json!({"chunk_id": 1, "scene_id": 5}),
                json!({"chunk_id": 2, "scene_id": 6}),
            ],
            clips: 0,
            atlases: Vec::new(),
            bundles: vec![
                json!({"scene_index": 0, "chunk_id": 10}),
                json!({"scene_index": 1, "chunk_id": 11}),
            ],
            world_banks: vec![
                json!({"scene_id": 5, "chunk_id": 20}),
                json!({"scene_id": 6, "chunk_id": 21}),
            ],
            effect_base: 30,
            bank_ids: vec![40, 41, 42, 43, 44,45],
            music_ids: Vec::new(),
            scene_sfx_ids: vec![50, 51],
            menu_id: 52,
            code_ids: vec![(53, 1)],
            art_ids: Vec::new(),
            tail_ids: Vec::new(),
            boot_ids: Vec::new(),
            data_ids: Vec::new(),
            spec_ids: vec![80, 81],
        }
    }

    #[test]
    fn boot_reads_come_first_in_the_order_boot_makes_them() {
        let order = disc_order(&plan()).unwrap();
        // The world bank, the map art, the title art, the SFX bank, Focus, Geo, Runner.
        assert_eq!(order[..8], [43, 44, 52, 40, 3, 41, 42,45]);
    }

    #[test]
    fn the_titles_code_comes_just_before_the_title_art() {
        let mut p = plan();
        p.boot_ids = vec![60];
        let order = disc_order(&p).unwrap();
        // The world bank, the map art, the title's code, the title art, the SFX bank, Focus, Geo, Runner.
        assert_eq!(order[..9], [43, 44, 60, 52, 40, 3, 41, 42, 45]);
    }

    #[test]
    fn missing_overlay_bank_is_refused() {
        let mut p = plan();
        p.bank_ids.pop();
        assert!(disc_order(&p).is_err());
    }

    #[test]
    fn a_code_chunk_heads_its_scene_group() {
        let order = disc_order(&plan()).unwrap();
        let at = order.iter().position(|&c| c == 51).unwrap();
        assert_eq!(order[at - 1], 53);
        assert_eq!(order.iter().filter(|&&c| c == 53).count(), 1);
    }

    #[test]
    fn a_scene_group_is_sfx_coverage_effects_specs_scene_metadata() {
        let order = disc_order(&plan()).unwrap();
        let at = order.iter().position(|&c| c == 50).unwrap();
        assert_eq!(order[at..at + 6], [50, 10, 36, 80, 1, 20]);
    }

    #[test]
    fn a_stream_tail_ends_its_scene_group() {
        let mut p = plan();
        p.tail_ids = vec![(90, 0)];
        let order = disc_order(&p).unwrap();
        // The scene's world metadata, then its tail; the next scene's group (its code chunk) follows.
        let at = order.iter().position(|&c| c == 90).unwrap();
        assert_eq!(order[at - 1], 20);
        assert_eq!(order[at + 1], 53);
    }

    #[test]
    fn music_then_data_packages_come_last() {
        let mut p = plan();
        p.music_ids = vec![60, 61];
        p.data_ids = vec![70];
        let order = disc_order(&p).unwrap();
        assert_eq!(order[order.len() - 3..], [60, 61, 70]);
    }

    #[test]
    fn a_misnumbered_scene_or_a_repeated_chunk_is_refused() {
        let mut p = plan();
        p.rooms[1] = json!({"chunk_id": 3, "scene_id": 6});
        assert!(disc_order(&p).is_err());
        let mut p = plan();
        p.music_ids = vec![40];
        assert!(disc_order(&p).is_err());
        let mut p = plan();
        p.scene_sfx_ids.pop();
        assert!(disc_order(&p).is_err());
        let mut p = plan();
        p.spec_ids.pop();
        assert!(disc_order(&p).is_err());
    }
}
