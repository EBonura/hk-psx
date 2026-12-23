"""Recognize the Greenpath Moss Knights and cook their art bank.

The controller is shared/hk-sim/src/moss_knight.rs (docs/MOSS_KNIGHT.md). Six are placed in the
admitted scenes: three in Fungus1_21 (one awake, two dormant, one of those the `Battle Scene`'s
only enemy) and Fungus1_32's `Moss Knight B` and `Moss Knight C`, which share a position (B is the
arena's enemy, C replaces it once the arena is won). The sixth watches the lake in Fungus1_26.
The awake, dormant and lake starts are pinned independently by FSM digest.

The art is a boss bank (docs/BOSS-ART.md, the False Knight's and Gruz Mother's path): the twenty-one
body clips the FSM plays and the three slash effect clips, trimmed into parts that live in the
scene's own texture pages, at tk2d `_scale` 1.18. Measured on Fungus1_21 (2026-11-27): the same
clips as whole frames in the room stream are 208 KB against the 148 KB the scene's worst view has
left of its 256 KiB; as bank parts they are 133 KB of texels in four more scene pages and no
stream bytes. The corpse (`Corpse Moss Knight`) is the ordinary corpse path (effects.py).

tk2d rewrites the knight's BoxCollider2D from the sprite definition of the frame showing
(`tk2dBaseSprite.UpdateCollider`), so the hurt box is per sprite (`MK_SPRITE_BOX`); the physics body
is the walk frame's box, whose bottom every awake clip shares.
"""
import hashlib
import json
import math
from pathlib import Path

from actors import _component_records
from false_knight import fsm_digest
from runner import ASSEMBLIES, _one

ROOT = Path(__file__).resolve().parents[1]
CONTROL_FSM = 'Moss Knight Control'
LAKESIDE_SHA256 = '29ea4ed10b501ff71d8dc33d911de091fc40136801e20a880f48e0baa96e639a'
LAKE_RANGE_SHA256 = 'bd7091d04c3a61f9'
# Position of the Lake Range trigger's raycast, then bounds, in Q16.
LAKE_ORIGIN_X = 1376
LAKE_RANGE = [-393158, -180605, 48379, 123209]
CONTROL_SHA256 = {
    False: '72a7135717fa38d3ab085819ab05d8375d3dc324b069e6bc56dec4a87a501e41',
    True: 'de2285101dac4136bda1910a68dd2eb9b2920e5788fa905129e365eb31d093d4',
}
# `Detect Hit` on the children: the Wake Box that wakes him (Start Battle 0) or starts the
# battle (Start Battle 1, Fungus1_32), the hero-proximity Wake Range.
WAKE_BOX_SHA256 = {'eb1fc489a1b18684': 0, 'a24cf56a5980f163': 1}
WAKE_RANGE_SHA256 = 'ae3546dfbe51473a'
SPRITE_SCALE = 1.18
# Bank clips, in `moss_knight::Clip` then `moss_knight::Effect` order: (frames, fps, wrapMode).
CLIPS = (('Walk', 8, 12, 0), ('Turn', 2, 12, 2), ('Idle', 5, 12, 0), ('Dormant 1', 1, 30, 0),
         ('Dormant 2', 1, 30, 0), ('Shake', 2, 12, 0), ('Wake', 5, 12, 2), ('Shield Front', 11, 24, 1),
         ('Shield Top', 5, 12, 1), ('Shield Front Bump', 2, 12, 2), ('Shield Top Bump', 2, 12, 2),
         ('Unshield Front', 2, 12, 2), ('Unshield Top', 2, 12, 2), ('Slash', 21, 18, 2),
         ('Slash Quick', 10, 15, 2), ('Slash 2', 29, 24, 2), ('Slash End', 5, 12, 2), ('Evade', 7, 15, 2),
         ('Shoot', 10, 12, 2), ('Shoot End', 2, 12, 2), ('Lake Idle', 6, 12, 0),
         ('Slash Effect', 18, 18, 2), ('Slash Effect Quick', 10, 15, 2), ('Slash 2 Effect', 14, 24, 2))
CLIP_NAMES = tuple(c[0] for c in CLIPS)
# The pooled `Grass Ball`'s sprite rides the bank after the clips (`moss_knight::BALL_CLIP`).
BALL_CLIP = 'Grass Ball'
BANK_CLIPS = CLIP_NAMES + (BALL_CLIP,)
# Trigger frames the controller times its states by (moss_knight.rs).
TRIGGERS = {'Slash': [13, 14, 15, 16], 'Slash Quick': [5, 6, 7, 8], 'Slash 2': [10, 11], 'Evade': [2, 5], 'Shoot': [6]}
LOOP_START = {'Shield Front': 2, 'Shield Top': 2}
WALKER_FIELDS = dict(rightScale=-1., edgeXAdjuster=0., turnPause=1., pauses=0, idleClip='Idle', walkClip='Walk',
                     turnClip='Turn', ambush=0, waitForHeroX=0, preventTurn=0, ignoreHoles=0,
                     preventTurningToFaceHero=0, preventScaleChange=0, m_Enabled=1, walkSpeedR=3.5, walkSpeedL=-3.5)
# Child trigger boxes, local to the knight facing left, as moss_knight.rs's runtime reads them
# from data/moss_knight_art.rs. `Alert Range New` differs per placement and rides the spec.
RANGES = ('Attack Range', 'Evade Range', 'Spit Range')
WAKE_TRIGGER_SHA256 = '26bff7b382f956a1'
POLYGONS = ('Slash Hitbox', 'Slash2 Hitbox')
# `Wake Range` (Fungus1_21's two dormant knights) and Fungus1_32 C's trigger `Wake Box`, facing
# left, Q16: one value wherever they are placed, so the table carries them once.
WAKE_RANGE = [-230187, -164367, 311888, 409033]
WAKE_TRIGGER = [-542966, -176485, 542966, 605116]
# The two `Battle Control`s the arena roles reproduce (moss_knight.rs in the guest): Fungus1_21's
# (`Battle Scene`: the knight's death opens gate 15 1.5 s later) and Fungus1_32's (`Battle Scene v2`:
# its trigger or B's Wake Box starts it, BG CLOSE, two seconds after B dies BG OPEN).
AMBUSH_SHA256 = 'a717944c5a1c227d0c6503e19e419bfd7e68353bd51cb8090c548759b6b659d6'
LOCK_SHA256 = 'bbf966888a7f1804239c941e26ad382fdb7af32f2a7cde87f8fc64f16b4657a4'
# `Battle Scene v2`'s trigger box, world units (x0, y0, x1, y1), Q16.
LOCK_TRIGGER = [2964849, -371505, 3174963, 1149437]
# Scenes whose `Battle Control` the guest runs for a knight (role 1 and 2): their `Start Closed`
# gates load solid (host/battle_gates.py), because the arena here sends the BG OPEN.
DRIVEN_ARENAS = ('Fungus1_21', 'Fungus1_32')
# Bank budgets: the scene's texture pages (the False Knight's limit) and no stream at all.
PAGE_LIMIT = 18
STREAM_LIMIT = 0


def _near(a, b, tolerance=1e-4):
    return abs(float(a) - float(b)) <= tolerance


def _q16(value):
    return round(value * 65536)


def _children(sc, gid):
    out = {}
    for child in sc.transforms[sc.go_transform[gid]]['m_Children']:
        tid = child['m_PathID']
        kid = sc.transforms[tid]['m_GameObject']['m_PathID']
        out.setdefault(sc.gos[kid]['m_Name'], []).append(kid)
    return out


def _local_box(sc, kid, origin):
    """A child's trigger box relative to the knight (unmirrored placement: facing left)."""
    records = _component_records(sc, kid)
    boxes = [d for _, t, d in records if t == 'BoxCollider2D']
    if len(boxes) != 1 or not boxes[0]['m_IsTrigger'] or not boxes[0]['m_Enabled'] or boxes[0]['m_EdgeRadius']:
        raise ValueError('unsupported Moss Knight child trigger: ' + sc.gos[kid]['m_Name'])
    m = sc.world(sc.go_transform[kid])
    if abs(m[0][1]) > 1e-6 or abs(m[1][0]) > 1e-6 or m[0][0] <= 0 or m[1][1] <= 0:
        raise ValueError('rotated or mirrored Moss Knight child: ' + sc.gos[kid]['m_Name'])
    b = boxes[0]
    cx = m[0][3] + m[0][0] * b['m_Offset']['x'] - origin[0]
    cy = m[1][3] + m[1][1] * b['m_Offset']['y'] - origin[1]
    hx, hy = m[0][0] * b['m_Size']['x'] / 2, m[1][1] * b['m_Size']['y'] / 2
    return [_q16(cx - hx), _q16(cy - hy), _q16(cx + hx), _q16(cy + hy)]


def _polygon(sc, kid, origin):
    records = _component_records(sc, kid)
    polys = [d for _, t, d in records if t == 'PolygonCollider2D']
    if len(polys) != 1 or not polys[0]['m_IsTrigger'] or len(polys[0]['m_Points']['m_Paths']) != 1:
        raise ValueError('unsupported Moss Knight hitbox: ' + sc.gos[kid]['m_Name'])
    damage = [d for _, t, d in records if t == 'DamageHero']
    if len(damage) != 1 or damage[0]['damageDealt'] != 1:
        raise ValueError('unsupported Moss Knight hitbox damage')
    m = sc.world(sc.go_transform[kid])
    off = polys[0]['m_Offset']
    return [[_q16(m[0][3] + m[0][0] * (p['x'] + off['x']) - origin[0]),
             _q16(m[1][3] + m[1][1] * (p['y'] + off['y']) - origin[1])] for p in polys[0]['m_Points']['m_Paths'][0]]


def _fsm(records):
    fsms = {d['fsm']['name']: d for _, t, d in records if t == 'PlayMakerFSM'}
    if list(fsms) != [CONTROL_FSM]:
        raise ValueError('unsupported Moss Knight FSM set: ' + ', '.join(sorted(fsms)))
    control = fsms[CONTROL_FSM]
    bools = {v['name']: v['value'] for v in control['fsm']['variables'].get('boolVariables', [])}
    dormant = bool(bools.get('Dormant'))
    lakeside = bool(bools.get('Lakeside'))
    digest = fsm_digest(control['fsm'])
    if not control['m_Enabled'] or digest != (LAKESIDE_SHA256 if lakeside else CONTROL_SHA256[dormant]):
        raise ValueError('Moss Knight FSM changed: ' + digest)
    return dormant, lakeside, digest


def _child_fsm(sc, kid):
    fsms = [d for _, t, d in _component_records(sc, kid) if t == 'PlayMakerFSM']
    return fsm_digest(fsms[0]['fsm'])[:16] if len(fsms) == 1 else None


def _clips(source, sc, animator):
    if not animator['m_Enabled'] or animator['isRealtime']:
        raise ValueError('Moss Knight requires enabled scaled-time animation')
    library_o = source.ref(sc.file, animator['library'])
    clips = {c['name']: c for c in source.read(library_o)['clips'] if c['name']}
    for name, frames, fps, wrap in CLIPS:
        clip = clips.get(name)
        # tk2d reads `loopStart` only for LoopSection (1); Once clips carry stale ones.
        loop = clip.get('loopStart', 0) if clip is not None and clip['wrapMode'] == 1 else 0
        if clip is None or (len(clip['frames']), clip['fps'], clip['wrapMode'], loop) \
                != (frames, fps, wrap, LOOP_START.get(name, 0)):
            raise ValueError('unsupported Moss Knight animation: ' + name)
        if [i for i, f in enumerate(clip['frames']) if f.get('triggerEvent')] != TRIGGERS.get(name, []):
            raise ValueError('unsupported Moss Knight frame event: ' + name)
    return library_o


def recognize(sc, actor):
    """A shielded walker that dodges, spits and slashes twice; dormant or awake."""
    source = sc.source
    for name, expected in ASSEMBLIES.items():
        if hashlib.sha256((source.directory / 'Managed' / name).read_bytes()).hexdigest() != expected:
            raise ValueError('Moss Knight methods require a fresh source audit: ' + name)
    gid = actor['game_object']
    records = _component_records(sc, gid)
    dormant, lakeside, digest = _fsm(records)
    walkers = [d for _, t, d in records if t == 'Walker']
    if len(walkers) != 1:
        raise ValueError('Moss Knight requires exactly one Walker')
    for key, value in WALKER_FIELDS.items():
        actual = walkers[0].get(key)
        if (isinstance(value, float) and not _near(actual, value)) or (not isinstance(value, float) and actual != value):
            raise ValueError('unsupported Moss Knight Walker field: ' + key)
    if sc.gos[gid]['m_Layer'] != 11:
        raise ValueError('Moss Knight outside the enemy layer')
    matrix = sc.world(sc.go_transform[gid])
    if abs(abs(matrix[0][0]) - 1) > 1e-6 or abs(matrix[1][1] - 1) > 1e-6 or abs(matrix[0][1]) > 1e-6 \
            or abs(matrix[1][0]) > 1e-6 or abs(actor['position'][2]) > .02:
        raise ValueError('unsupported Moss Knight transform')
    mirror = -1 if matrix[0][0] < 0 else 1
    health = actor['health_manager']
    if health['hp'] != 50 or health['smallGeoDrops'] != 30 or health['mediumGeoDrops'] != 2 or health['largeGeoDrops'] \
            or health['invincible'] or health['invincibleFromDirection'] or health['preventInvincibleEffect'] \
            or not _near(health['invulnerableTime'], .25) or health['hasSpecialDeath']:
        raise ValueError('unsupported Moss Knight HealthManager variant')
    _, rigid = _one(records, 'Rigidbody2D')
    if rigid['m_BodyType'] != 0 or rigid['m_GravityScale'] != 1 or rigid['m_Constraints'] != 4:
        raise ValueError('unsupported Moss Knight rigid body')
    _, recoil = _one(records, 'Recoil')
    if recoil['freezeInPlace'] or recoil['recoilSpeedBase'] != 7 or not _near(recoil['recoilDuration'], .15) \
            or recoil['preventRecoilUp'] or not recoil['stopVelocityXWhenRecoilingUp']:
        raise ValueError('unsupported Moss Knight recoil')
    _, damage = _one(records, 'DamageHero')
    if damage['damageDealt'] != 1 or not damage['m_Enabled']:
        raise ValueError('unsupported Moss Knight contact damage')
    sprite = actor['tk2dSprite']
    if sprite['_color'] != {'r': 1., 'g': 1., 'b': 1., 'a': 1.} or not all(
            _near(sprite['_scale'][k], SPRITE_SCALE, 1e-6) for k in 'xy'):
        raise ValueError('unsupported Moss Knight sprite')
    _, animator = _one(records, 'tk2dSpriteAnimator')
    library_o = _clips(source, sc, animator)
    origin = actor['position'][:2]
    children = _children(sc, gid)

    def one(name):
        kids = children.get(name, [])
        if len(kids) != 1:
            raise ValueError(f'Moss Knight needs one {name} child, has {len(kids)}')
        return kids[0]
    # The boxes in the knight's own (facing-left) frame: undo a mirrored placement.
    unmirror = (lambda b: b) if mirror > 0 else (lambda b: [-b[2], b[1], -b[0], b[3]])
    ranges = {name: unmirror(_local_box(sc, one(name), origin)) for name in RANGES}
    polygons = {}
    for name in POLYGONS:
        points = _polygon(sc, one(name), origin)
        polygons[name] = points if mirror > 0 else [[-x, y] for x, y in points]
    alert = unmirror(_local_box(sc, one('Alert Range New'), origin))
    if lakeside:
        kid = one('Lake Range')
        if dormant or _child_fsm(sc, kid) != LAKE_RANGE_SHA256:
            raise ValueError('unsupported Moss Knight Lake Range')
        lake = unmirror(_local_box(sc, kid, origin))
        pivot = sc.point(kid)
        if (lake != LAKE_RANGE or mirror != 1 or _q16(pivot[0] - origin[0]) != LAKE_ORIGIN_X
                or _q16(pivot[1] - origin[1]) != 0 or not sc.active(kid)):
            raise ValueError(f'Lake Range pivot or box changed: {lake}')
    if alert[0] != -alert[2]:
        raise ValueError('Moss Knight alert range is not mirror-stable')
    # The nail's Wake Box (`Detect Hit` on TAKE DAMAGE) and, on Fungus1_32's C only, a second one on
    # the trigger layer that wakes him when the Knight walks in.
    boxes = {_child_fsm(sc, kid): kid for kid in children.get('Wake Box', [])}
    hit_boxes = [d for d in boxes if d in WAKE_BOX_SHA256]
    if len(hit_boxes) != 1 or len(boxes) != len(children['Wake Box']) \
            or set(boxes) - set(hit_boxes) - {WAKE_TRIGGER_SHA256}:
        raise ValueError('unsupported Moss Knight Wake Box set')
    wake_battle = WAKE_BOX_SHA256[hit_boxes[0]]
    ranges['Wake Box'] = unmirror(_local_box(sc, boxes[hit_boxes[0]], origin))
    wake_trigger = None
    if WAKE_TRIGGER_SHA256 in boxes:
        wake_trigger = unmirror(_local_box(sc, boxes[WAKE_TRIGGER_SHA256], origin))
        if WAKE_TRIGGER is not None and wake_trigger != WAKE_TRIGGER:
            raise ValueError(f'Moss Knight trigger Wake Box changed: {wake_trigger}')
    wake_range = None
    if 'Wake Range' in children:
        kid = one('Wake Range')
        if _child_fsm(sc, kid) != WAKE_RANGE_SHA256:
            raise ValueError('unsupported Moss Knight Wake Range')
        wake_range = unmirror(_local_box(sc, kid, origin))
        if wake_range != WAKE_RANGE:
            raise ValueError(f'Moss Knight Wake Range changed: {wake_range}')
    # Arena role: 1 the `Battle Scene` child in Fungus1_21 (its only enemy), 2 Fungus1_32's B (the
    # lock arena's enemy), 3 its C (seated once the arena is won). host/moss_arena.py proves both
    # Battle Controls; the names are the FSM's own `FindGameObject` targets.
    parent = sc.transforms[sc.go_transform[gid]]['m_Father']['m_PathID']
    parent_name = sc.gos[sc.transforms[parent]['m_GameObject']['m_PathID']]['m_Name'] if parent else ''
    name = sc.gos[gid]['m_Name']
    role = 1 if parent_name == 'Battle Scene' else 2 if name == 'Moss Knight B' else 3 if name == 'Moss Knight C' else 0
    if role:
        scenes = [g for g, go in sc.gos.items() if go['m_Name'] == ('Battle Scene' if role == 1 else 'Battle Scene v2')]
        controls = [d for g in scenes for _, kind, d in _component_records(sc, g) if kind == 'PlayMakerFSM']
        if len(scenes) != 1 or len(controls) != 1 \
                or fsm_digest(controls[0]['fsm']) != (AMBUSH_SHA256 if role == 1 else LOCK_SHA256):
            raise ValueError('Moss Knight arena Battle Control changed')
        if role > 1:
            boxes = [d for _, kind, d in _component_records(sc, scenes[0]) if kind == 'BoxCollider2D']
            m = sc.world(sc.go_transform[scenes[0]])
            b = boxes[0]
            cx, cy = m[0][3] + b['m_Offset']['x'], m[1][3] + b['m_Offset']['y']
            hx, hy = b['m_Size']['x'] / 2, b['m_Size']['y'] / 2
            trigger = [_q16(cx - hx), _q16(cy - hy), _q16(cx + hx), _q16(cy + hy)]
            if len(boxes) != 1 or not b['m_IsTrigger'] or m[0][0] != 1 or m[1][1] != 1 or trigger != LOCK_TRIGGER:
                raise ValueError(f'Moss Knight lock arena trigger changed: {trigger}')
    if (role in (2, 3)) != bool(wake_battle):
        raise ValueError('Moss Knight Start Battle Wake Box outside the Fungus1_32 arena')
    flags = (1 if dormant else 0) | (2 if wake_range else 0) | (4 if wake_trigger else 0) \
        | (8 if wake_battle else 0) | (role << 4) | (64 if lakeside else 0)
    # The walk frame's tk2d box is the physics body (facing left), relative to the origin.
    cx, cy, hx, hy = WALK_BOX
    body = [_q16((cx - hx) * SPRITE_SCALE), _q16((cy - hy) * SPRITE_SCALE),
            _q16((cx + hx) * SPRITE_SCALE), _q16((cy + hy) * SPRITE_SCALE)]
    if mirror > 0:
        body_world = body
    else:
        body_world = [-body[2], body[1], -body[0], body[3]]
    return {
        'kind': 'MossKnight', 'guest_enabled': True, 'fsm_sha256': {CONTROL_FSM: digest},
        'library_source': source.sid(library_o), 'dormant': dormant, 'flags': flags,
        'wake_battle': wake_battle, 'role': role, 'initial_direction': -mirror,
        'alert_q16': alert, 'ranges_q16': ranges, 'polygons_q16': polygons,
        'wake_range_q16': wake_range, 'wake_trigger_q16': wake_trigger,
        'body_bounds_q16': body_world, 'invincible': False, 'contact_damage': 1,
        # The stand-in clip the common spec slots hold; the bank draws him.
        'art_bindings': {'walk': 'Dormant 1', 'turn': 'Dormant 1'},
        'limitations': [
            'The art is a boss bank of the 21 body clips and 3 slash effect clips at every frame; the'
            ' grass particles (Idle/Move/Shake/Green Grass), the Spit Effect and Shot Burst are not presented.',
            'The hurt box is the box tk2d writes from the frame showing; the physics body is the walk frame\'s.',
            'Random draws (Attack Pause, the SendRandomEventV2 picks, Spit X jitter, Dormant 1/2) are a per-actor'
            ' deterministic sample, not Unity RNG parity.'],
    }


# The walk frame's sprite-definition box (centre, half extents) before the 1.18 scale.
# The six Lake Idle frames use a separate tk2d hurt box before the sentry wakes.
WALK_BOX = (0.03125, -0.5703125, 0.453125, 1.6015625)
LAKE_IDLE_BOX_Q16 = [-41083, -170373, 48333, 72499]


def _effect_children(sc, gid):
    """(scale x, scale y, offset x, offset y) of the slash effect sprites, local to the knight
    facing left: `Slash Effect` at the origin, `Slash2 Effect` at (-1.14, -0.59) at x scale 0.765.
    Their tk2dSprites draw at `_scale` 1 and share the knight's library."""
    out = {}
    origin = sc.world(sc.go_transform[gid])
    for name, clips in (('Slash Effect', ('Slash Effect', 'Slash Effect Quick')), ('Slash2 Effect', ('Slash 2 Effect',))):
        kids = _children(sc, gid).get(name, [])
        if len(kids) != 1:
            raise ValueError('Moss Knight needs one ' + name)
        records = {t: d for _, t, d in _component_records(sc, kids[0])}
        sprite = records.get('tk2dSprite')
        if sprite is None or sprite['_scale'] != {'x': 1., 'y': 1., 'z': 1.} or sprite['_color']['a'] != 1:
            raise ValueError('unsupported Moss Knight effect sprite: ' + name)
        m = sc.world(sc.go_transform[kids[0]])
        mirror = 1 if origin[0][0] > 0 else -1
        scale = (abs(m[0][0]), m[1][1], mirror * (m[0][3] - origin[0][3]), m[1][3] - origin[1][3])
        for clip in clips:
            out[clip] = scale
    return out


def _grass_ball(s, sc, gid):
    """The `PersonalObjectPool`'s one prefab, `Grass Ball`: its SpriteRenderer's sprite."""
    pools = [d for _, t, d in _component_records(sc, gid) if t == 'PersonalObjectPool']
    if len(pools) != 1 or len(pools[0]['startupPool']) != 1:
        raise ValueError('unsupported Moss Knight object pool')
    prefab_o = s.ref(sc.file, pools[0]['startupPool'][0]['prefab'])
    go = s.read(prefab_o)
    parts = {}
    for ref in go['m_Component']:
        c = s.ref(prefab_o.assets_file, ref['component'])
        parts[s.typename(c)] = (c, s.read(c))
    circle = parts['CircleCollider2D'][1]
    body = parts['Rigidbody2D'][1]
    if go['m_Name'] != 'Grass Ball' or not circle['m_IsTrigger'] or not _near(circle['m_Radius'], .4) \
            or parts['DamageHero'][1]['damageDealt'] != 1 or parts['Transform'][1]['m_LocalScale'] != {'x': 1., 'y': 1., 'z': 1.} \
            or not _near(body['m_GravityScale'], .07):
        raise ValueError('unsupported Moss Knight Grass Ball')
    renderer = parts['SpriteRenderer'][1]
    return s.ref(prefab_o.assets_file, renderer['m_Sprite'])


def _source_art(s, sc, actor):
    from cook import FOCAL, CAM_Z, MAX_TEXTURE_AXIS, tk_sprite, native_sprite
    textures, collections, sprites, clips, boxes = {}, {}, {}, {}, {}
    project = FOCAL / -CAM_Z
    lib_o = s.ref(sc.file, actor['tk2dSpriteAnimator']['library'])
    by_name = {c['name']: c for c in s.read(lib_o)['clips'] if c['name']}
    effects = _effect_children(sc, actor['game_object'])

    def admit(key, image, box):
        w = math.ceil((box[2] - box[0]) * project)
        h = math.ceil((box[3] - box[1]) * project)
        if w > MAX_TEXTURE_AXIS or h > MAX_TEXTURE_AXIS:
            raise ValueError(f'Moss Knight frame {key} {w}x{h} exceeds the texture axis')
        sprites[key] = (image, box, max(1, w), max(1, h))
    for name in CLIP_NAMES:
        sx, sy, ox, oy = effects.get(name, (SPRITE_SCALE, SPRITE_SCALE, 0., 0.))
        keys = []
        for frame in by_name[name]['frames']:
            co = s.ref(lib_o.assets_file, frame['spriteCollection'])
            sid = s.sid(co)
            if sid not in collections:
                collections[sid] = s.read(co)
            key = (sid, frame['spriteId'], round(sx, 6), round(sy, 6), round(ox, 6), round(oy, 6))
            if key not in sprites:
                image, box = tk_sprite(s, co.assets_file, collections[sid], frame['spriteId'], textures)
                admit(key, image, (box[0] * sx + ox, box[1] * sy + oy, box[2] * sx + ox, box[3] * sy + oy))
                d = collections[sid]['spriteDefinitions'][frame['spriteId']]
                if d['colliderType'] == 2 and name not in effects:
                    (cx, cy), (hx, hy) = [(v['x'], v['y']) for v in d['colliderVertices'][:2]]
                    boxes[key] = [_q16((cx - hx) * sx), _q16((cy - hy) * sy), _q16((cx + hx) * sx), _q16((cy + hy) * sy)]
                elif d['colliderType'] == 0 or name in effects:
                    boxes[key] = None
                else:
                    raise ValueError(f'Moss Knight {name} sprite has collider type {d["colliderType"]}')
            keys.append(key)
        clips[name] = {'record': by_name[name], 'keys': keys}
    # The pooled `Grass Ball`, one native sprite, as the bank's last clip.
    ball_o = _grass_ball(s, sc, actor['game_object'])
    image, box = native_sprite(ball_o)
    key = ('ball',)
    admit(key, image, box)
    boxes[key] = None
    clips[BALL_CLIP] = {'record': {'fps': 1., 'wrapMode': 2, 'frames': [None], 'loopStart': 0}, 'keys': [key]}
    walk = boxes[clips['Walk']['keys'][0]]
    for name in CLIP_NAMES[:21]:
        if name.startswith('Dormant'):
            continue
        for k in clips[name]['keys']:
            if name == 'Lake Idle':
                if boxes[k] != LAKE_IDLE_BOX_Q16:
                    raise ValueError('Moss Knight Lake Idle box changed')
                continue
            if boxes[k] is not None and boxes[k][1] != walk[1]:
                raise ValueError(f'Moss Knight {name} box bottom differs from the walk frame\'s')
    if walk != [_q16((WALK_BOX[0] - WALK_BOX[2]) * SPRITE_SCALE), _q16((WALK_BOX[1] - WALK_BOX[3]) * SPRITE_SCALE),
                _q16((WALK_BOX[0] + WALK_BOX[2]) * SPRITE_SCALE), _q16((WALK_BOX[1] + WALK_BOX[3]) * SPRITE_SCALE)]:
        raise ValueError('Moss Knight walk box changed')
    return sprites, clips, boxes


def _rust(sprite_rows, clip_rows, sequence, sprite_boxes, geometry):
    box = lambda v: '[' + ', '.join(str(x) for x in v) + ']'
    lines = ['// Generated by host/moss_knight.py from the installed source; do not edit.',
             '// The Moss Knight\'s bank (shared/hk-sim/src/moss_knight.rs clip order) and its child geometry.',
             '/// Per sprite: first part (frames after the anchor clip\'s first), parts, streamed.',
             f'pub static MK_ART_SPRITES: [(u16, u8, bool); {len(sprite_rows)}] = [']
    lines += [f'    ({a}, {b}, {str(bool(c)).lower()}),' for a, b, c in sprite_rows]
    lines += ['];', '/// Per art clip: first sequence entry, frames, fps (Q16), wrap, loop start.',
              f'pub static MK_ART_CLIPS: [(u16, u8, u32, u8, u8); {len(clip_rows)}] = [']
    lines += [f'    ({a}, {b}, {c}, {d}, {e}), // {n}' for a, b, c, d, e, n in clip_rows]
    lines += ['];', f'pub static MK_ART_SEQUENCE: [u16; {len(sequence)}] = [' + ', '.join(map(str, sequence)) + '];',
              '/// Per sprite, the box tk2d writes into the body collider (facing left, Q16), or zeros for',
              '/// a sprite that leaves the last one in place.',
              f'pub static MK_SPRITE_BOX: [[i32; 4]; {len(sprite_boxes)}] = [']
    lines += ['    ' + (box(b) if b is not None else '[0, 0, 0, 0]') + ',' for b in sprite_boxes]
    lines += ['];']
    for name, value in geometry.items():
        if isinstance(value[0], list):
            lines.append(f'pub static {name}: [[i32; 2]; {len(value)}] = [' + ', '.join(box(p) for p in value) + '];')
        else:
            lines.append(f'pub static {name}: [i32; 4] = {box(value)};')
    return '\n'.join(lines) + '\n'


_BANKS = {}


def cook_scene_bank(s, sc, knights, rows, atlas, frames, clips):
    """Append the knight's bank to the scene's actor atlas (as the Gruz Mother's is) and return the
    report and a writer for data/moss_knight_art.rs once the clip base is known. Every scene that
    carries the bank must cut it into the same parts in the same order (one table serves all)."""
    from false_knight_art import append_bank, plan, scenery_rects
    import struct
    actor = knights[0]
    sprites, art_clips, boxes = _source_art(s, sc, actor)
    sprite_boxes = [boxes[k] for k in dict.fromkeys(k for name in BANK_CLIPS for k in art_clips[name]['keys'])]
    base = [(ROOT / 'data/regions' / f'region-{r["chunk_id"]:03}' / 'room.hk').read_bytes() for r in rows]
    quantized, cut, decisions, totals = plan(sprites, art_clips, {}, scenery_rects(base), atlas._quantize,
                                             priority=BANK_CLIPS, page_limit=PAGE_LIMIT, stream_limit=STREAM_LIMIT,
                                             label='Moss Knight')
    anchor, sprite_rows, clip_rows, sequence, _ = append_bank(
        atlas, frames, clips, sprites, art_clips, {}, quantized, cut, names=BANK_CLIPS, anchor_name='Moss Knight parts')
    # The anchor rides each knight's `turn_clip` (remap_actor_clips adds the scene's clip base), so
    # the runtime finds the bank of whichever scene it stands in without a per-scene table.
    for a in knights:
        a['turn_clip'] = anchor
    control = actor['movement_control']
    geometry = {'MK_' + k.upper().replace(' ', '_'): v for k, v in control['ranges_q16'].items()}
    geometry.update({'MK_' + k.upper().replace(' ', '_'): v for k, v in control['polygons_q16'].items()})
    geometry['MK_WAKE_RANGE'] = WAKE_RANGE
    geometry['MK_WAKE_TRIGGER'] = WAKE_TRIGGER
    geometry['MK_LOCK_TRIGGER'] = LOCK_TRIGGER
    geometry['MK_LAKE_RANGE'] = LAKE_RANGE
    scene_id = rows[0]['scene_id']
    report = {'decisions': decisions, **totals, 'scene': scene_id, 'code_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}

    def write(clip_base):
        # Every scene's bank is cut alike (all parts static, the same sprites in the same order),
        # so the one table serves each; a scene whose cut differs is refused here.
        tables = (sprite_rows, clip_rows, sequence, sprite_boxes, geometry)
        previous = _BANKS.setdefault('tables', tables)
        if json.dumps(previous, default=str) != json.dumps(tables, default=str):
            raise ValueError('Moss Knight banks of two scenes cut differently; one table cannot serve both')
        path = ROOT / 'data/moss_knight_art.rs'
        text = _rust(*tables)
        if not path.is_file() or path.read_text() != text:
            path.write_text(text)
        report['anchor_clip'] = anchor + clip_base
        out = ROOT / '.hkpsx/moss-knight'
        out.mkdir(parents=True, exist_ok=True)
        (out / f'art-{scene_id}.json').write_text(json.dumps(report, indent=2, default=str) + '\n')
    return report, write
