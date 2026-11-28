"""Alpha-ramp sheets drawn as untextured gouraud bands, not as textures.

Greenpath's acid fog is `water_fog`: a white sprite whose alpha changes only
from top to bottom (a soft S-shaped rise, an opaque band, a short fall),
stretched 40 to 180 units wide over the acid. Cooked as scenery it became a
41x11 texture of a few palette steps drawn additively, which showed as flat
stepped slabs. Its colour is the renderer tint and its alpha a function of one
axis, so the sheet is exactly a stack of horizontal bands, each with an alpha
that is linear between its edges: a few gouraud quads, no texels.

The original blends it over the scenery, B*(1 - a) + T*a. The PS1 cannot
scale the framebuffer by (1 - a); its blend equations are B/2 + F/2, B + F,
B - F and B + F/4. The average is the only one that scales B, and it is the
original's blend exactly at a = 1/2 whatever B is. So the renderer
(game/src/render.rs `ramp_band`) draws a band by its alpha:

* a < 1/4: B + a*(T - M), one add or subtract pass (two if the channels
  differ in sign), M being the scene's mean graded scenery colour, the stand-in
  for B. The error is a*(B - M).
* 1/4 <= a < 1/2: one average pass with F = M*(1 - 2a) + 2a*T, giving
  B/2 + F/2. The error is (1/2 - a)*(M - B), at most a quarter of B - M.
* a >= 1/2: first an average pass with T, which is the blend at 1/2 exactly
  and leaves (B + T)/2, then the rule above for what is left, a' = 2a - 1,
  over that result (whose stand-in is (M + T)/2): the error halves again.
* a >= 240/255: T, one flat quad.

The error never exceeds a quarter of how far B is from M, so the fog no longer
overshoots where the scenery behind it is brighter than the scene's mean (the
acid, the light shafts, the other fog sheets); before, B - a*M + a*T did, and
saturated toward white. The cook splits each fitted band at the alphas where
the rule changes (SPLIT_ALPHAS), so every band is drawn by one rule, except
that pieces shorter than MIN_BAND_PX on screen stay merged (the guest then
takes the rule at the band's middle alpha).

A ramp draw is a scenery draw record with material `RAMP` and the band's own
quad. Its texture is one fully transparent 4x4 texture, so every certificate,
core and coverage pass treats it as see-through; its tint bytes are the alpha
at the band's first edge (vertices 0 and 1), the alpha at its second edge
(vertices 2 and 3), and the colour kind (0 black, 1 the scene's Sprites/Lit
sheet colour, 2 its unlit sheet colour). The colours are graded per scene
(host/scene_grading.py `SCENE_FOGS`), so the coloured sheets of one scene that
share a shader must share their tint (Fungus1_04 has one of each).
"""
import struct

RAMP = 2
KIND_BLACK = 0
KIND_LIT = 1
KIND_UNLIT = 2
# A row's alpha may differ across x by this much and still be one band row.
ROW_SPREAD = 8
# Visible texels must be white (the tint is the colour).
WHITE = 240
# A sheet is a ramp only if this share of its rows is soft (16..223).
SOFT_SHARE = 0.25
# Bands: the fewest whose largest alpha error is at most TARGET_ERROR, never
# more than MAX_BANDS (the error then reported is what that many reach).
TARGET_ERROR = 8
MAX_BANDS = 6
# Bands whose two edges are both under this alpha are not drawn.
INVISIBLE = 3
# The alphas where the renderer's rule changes (module doc): below 64 the
# add/subtract pass, then the average pass, from 128 an average with the tint
# first (then add/subtract below 160, average above), and from 240 a flat quad.
SPLIT_ALPHAS = (64, 128, 160, 240)
# A split piece shorter than this many screen pixels is not split off.
MIN_BAND_PX = 3


def band_rule(a0, a1):
    """How game/src/render.rs `ramp_band` draws a band whose edges have
    alphas a0 and a1: 'flat', or (k, 'net' | 'average') with k the leading
    average passes with the tint. Decided at the band's middle alpha."""
    mid = (a0 + a1) // 2
    if mid >= SPLIT_ALPHAS[3]:
        return 'flat'
    k = 1 if mid >= SPLIT_ALPHAS[1] else 0
    lifted = (mid << k) - ((1 << k) - 1) * 255
    return k, 'net' if lifted < SPLIT_ALPHAS[0] else 'average'


def band_packets(a0, a1):
    """The most packets `ramp_band` writes for the band: one flat quad, or k
    average passes and then two add/subtract passes or one average pass."""
    rule = band_rule(a0, a1)
    if rule == 'flat':
        return 1
    k, last = rule
    return k + (2 if last == 'net' else 1)


def row_alphas(image, alpha=1.0):
    """Per-row mean alpha (0..255, renderer alpha applied) of a white sheet
    whose alpha depends only on y, or None."""
    rgba = image.convert('RGBA')
    w, h = rgba.size
    data = list(rgba.get_flattened_data() if hasattr(rgba, 'get_flattened_data') else rgba.getdata())
    rows = []
    for y in range(h):
        row = data[y * w:(y + 1) * w]
        a = [p[3] for p in row]
        if max(a) - min(a) > ROW_SPREAD:
            return None
        if any(min(p[:3]) < WHITE for p in row if p[3] >= 16):
            return None
        rows.append(sum(a) / w * alpha)
    if h < 8 or sum(1 for a in rows if 16 <= a < 224) < SOFT_SHARE * h:
        return None
    return rows


def _segments(rows, eps):
    """Greedy knots: positions in rows (0..h) and alphas, each segment's linear
    interpolation within eps of every row centre it spans."""
    h = len(rows)
    xs = [0.0] + [k + 0.5 for k in range(h)] + [float(h)]
    vs = [rows[0]] + list(rows) + [rows[-1]]
    knots = [0]
    i = 0
    while i < len(xs) - 1:
        j = i + 1
        while j + 1 < len(xs):
            k = j + 1
            ok = all(abs(vs[i] + (vs[k] - vs[i]) * (xs[m] - xs[i]) / (xs[k] - xs[i]) - vs[m]) <= eps
                     for m in range(i + 1, k))
            if not ok:
                break
            j = k
        knots.append(j)
        i = j
    return [(xs[k] / h, vs[k]) for k in knots]


def _max_error(rows, knots):
    h = len(rows)
    worst = 0.0
    for y, v in enumerate(rows):
        t = (y + 0.5) / h
        for (t0, a0), (t1, a1) in zip(knots, knots[1:]):
            if t0 <= t <= t1:
                worst = max(worst, abs(a0 + (a1 - a0) * (t - t0) / (t1 - t0) - v))
                break
    return worst


def fit(rows):
    """Knots [(t, alpha 0..255)] from t 0 (first image row) to 1, and the
    largest error against the rows (alpha levels): the fewest bands within
    TARGET_ERROR, or if that takes more than MAX_BANDS, the closest fit
    MAX_BANDS reach."""
    knots = _segments(rows, TARGET_ERROR)
    eps = TARGET_ERROR
    while len(knots) - 1 > MAX_BANDS:
        eps += 1
        knots = _segments(rows, eps)
    knots = [(t, max(0, min(255, round(a)))) for t, a in knots]
    return knots, _max_error(rows, knots)


def ramp_material(source, file, renderer):
    """'lit' or 'unlit' when the renderer is a plain alpha-blended sprite
    (Sprites/Default or Sprites/Lit, white material colour), else None."""
    from materials import premultiplied_sprite
    refs = renderer['m_Materials']
    if len(refs) != 1:
        return None
    obj = source.ref(file, refs[0])
    material = source.read(obj)
    shader = source.read(source.ref(obj.assets_file, material['m_Shader']))
    if not premultiplied_sprite(material, shader):
        return None
    return 'lit' if shader['m_ParsedForm']['m_Name'] == 'Sprites/Lit' else 'unlit'


def axis_aligned(points):
    (x0, y0), (x1, y1), (x2, y2), (x3, y3) = [(p[0], p[1]) for p in points]
    close = lambda a, b: abs(a - b) < 1e-6
    return close(y0, y1) and close(y2, y3) and close(x0, x2) and close(x1, x3)


def bands(points, knots, height_px):
    """[(band points, alpha at its first edge, alpha at its second)] down the
    sheet: points 0,1 are image row 0's edge, 2,3 the last row's. Each fitted
    segment is split where its alpha crosses one of SPLIT_ALPHAS, unless the
    piece would be under MIN_BAND_PX of the sheet's `height_px` on screen."""
    lerp = lambda a, b, t: [a[k] + (b[k] - a[k]) * t for k in range(3)]
    out = []
    for (t0, a0), (t1, a1) in zip(knots, knots[1:]):
        if a0 < INVISIBLE and a1 < INVISIBLE:
            continue
        cuts = sorted((c - a0) / (a1 - a0) for c in SPLIT_ALPHAS if min(a0, a1) < c < max(a0, a1))
        span = (t1 - t0) * height_px
        edges = [0.0]
        for u in cuts:
            if (u - edges[-1]) * span >= MIN_BAND_PX:
                edges.append(u)
        if len(edges) > 1 and (1 - edges[-1]) * span < MIN_BAND_PX:
            edges.pop()
        edges.append(1.0)
        for u0, u1 in zip(edges, edges[1:]):
            s0, s1 = t0 + (t1 - t0) * u0, t0 + (t1 - t0) * u1
            b0, b1 = round(a0 + (a1 - a0) * u0), round(a0 + (a1 - a0) * u1)
            top = [lerp(points[0], points[2], s0), lerp(points[1], points[3], s0)]
            bottom = [lerp(points[0], points[2], s1), lerp(points[1], points[3], s1)]
            out.append((top + bottom, b0, b1))
    return out


def transparent_texture(atlas):
    """The one fully transparent 4x4 texture every ramp draw names."""
    return atlas.add_quantized(4, 4, bytes(32), bytes(8))


def ramp_record(record):
    """True for a 44-byte draw record that is a ramp band."""
    return record[43] == RAMP


_PROFILES = {}


def sheet(source, file, renderer, sprite, sid, points):
    """The ramp a scenery SpriteRenderer draws, or None: {'knots', 'error',
    'kind', 'rgb', 'shading'}. Profiles are cached per sprite and alpha."""
    if not axis_aligned(points):
        return None
    color = renderer['m_Color']
    key = (sid, color['a'])
    if key not in _PROFILES:
        rows = row_alphas(sprite.image, color['a'])
        _PROFILES[key] = None if rows is None else fit(rows)
    profile = _PROFILES[key]
    if profile is None:
        return None
    shading = ramp_material(source, file, renderer)
    if shading is None:
        return None
    rgb = [color[k] for k in 'rgb']
    kind = KIND_BLACK if max(rgb) < 1 / 255 else KIND_LIT if shading == 'lit' else KIND_UNLIT
    return {'knots': profile[0], 'error': profile[1], 'kind': kind, 'rgb': [round(v, 6) for v in rgb], 'shading': shading}
