//! Reindex static, unshared planes when the scene exceeds its CLUT bank.
//! Only combine disjoint texture pairs. Never touch actor or mask indices.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
fn word(b: &[u8], i: usize) -> usize {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap()) as usize
}
fn int(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn put(b: &mut [u8], i: usize, x: usize) {
    b[i..i + 4].copy_from_slice(&u32::try_from(x).unwrap().to_le_bytes());
}
fn mask(b: &[u8], p: usize) -> bool {
    word(b, p) == 0 && word(b, p + 2) == 1 && (2..16).all(|i| word(b, p + i * 2) == 0x8000)
}
#[derive(Clone, Copy)]
struct Texture {
    t: usize,
    p: usize,
    page: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
impl Texture {
    fn texels(&self) -> impl Iterator<Item = usize> + '_ {
        (self.y..self.y + self.h).flat_map(move |y| {
            (self.x..self.x + self.w).map(move |x| self.page * 65536 + y * 256 + x)
        })
    }
}
fn sample(b: &[u8], t: Texture, k: usize) -> usize {
    let code = (b[int(b, 88) + k / 2] >> (k % 2 * 4)) & 15;
    word(b, int(b, 84) + word(b, t.t + 10) * 32 + code as usize * 2)
}
fn compact(b: &[u8], limit: usize, protected: &BTreeSet<usize>) -> (Vec<u8>, Vec<usize>) {
    assert_eq!(&b[..8], b"HKSCNE01");
    assert_eq!(int(b, 48), b.len());
    let n = int(b, 36);
    let pal = int(b, 84);
    let pages = int(b, 88);
    assert_eq!(pal + 32 * n, pages);
    let mut used = vec![0u8; int(b, 40) * 65536];
    let mut refs = vec![0; n];
    let mut tex = Vec::new();
    for i in 0..int(b, 16) {
        let t = int(b, 64) + i * 16;
        let a = Texture {
            t,
            page: word(b, t),
            x: word(b, t + 2),
            y: word(b, t + 4),
            w: word(b, t + 6),
            h: word(b, t + 8),
            p: word(b, t + 10),
        };
        refs[a.p] += 1;
        if a.page != 65535 {
            assert!(a.x + a.w <= 256 && a.y + a.h <= 256 && a.page < int(b, 40));
            for k in a.texels() {
                used[k] = used[k].saturating_add(1)
            }
        }
        tex.push(a);
    }
    let mut candidates = Vec::new();
    for &a in &tex {
        if a.page == 65535
            || refs[a.p] != 1
            || protected.contains(&a.p)
            || mask(b, pal + a.p * 32)
            || a.texels().any(|k| used[k] != 1)
        {
            continue;
        }
        let colors: BTreeSet<_> = a.texels().map(|k| sample(b, a, k)).collect();
        candidates.push((a, colors));
    }
    candidates.sort_by_key(|(a, s)| (s.len(), a.p));
    let mut out = b.to_vec();
    let mut removed = BTreeMap::new();
    while n - removed.len() > limit && !candidates.is_empty() {
        let (a, colors) = candidates.remove(0);
        let Some(j) = candidates
            .iter()
            .rposition(|(_, s)| colors.union(s).count() <= 16)
        else {
            continue;
        };
        let (other, s) = candidates.remove(j);
        let words: Vec<_> = colors.union(&s).copied().collect();
        let row = pal + a.p * 32;
        out[row..row + 32].fill(0);
        for (i, &v) in words.iter().enumerate() {
            out[row + i * 2..row + i * 2 + 2].copy_from_slice(&(v as u16).to_le_bytes())
        }
        assert!(!mask(&out, row));
        for t in [a, other] {
            for k in t.texels() {
                let slot = words.binary_search(&sample(b, t, k)).unwrap() as u8;
                let shift = (k % 2) * 4;
                let byte = &mut out[pages + k / 2];
                *byte = (*byte & !(15 << shift)) | (slot << shift);
            }
        }
        removed.insert(other.p, a.p);
    }
    assert!(
        n - removed.len() <= limit,
        "cannot fit without changing source colours"
    );
    let mut map = vec![0; n];
    let mut next = 0;
    for (i, dst) in map.iter_mut().enumerate() {
        if removed.contains_key(&i) {
            continue;
        }
        *dst = next;
        out.copy_within(pal + i * 32..pal + (i + 1) * 32, pal + next * 32);
        next += 1;
    }
    for (old, to) in removed {
        map[old] = map[to]
    }
    for a in &tex {
        out[a.t + 10..a.t + 12].copy_from_slice(&(map[a.p] as u16).to_le_bytes())
    }
    let delta = (n - next) * 32;
    put(&mut out, 36, next);
    put(&mut out, 48, b.len() - delta);
    for i in (88..=100).step_by(4) {
        put(&mut out, i, int(b, i) - delta)
    }
    for i in 0..int(b, 12) {
        let room = int(b, 96) + i * 40;
        for at in (room + 20..room + 36).step_by(4) {
            put(&mut out, at, int(b, at) - delta)
        }
    }
    out.drain(pages - delta..pages);
    for a in tex {
        let old = pal + a.p * 32;
        let new = pal + map[a.p] * 32;
        if a.page == 65535 || mask(b, old) || protected.contains(&a.p) {
            assert_eq!(b[old..old + 32], out[new..new + 32])
        }
        if a.page != 65535 {
            assert!(a.texels().all(|k| sample(b, a, k) == sample(&out, a, k)))
        }
    }
    (out, map)
}
fn main() {
    let mut args = std::env::args().skip(1).map(|x| x.parse().unwrap());
    let limit = args.next().unwrap();
    let mut b = Vec::new();
    std::io::stdin().read_to_end(&mut b).unwrap();
    hk_format::Scene::parse(&b).expect("invalid input scene");
    let (out, map) = compact(&b, limit, &args.collect());
    hk_format::Scene::parse(&out).expect("invalid packed scene");
    let mut w = std::io::stdout().lock();
    for i in map {
        w.write_all(&(i as u16).to_le_bytes()).unwrap()
    }
    w.write_all(&out).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    // Two adjoining 3-pixel rectangles share a byte. The next six entries
    // exercise the exclusion rules, even though each needs few colours.
    const PAL: usize = 128 + 8 * 16;
    const PAGE: usize = PAL + 8 * 32;
    fn half(b: &mut [u8], at: usize, v: usize) {
        b[at..at + 2].copy_from_slice(&(v as u16).to_le_bytes());
    }
    fn fixture() -> Vec<u8> {
        let len = PAGE + 32768;
        let mut b = vec![0; len];
        b[..8].copy_from_slice(b"HKSCNE01");
        for (at, n) in [
            (16, 8),
            (36, 8),
            (40, 1),
            (48, len),
            (64, 128),
            (84, PAL),
            (88, PAGE),
            (92, len),
            (96, len),
            (100, len),
        ] {
            put(&mut b, at, n);
        }
        for i in 0..8 {
            let t = 128 + i * 16;
            half(&mut b, t + 2, 3 * i);
            half(&mut b, t + 6, 3);
            half(&mut b, t + 8, 1);
            half(&mut b, t + 10, i);
            half(&mut b, PAL + 32 * i + 2, 0x8000 + i);
            half(&mut b, PAL + 32 * i + 4, 1 + i);
        }
        b[PAGE..PAGE + 12].copy_from_slice(&[0x10, 0x22, 0x10, 0x12, 0x10, 0, 0, 1, 0, 0, 2, 0]);
        // 2 is additive. 3 is a streamed frame. 4 is a binary mask.
        half(&mut b, 128 + 16 * 3, 65535);
        for k in 1..16 {
            half(
                &mut b,
                PAL + 4 * 32 + 2 * k,
                if k == 1 { 1 } else { 0x8000 },
            );
        }
        // 5 and 6 share pixels. 7 shares a palette with 6.
        half(&mut b, 128 + 16 * 6 + 2, 15);
        half(&mut b, 128 + 16 * 7 + 10, 6);
        b
    }
    #[test]
    fn exact_even_when_adjacent_nibbles_are_reindexed() {
        let b = fixture();
        let (out, ids) = compact(&b, 7, &BTreeSet::from([2]));
        assert_eq!(ids, [0, 0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(out.len() + 32, b.len());
        assert_eq!(int(&out, 36), 7);
        assert_eq!(int(&out, 88), PAGE - 32);
        assert_eq!(&out[PAGE - 32 + 3..], &b[PAGE + 3..]);
        assert_eq!(&out[PAL + 32..PAGE - 32], &b[PAL + 64..PAGE]);
        assert_eq!(compact(&out, 7, &BTreeSet::from([1])).0, out);
    }
    #[test]
    #[should_panic(expected = "cannot fit")]
    fn refuses_to_modify_protected_rows() {
        compact(&fixture(), 6, &BTreeSet::from([2]));
    }
    #[test]
    #[should_panic(expected = "cannot fit")]
    fn refuses_more_than_sixteen_distinct_words() {
        let mut b = fixture();
        for i in 0..2 {
            let t = 128 + 16 * i;
            half(&mut b, t + 2, 64 + 16 * i);
            half(&mut b, t + 6, 16);
            for k in 0..16 {
                half(&mut b, PAL + 32 * i + k * 2, 16 * i + k);
            }
            b[PAGE + 32 + i * 8..PAGE + 40 + i * 8]
                .copy_from_slice(&[0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe]);
        }
        compact(&b, 7, &BTreeSet::from([2]));
    }
}
