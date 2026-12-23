//! Final-link checks for the cold placement planner. A matching table alone
//! says nothing about warm handoffs or whether the guest obeys its grants.
use super::{loan_layout, Result};
use psoxide_hazard::overlay_elf::{Elf, Symbol};

fn unique<'a>(symbols: &[Symbol<'a>], name: &str) -> Result<Symbol<'a>> {
    let mut matches = symbols
        .iter()
        .filter(|s| s.name == name || (name.starts_with("4disc") && s.name.ends_with(name)));
    let found = *matches.next().ok_or_else(|| format!("missing {name}"))?;
    if matches.next().is_some() {
        return Err(format!("ambiguous {name}").into());
    }
    Ok(found)
}

fn runtime_matches(exe: &[u8], address: u32, expected: &[u8]) -> Result<()> {
    if exe.get(..8) != Some(b"PS-X EXE") || exe.len() < 2048 {
        return Err("missing runtime EXE header".into());
    }
    let start = u32::from_le_bytes(exe[24..28].try_into()?);
    let len = u32::from_le_bytes(exe[28..32].try_into()?) as usize;
    let body = exe[2048..].get(..len).ok_or("truncated runtime load")?;
    let offset = address.checked_sub(start).ok_or("table before load")? as usize;
    if !body.get(offset..).is_some_and(|b| b.starts_with(expected)) {
        return Err("runtime room loan table mismatch".into());
    }
    Ok(())
}

pub(super) fn verify(
    linked: &[u8],
    exe: &[u8],
    pool: u32,
    capacity: u32,
    expected: &[u8],
) -> Result<(u32, [u32; 2], [u32; 2])> {
    let elf = Elf::parse(linked)?;
    let symbols = elf.symbols()?;
    let start = unique(&symbols, "__heap_start")?.address;
    let end = unique(&symbols, "__heap_end")?.address;
    let scene = unique(&symbols, "4disc7BUFFERS")?;
    let cover = unique(&symbols, "4disc15COVERAGE_BUFFER")?;
    let table = unique(&symbols, "HK_ROOM_LOANS")?;
    if !arenas_fit(start, end, pool, (scene.address, scene.bytes), (cover.address, cover.bytes), capacity, (table.address, table.bytes), expected.len()) {
        return Err("linked room loan arena mismatch".into());
    }
    let (_, section) = elf
        .sections()
        .find(|(i, _)| *i == table.section as usize)
        .ok_or("missing room loan section")?;
    let offset = table
        .address
        .checked_sub(section.address)
        .ok_or("table before section")?;
    if !section
        .bytes
        .get(offset as usize..)
        .is_some_and(|b| b.starts_with(expected))
    {
        return Err("linked room loan table mismatch".into());
    }
    runtime_matches(exe, table.address, expected)?;
    // The arenas' addresses and sizes as the guest links them: the warm model's suffix ends come from these, never
    // from a setting.
    Ok((end - start, [scene.address, cover.address], [scene.bytes, cover.bytes]))
}

/// The linked arenas against the supported 2 MiB profile and the plan: the heap ends at the pool base, the scene
/// arena is loan_layout's, the coverage buffer is exactly `capacity` (the arena the table was planned against),
/// and the table, coverage buffer and scene arena sit in that order below the heap. Addresses and sizes are
/// (address, bytes) of the linked symbols.
#[allow(clippy::too_many_arguments)]
fn arenas_fit(
    start: u32,
    end: u32,
    pool: u32,
    scene: (u32, u32),
    cover: (u32, u32),
    capacity: u32,
    table: (u32, u32),
    expected: usize,
) -> bool {
    // The supported 2 MiB linker profile reserves the top of RAM for the
    // module pool and stack. A changed profile needs a separate review.
    !(end != pool
        || end != 0x801d6f00
        || start > end
        || scene.1 as usize != loan_layout::SCENE
        || cover.1 != capacity
        || cover.0 < 0x80010000
        || capacity == 0
        || cover.0.checked_add(capacity).is_none_or(|n| n > scene.0)
        || scene.0.checked_add(scene.1).is_none_or(|n| n > start)
        || table.1 as usize != expected
        || expected == 0
        || expected % 11 != 0
        || table.0 < 0x80010000
        || table.0.checked_add(table.1).is_none_or(|n| n > cover.0))
}

/// The bytes the runtime EXE loads at the linked symbol `name`: what the guest reads there at run time
/// (the publisher writes `HK_FX_FIT` and `HK_FX_PACK_SECTORS` into the image, not the link).
pub(super) fn image_bytes(linked: &[u8], exe: &[u8], name: &str) -> Result<Vec<u8>> {
    let elf = Elf::parse(linked)?;
    let symbol = unique(&elf.symbols()?, name)?;
    if exe.get(..8) != Some(b"PS-X EXE") || exe.len() < 2048 {
        return Err("missing runtime EXE header".into());
    }
    let start = u32::from_le_bytes(exe[24..28].try_into()?);
    let len = u32::from_le_bytes(exe[28..32].try_into()?) as usize;
    let body = exe[2048..].get(..len).ok_or("truncated runtime load")?;
    let offset = symbol.address.checked_sub(start).ok_or("symbol before load")? as usize;
    Ok(body
        .get(offset..offset + symbol.bytes as usize)
        .ok_or_else(|| format!("{name} outside the runtime load"))?
        .to_vec())
}

/// Where host/code_modules.py links code module `k`: LINK_BASE + k * LINK_STRIDE.
const LINK_BASE: u32 = 0x80408000;
const LINK_STRIDE: u32 = 0x10000;

/// The code modules as the final link holds them, a source apart from the transport config: each
/// `.mod_<name>` section's name and the id its link address gives, and the module count the guest
/// compiled (`modules::SLOTS`, one 12-byte slot per module and package).
pub(super) fn linked_modules(linked: &[u8]) -> Result<(Vec<(usize, String)>, usize)> {
    let elf = Elf::parse(linked)?;
    let code = module_sections(elf.sections().map(|(_, section)| (section.name, section.address)))?;
    let symbols = elf.symbols()?;
    let mut slots = symbols.iter().filter(|s| s.name.ends_with("_6hk_psx7modules5SLOTS"));
    let table = slots.next().ok_or("missing modules::SLOTS")?;
    if slots.next().is_some() || table.bytes % 12 != 0 {
        return Err("ambiguous or odd modules::SLOTS".into());
    }
    Ok((code, table.bytes as usize / 12))
}

/// Each `.mod_<name>` section's id from its link address. A module's code starts on its stride; its
/// `.mod_<name>_rodata` (code_modules.py) follows it inside the same 64 KiB window, and is refused
/// anywhere else or without its module.
fn module_sections<'a>(sections: impl Iterator<Item = (&'a str, u32)>) -> Result<Vec<(usize, String)>> {
    let mut code = Vec::new();
    let mut rodata = Vec::new();
    for (section, address) in sections {
        let Some(name) = section.strip_prefix(".mod_") else {
            continue;
        };
        let offset = address.checked_sub(LINK_BASE).ok_or("module below its link base")?;
        match name.strip_suffix("_rodata") {
            Some(module) => rodata.push((offset / LINK_STRIDE, offset, module)),
            None if offset % LINK_STRIDE != 0 => return Err(format!("module {name} off its link stride").into()),
            None => code.push(((offset / LINK_STRIDE) as usize, name.to_owned())),
        }
    }
    for (window, offset, module) in rodata {
        let owner = code.iter().find(|(_, name)| name == module);
        if !owner.is_some_and(|&(id, _)| id as u32 == window && offset % LINK_STRIDE != 0) {
            return Err(format!("module {module}'s rodata outside its own link window").into());
        }
    }
    Ok(code)
}

/// The transport's names and code count against the link: every linked module section sits at its
/// own id among the first `code` names, and every code module either has one or is an empty package.
pub(super) fn check_linked(
    names: &[&str],
    code: usize,
    sizes: &[usize],
    linked: &[(usize, String)],
    count: usize,
) -> Result<()> {
    if count != names.len() || code > names.len() || sizes.len() != names.len() {
        return Err("linked module count differs from the transport".into());
    }
    let mut seen = vec![false; code];
    for (id, name) in linked {
        if *id >= code || names[*id] != name || std::mem::replace(&mut seen[*id], true) {
            return Err(format!("linked module {name} at id {id} is not that code module").into());
        }
    }
    if let Some(id) = (0..code).find(|&id| !seen[id] && sizes[id] != 0) {
        return Err(format!("code module {} has a package but no linked section", names[id]).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_rodata_section_rides_in_its_own_window() {
        let base = LINK_BASE;
        let ok = [(".mod_fk", base + LINK_STRIDE), (".mod_fk_rodata", base + LINK_STRIDE + 0x1a40), (".text", 0x80010000)];
        assert_eq!(module_sections(ok.into_iter()).unwrap(), vec![(1, "fk".to_owned())]);
        let other_window = [(".mod_fk", base + LINK_STRIDE), (".mod_fk_rodata", base + 2 * LINK_STRIDE + 0x40)];
        assert!(module_sections(other_window.into_iter()).is_err());
        let orphan = [(".mod_fk_rodata", base + LINK_STRIDE + 0x40)];
        assert!(module_sections(orphan.into_iter()).is_err());
        let off_stride = [(".mod_fk", base + LINK_STRIDE + 4)];
        assert!(module_sections(off_stride.into_iter()).is_err());
    }

    #[test]
    fn compare_at_linked_address_inside_declared_load_only() {
        let mut exe = vec![0; 4096];
        exe[..8].copy_from_slice(b"PS-X EXE");
        exe[24..28].copy_from_slice(&0x80010000u32.to_le_bytes());
        exe[28..32].copy_from_slice(&2048u32.to_le_bytes());
        exe[4085..].fill(3);
        assert!(runtime_matches(&exe, 0x800107f5, &[3; 11]).is_ok());
        assert!(runtime_matches(&exe, 0x800107f5, &[4; 11]).is_err());
        assert!(runtime_matches(&exe, 0x8000ffff, &[3; 11]).is_err());
        assert!(runtime_matches(&exe[..4095], 0x800107f5, &[3; 11]).is_err());
        exe[28..32].copy_from_slice(&2047u32.to_le_bytes());
        assert!(runtime_matches(&exe, 0x800107f5, &[3; 11]).is_err());
    }

    /// The exercise of 16 December on the relink ELF's own table: King's Pass (row 0) and Tutorial_01 (row 1)
    /// as planned, then the Shade moved a sector into the room's code, and single descriptor bytes changed.
    #[test]
    fn a_runtime_table_one_byte_off_the_plan_is_refused() {
        let plan: [u8; 22] = [36, 33, 33, 64, 128, 36, 134, 29, 47, 29, 12, 36, 33, 33, 64, 76, 36, 82, 88, 47, 33, 28];
        let mut exe = vec![0; 2048 + 4096];
        exe[..8].copy_from_slice(b"PS-X EXE");
        exe[24..28].copy_from_slice(&0x80010000u32.to_le_bytes());
        exe[28..32].copy_from_slice(&4096u32.to_le_bytes());
        exe[2048 + 0x271..2048 + 0x271 + plan.len()].copy_from_slice(&plan);
        assert!(runtime_matches(&exe, 0x80010271, &plan).is_ok());
        // Tutorial_01's Shade slot 36 to 30, into the sectors its own code holds.
        let mut moved = plan;
        moved[11] = 30;
        assert!(runtime_matches(&exe, 0x80010271, &moved).is_err());
        for at in 0..plan.len() {
            let mut bad = exe.clone();
            bad[2048 + 0x271 + at] ^= 1;
            assert!(runtime_matches(&bad, 0x80010271, &plan).is_err(), "byte {at}");
        }
    }

    #[test]
    fn the_link_and_the_transport_agree_on_the_code_modules() {
        let names = ["a", "b", "c", "art"];
        let linked = vec![(0, "a".to_owned()), (1, "b".to_owned())];
        // c is an empty package: no section, nothing to place.
        assert!(check_linked(&names, 3, &[4, 8, 0, 16], &linked, 4).is_ok());
        assert!(check_linked(&names, 3, &[4, 8, 12, 16], &linked, 4).is_err());
        assert!(check_linked(&names, 2, &[4, 8, 0, 16], &linked, 4).is_ok());
        assert!(check_linked(&names, 1, &[4, 8, 0, 16], &linked, 4).is_err());
        assert!(check_linked(&names, 3, &[4, 8, 0, 16], &linked, 5).is_err());
        let swapped = vec![(0, "b".to_owned()), (1, "a".to_owned())];
        assert!(check_linked(&names, 3, &[4, 8, 0, 16], &swapped, 4).is_err());
        let twice = vec![(0, "a".to_owned()), (0, "a".to_owned())];
        assert!(check_linked(&names, 3, &[4, 0, 0, 16], &twice, 4).is_err());
    }

    #[test]
    fn reject_ambiguous_and_missing_table_symbols() {
        let table = Symbol {
            name: "HK_ROOM_LOANS",
            address: 0x80100000,
            bytes: 957,
            kind: 1,
            section: 1,
        };
        assert!(unique(&[table], table.name).is_ok());
        assert!(unique(&[table, table], table.name).is_err());
        assert!(unique(&[], table.name).is_err());
    }

    /// The coverage buffer must be linked at exactly the planned arena: a word under or over it, or the cooked
    /// arena when the plan needed more, is refused; so is a buffer that runs into the scene arena.
    #[test]
    fn the_coverage_buffer_is_linked_at_the_planned_arena() {
        let pool = 0x801d6f00;
        let scene = (pool - loan_layout::SCENE as u32 - 0x1000, loan_layout::SCENE as u32);
        let start = scene.0 + scene.1;
        let table = (0x80150000, 957);
        let fit = |cover: (u32, u32), capacity| arenas_fit(start, pool, pool, scene, cover, capacity, table, 957);
        assert!(fit((0x80160000, 45880), 45880));
        assert!(!fit((0x80160000, 45240), 45880), "the cooked arena linked under a plan that needed more");
        assert!(!fit((0x80160000, 45876), 45880));
        assert!(!fit((0x80160000, 45884), 45880));
        assert!(!fit((scene.0 - 45876, 45880), 45880), "a buffer running into the scene arena");
        assert!(fit((scene.0 - 45880, 45880), 45880));
        assert!(!arenas_fit(start, pool, pool, scene, (0x80160000, 45880), 45880, table, 946), "table size");
    }
}
