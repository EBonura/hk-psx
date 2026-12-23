/// NailSlash.Awake's layer-16 Clash Tink child. Only the vertical triggers
/// coincide with the damage polygon. The lateral triggers inherit the same
/// pivot, scale and facing as Slash / AltSlash (resources.assets children
/// 6555 and 6494, Q16). Like HeroHit, a wall attack uses mirrored Slash.
pub(crate) fn overlaps(blade: &[[i32; 2]], hit: &hk_sim::HeroHit, player: &hk_sim::Player, scale: i32) -> bool {
    const SIDE_TINK: [[[i32; 2]; 6]; 2] = [
        [[-134010, 53067], [-201635, 9815], [-214901, -45742], [-184019, -79381], [-17050, -111949], [21478, 82638]],
        [[-83043, 67297], [-184750, 24618], [-211877, -33413], [-166791, -83707], [-27076, -110685], [14369, 64592]],
    ];
    let kind = hit.kind as usize;
    if kind >= 2 {
        return crate::world::polygons_overlap(blade, hit.points());
    }
    let pivot = crate::charms::NAIL_PIVOTS[kind];
    let mut tink = SIDE_TINK[kind];
    for p in &mut tink {
        let [x, y] = hk_sim::hero_attack::scaled(*p, pivot, scale);
        *p = [player.x - hit.facing * x, player.y + y];
    }
    crate::world::polygons_overlap(blade, &tink)
}
