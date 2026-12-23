use super::{map, Cover, MappedScissors};
#[allow(dead_code)]
#[path = "alpha_scissor_reference.rs"]
mod reference;
fn cover(rects: &[[u8; 4]]) -> [u8; 20] {
    let mut c = [0; 20];
    c[0] = rects.len() as u8;
    for (i, r) in rects.iter().enumerate() {
        c[4 + i * 4..8 + i * 4].copy_from_slice(r);
    }
    c
}
fn quad(left: i16, top: i16, dx: i16, dy: i16) -> [(i16, i16); 4] {
    [(left, top), (left + dx, top), (left, top + dy), (left + dx, top + dy)]
}
fn compare(xy: [(i16, i16); 4], w: u16, h: u16, c: &[u8], out: &mut MappedScissors) -> bool {
    let expected = reference::map(xy, w, h, c);
    let kept = map(xy, w, h, || c, out);
    assert_eq!(kept, expected.is_some(), "{xy:?} {w}x{h} {c:?}");
    // A refused quad exposes nothing, whatever the storage held before.
    let (rects, count, saved) = expected.map_or(([[0; 4]; 4], 0, 0), |s| (s.rects, s.count, s.saved_pixels));
    assert_eq!(out.as_slice(), &rects[..count], "{xy:?} {w}x{h} {c:?}");
    assert_eq!(out.saved_pixels(), saved);
    kept
}
#[test]
fn a_cover_handle_is_one_pointer_and_none_is_refused() {
    assert_eq!(core::mem::size_of::<Cover>(), core::mem::size_of::<usize>());
    let bytes = cover(&[[0, 0, 7, 31]]);
    assert_eq!(unsafe { Cover::bind(Some(&bytes)).get() }, &bytes);
    assert_eq!(unsafe { Cover::NONE.get() }, &[255; 20]);
}
#[test]
fn the_cover_is_read_only_for_a_quad_worth_clipping() {
    let mut storage = core::mem::MaybeUninit::uninit();
    let out = MappedScissors::initialize(&mut storage);
    for xy in [quad(320, 0, 64, 64), quad(0, 0, 16, 8), quad(0, 0, 0, 64), quad(0, 0, 1024, 64)] {
        assert!(!map(xy, 32, 32, || panic!("read the cover"), out));
    }
}
#[test]
fn random_quads_and_covers_match_the_reference_in_reused_storage() {
    let mut storage = core::mem::MaybeUninit::<MappedScissors>::uninit();
    unsafe {
        storage.as_mut_ptr().cast::<u8>().write_bytes(0xa5, core::mem::size_of::<MappedScissors>());
    }
    let out = MappedScissors::initialize(&mut storage);
    assert!(out.as_slice().is_empty());
    let mut seed = 0x66152837u32;
    let mut next = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 3) % n
    };
    let mut kept = 0;
    for _ in 0..400_000 {
        let (w, h) = (1 + next(256), 1 + next(256));
        // Four columns of the texture, each keeping some rows; now and then one leaves it.
        let mut rects = Vec::new();
        for column in 0..next(5) {
            let (l, r) = (w * column / 4, w * (column + 1) / 4);
            if l < r {
                let (x, y) = (l + next(r - l), next(h));
                let far = if next(40) == 0 { 256 } else { h };
                rects.push([x, y, next(r - x), next(far - y)].map(|v| v as u8));
            }
        }
        let (dx, dy) = (next(1025) as i16, next(513) as i16);
        let xy = quad(
            next(1400) as i16 - 1040,
            next(800) as i16 - 530,
            if next(2) == 0 { dx } else { -dx },
            if next(2) == 0 { dy } else { -dy },
        );
        kept += usize::from(compare(xy, w as u16, h as u16, &cover(&rects), out));
    }
    assert!(kept > 50_000, "{kept}");
}
