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
) -> Result<(u32, [u32; 2])> {
    let elf = Elf::parse(linked)?;
    let symbols = elf.symbols()?;
    let start = unique(&symbols, "__heap_start")?.address;
    let end = unique(&symbols, "__heap_end")?.address;
    let scene = unique(&symbols, "4disc7BUFFERS")?;
    let cover = unique(&symbols, "4disc15COVERAGE_BUFFER")?;
    let table = unique(&symbols, "HK_ROOM_LOANS")?;
    // The supported 2 MiB linker profile reserves the top of RAM for the
    // module pool and stack. A changed profile needs a separate review.
    if end != pool
        || end != 0x801d6f00
        || start > end
        || scene.bytes as usize != loan_layout::SCENE
        || cover.bytes != capacity
        || cover.address < 0x80010000
        || capacity == 0
        || cover
            .address
            .checked_add(capacity)
            .is_none_or(|n| n > scene.address)
        || scene
            .address
            .checked_add(scene.bytes)
            .is_none_or(|n| n > start)
        || table.bytes as usize != expected.len()
        || expected.is_empty()
        || table.address < 0x80010000
        || table
            .address
            .checked_add(table.bytes)
            .is_none_or(|n| n > cover.address)
    {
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
    Ok((end - start, [scene.address, cover.address]))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
