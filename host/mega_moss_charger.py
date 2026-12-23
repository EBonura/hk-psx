"""Recognize Fungus1_29's Massive Moss Charger (`Mega Moss Charger`) and cook its art bank.

The controller is shared/hk-sim/src/mega_moss_charger.rs and the guest side
game/src/enemies/mega_moss_charger.rs (the `moss_charger` code module, which Fungus1_29 carries for it).
One placement in the game (level156); its `Mossy Control` is its own 35-state FSM (not the small
charger's), pinned here by digest, and the numbers the controller carries as constants are asserted
against it and against the placement's children (`Attack Range`, `Wake Range`, `Terrain Checker` and the
four damage polygons).

There is no arena: no battle gate, no `Battle Scene`. The room's own walls end the charges. The reward
is the HealthManager's Geo (50 small, 30 medium, 4 large, flung) and the journal entry
(`MegaMossCharger`); `Corpse Mega Moss Charger`'s `Save` sets `megaMossChargerDefeated`, which the
boss's `DeactivateIfPlayerdataTrue` reads on every later load.

`Corpse Mega Moss Charger` (sharedassets156:26) falls, lies, bleeds and blows; its four `Moss Charger
Nibbler`s are the small charger's `Mossy Control` from `Burst` on, without its HealthManager. Their FSMs are
pinned by digest and their numbers asserted too (`_corpse`).

The art is a boss bank (docs/BOSS-ART.md, the Vengefly King's path): the eleven clips `Mossy Control`
plays, the corpse's two and the Nibblers' four, cut into parts that live in the scene's texture pages, streamed past them.
"""
import hashlib
import json
import math
from pathlib import Path

from actors import _component_records
from false_knight import fsm_digest
from runner import ASSEMBLIES, _one

ROOT = Path(__file__).resolve().parents[1]
NAME = 'Mega Moss Charger'
CONTROL_FSM = 'Mossy Control'
CONTROL_SHA256 = '8714031b135ab6a287129453edce91e4e38188359ebc619575a052adb057e05e'
COMPONENTS = sorted([
    'AudioSource', 'BoxCollider2D', 'DamageHero', 'DeactivateIfPlayerdataTrue', 'EnemyDeathEffects',
    'EnemyDreamnailReaction', 'ExtraDamageable', 'HealthManager', 'InfectedEnemyEffects', 'MeshFilter',
    'MeshRenderer', 'PlayMakerFSM', 'PlayMakerFixedUpdate', 'PolygonCollider2D', 'Recoil', 'Rigidbody2D',
    'SpriteFlash', 'Transform', 'tk2dSprite', 'tk2dSpriteAnimator'])
DEFEATED = 'megaMossChargerDefeated'
ENCOUNTERED = 'megaMossChargerEncountered'
# Bank clips in `mega_moss_charger::Clip` order: (name, frames, fps, wrapMode, loopStart).
CLIPS = (('Sleep', 1, 30, 0, 0), ('Shake', 4, 15, 0, 0), ('Roar', 4, 12, 1, 1), ('Appear', 6, 15, 2, 0),
         ('Charge', 4, 15, 0, 0), ('Disappear 1', 2, 12, 2, 0), ('Disappear 2', 4, 12, 2, 0),
         ('Disappear 3', 2, 12, 2, 0), ('Disappear 4', 4, 12, 2, 0), ('Leap Antic', 2, 15, 2, 0),
         ('Leap', 4, 15, 2, 0), ('Death Fall', 1, 30, 0, 0), ('Death', 3, 15, 0, 0))
# The Nibblers', from their own library.
NIBBLER_CLIPS = (('Stun', 3, 12, 0, 0), ('Get Up', 4, 18, 2, 0), ('TurnRun', 6, 12, 1, 2), ('Escape', 14, 12, 2, 0))
CORPSE_SHA256 = '2a425208a76c4e08cc185c54ffc9dc2a846994c87a6e8b6a131b229681672e8f'
NIBBLER_SHA256 = 'bde3a6d3e029973b974599dcf939db67c38e6410ace83c3a42155035597352dd'
# hk_sim::mega_moss_charger's CORPSE_BOX and NIBBLERS.
CORPSE_BOX = [-248324, -245854, 314057, -19086]
NIBBLERS = [[-100270, -29491], [-47186, 43254], [171704, 43254], [93716, -24904]]
BANK_CLIPS = tuple(c[0] for c in CLIPS + NIBBLER_CLIPS)
# hk_sim::mega_moss_charger constants, Q16, asserted against the placement's children.
ATTACK_RANGE = [-1394606, -250573, 1394606, -160024]
WAKE_RANGE = [-426639, -288686, 426639, 131938]
TERRAIN_CHECKER = [279998, -148111, 460718, -82575]
PIECES = {'Charge Hit': [-279973, -217254, 254312, 64142], 'Crouch Hit': [-286868, -218601, 281341, -64866],
          'Burrow Hit': [-154721, -219948, 230163, 29684], 'Leap Hit': [-291089, -223243, 273803, 106557]}
# Values the controller carries, by (state, action, nth enabled): {field: value}. The digest pins
# every byte; this says which numbers the constants are.
ACTIONS = {
    ('Start Pause', 'Wait', 0): {'time': .1},
    ('Shake', 'Wait', 0): {'time': 3.},
    ('Roar', 'Wait', 0): {'time': 2.},
    ('Emerge Pause', 'WaitRandom', 0): {'timeMin': .5, 'timeMax': 1.},
    ('Emerge Right', 'RandomFloat', 0): {'min': 14., 'max': 14.},
    ('Emerge Left', 'RandomFloat', 0): {'min': 14., 'max': 14.},
    ('Emerge', 'FloatMultiply', 0): {'multiplyBy': .25},
    ('Submerge 1', 'Decelerate', 0): {'deceleration': .7},
    ('Submerge 2', 'Decelerate', 0): {'deceleration': .7},
    ('Submerge 3', 'Decelerate', 0): {'deceleration': .7},
    ('Submerge 4', 'Decelerate', 0): {'deceleration': .7},
    ('Submerge CD', 'Wait', 0): {'time': .75},
    ('Hit Right', 'Wait', 0): {'time': .25},
    ('Hit Right', 'SetVelocity2d', 0): {'x': 10.},
    ('Hit Left', 'SetVelocity2d', 0): {'x': -10.},
    ('Leap Launch', 'FloatMultiply', 0): {'multiplyBy': 1.2000000476837158},
    ('Leap Launch', 'SetVelocity2d', 0): {'y': 30.},
    ('Leap Launch', 'SetGravity2dScale', 0): {'gravityScale': 1.25},
    ('Leap Start', 'Translate', 0): {'y': .1},
    ('Init', 'FloatOperator', 2): {'float2': 3.},
    ('Init', 'FloatOperator', 3): {'float2': 3.},
}
CHARGE_SPEED = 18.
PAGE_LIMIT = 18
STREAM_LIMIT = 180 * 1024


def _near(a, b, tolerance=1e-5):
    return abs(float(a) - float(b)) <= tolerance


def _q16(value):
    return round(value * 65536)


def _pins(fsm):
    from focus import action_fields
    states = {s['name']: s for s in fsm['states']}
    for (name, action, nth), expected in ACTIONS.items():
        data = states[name]['actionData']
        found = [i for i, n in enumerate(data['actionNames']) if n.rsplit('.', 1)[-1] == action and data['actionEnabled'][i]]
        if len(found) <= nth:
            raise ValueError(f'Massive Moss Charger {name} no longer carries {action} #{nth}')
        fields = action_fields(data, found[nth])
        for key, want in expected.items():
            value = fields.get(key)
            value = value.get('value') if isinstance(value, dict) and not value.get('useVariable') else None
            if value is None or not _near(value, want):
                raise ValueError(f'unsupported Massive Moss Charger parameter: {name}/{action}.{key}')
    floats = {v['name']: v['value'] for v in fsm['variables']['floatVariables']}
    if not _near(floats.get('Charge Speed', 0), CHARGE_SPEED):
        raise ValueError('unsupported Massive Moss Charger Charge Speed')


def _children(sc, gid):
    out = {}
    for child in sc.transforms[sc.go_transform[gid]]['m_Children']:
        tid = child['m_PathID']
        kid = sc.transforms[tid]['m_GameObject']['m_PathID']
        out[sc.gos[kid]['m_Name']] = (kid, tid)
    return out


def _local_box(sc, children, name):
    """A child's one BoxCollider2D relative to the boss (unscaled, unrotated children)."""
    gid, tid = children[name]
    t = sc.transforms[tid]
    if t['m_LocalScale']['x'] != 1 or t['m_LocalScale']['y'] != 1 or any(abs(t['m_LocalRotation'][a]) > 1e-6 for a in 'xyz'):
        raise ValueError('scaled or rotated Massive Moss Charger child ' + name)
    boxes = [d for _, k, d in _component_records(sc, gid) if k == 'BoxCollider2D']
    if len(boxes) != 1 or not boxes[0]['m_IsTrigger'] or not boxes[0]['m_Enabled']:
        raise ValueError('unsupported Massive Moss Charger ' + name + ' box')
    b, p = boxes[0], t['m_LocalPosition']
    cx, cy = p['x'] + b['m_Offset']['x'], p['y'] + b['m_Offset']['y']
    hw, hh = b['m_Size']['x'] / 2, b['m_Size']['y'] / 2
    return [_q16(cx - hw), _q16(cy - hh), _q16(cx + hw), _q16(cy + hh)]


def _pieces(sc, children):
    for name, want in PIECES.items():
        gid, tid = children[name]
        p = sc.transforms[tid]['m_LocalPosition']
        records = _component_records(sc, gid)
        polys = [d for _, k, d in records if k == 'PolygonCollider2D']
        damage = [d for _, k, d in records if k == 'DamageHero']
        if len(polys) != 1 or polys[0]['m_IsTrigger'] or len(damage) != 1 or damage[0]['damageDealt'] != 1:
            raise ValueError('unsupported Massive Moss Charger ' + name)
        pts = [(q['x'] + p['x'], q['y'] + p['y']) for path in polys[0]['m_Points']['m_Paths'] for q in path]
        got = [_q16(min(x for x, _ in pts)), _q16(min(y for _, y in pts)), _q16(max(x for x, _ in pts)), _q16(max(y for _, y in pts))]
        if got != want:
            raise ValueError(f'Massive Moss Charger {name} bounds {got} are not the admitted {want}')
        if sc.gos[gid]['m_IsActive']:
            raise ValueError(f'Massive Moss Charger {name} starts active')


def _corpse(source, file, death):
    """The corpse prefab: `EnemyDeathEffects`' launch, its body, its FSM and its Nibblers. Returns the Nibblers' library."""
    if death['corpseFlingSpeed'] != 0 or not death['corpseFacesRight'] or death['rotateCorpse'] or death['isCorpseRecyclable'] \
            or death['corpseSpawnPoint'] != {'x': 0., 'y': .5, 'z': 0.}:
        raise ValueError('unsupported Massive Moss Charger corpse launch')
    corpse = source.ref(file, death['corpsePrefab'])
    home = corpse.assets_file

    def parts(obj):
        found = {}
        for ref in source.read(obj)['m_Component']:
            component = source.ref(home, ref['component'])
            found[source.typename(component)] = source.read(component)
        return found
    body = parts(corpse)
    if fsm_digest(body['PlayMakerFSM']['fsm']) != CORPSE_SHA256 or not _near(body['Rigidbody2D']['m_GravityScale'], 1):
        raise ValueError('unsupported Corpse Mega Moss Charger')
    box = body['BoxCollider2D']
    x, y, w, h = box['m_Offset']['x'], box['m_Offset']['y'], box['m_Size']['x'] / 2, box['m_Size']['y'] / 2
    if [_q16(x - w), _q16(y - h), _q16(x + w), _q16(y + h)] != CORPSE_BOX:
        raise ValueError('unsupported Corpse Mega Moss Charger box')
    group = None
    for child in body['Transform']['m_Children']:
        t = source.read(source.ref(home, child))
        if source.read(source.ref(home, t['m_GameObject']))['m_Name'] == 'Nibblers':
            group = t
    at, library = [], None
    for child in group['m_Children']:
        t = source.read(source.ref(home, child))
        nibbler = parts(source.ref(home, t['m_GameObject']))
        p, q = group['m_LocalPosition'], t['m_LocalPosition']
        at.append([_q16(p['x'] + q['x']), _q16(p['y'] + q['y'])])
        if fsm_digest(nibbler['PlayMakerFSM']['fsm']) != NIBBLER_SHA256 or not _near(nibbler['ObjectBounce']['bounceFactor'], .5) \
                or 'HealthManager' in nibbler or 'DamageHero' in nibbler:
            raise ValueError('unsupported Moss Charger Nibbler')
        library = source.ref(home, nibbler['tk2dSpriteAnimator']['library'])
    if at != NIBBLERS:
        raise ValueError(f'the Nibblers stand at {at}, not the admitted {NIBBLERS}')
    return library


def recognize(sc, actor):
    source = sc.source
    for name, expected in ASSEMBLIES.items():
        if hashlib.sha256((source.directory / 'Managed' / name).read_bytes()).hexdigest() != expected:
            raise ValueError('Massive Moss Charger methods require a fresh source audit: ' + name)
    gid = actor['game_object']
    records = _component_records(sc, gid)
    if sorted(k for _, k, _ in records) != COMPONENTS:
        raise ValueError('unsupported Massive Moss Charger component set')
    fsms = [d for _, k, d in records if k == 'PlayMakerFSM']
    if len(fsms) != 1 or fsms[0]['fsm']['name'] != CONTROL_FSM or not fsms[0]['m_Enabled'] \
            or fsm_digest(fsms[0]['fsm']) != CONTROL_SHA256:
        raise ValueError('Massive Moss Charger FSM changed')
    _pins(fsms[0]['fsm'])
    health = actor['health_manager']
    if health['hp'] != 100 or health['invincible'] or health['invincibleFromDirection'] or health['hasSpecialDeath'] \
            or health['damageOverride']:
        raise ValueError('unsupported Massive Moss Charger HealthManager')
    # `SetCollider` takes `GetComponent<Collider2D>`: the first collider is the body polygon.
    colliders = [k for _, k, _ in records if k in ('PolygonCollider2D', 'BoxCollider2D')]
    if colliders[0] != 'PolygonCollider2D':
        raise ValueError('Massive Moss Charger SetCollider would switch another collider')
    _, poly = _one(records, 'PolygonCollider2D')
    pts = [(q['x'], q['y']) for path in poly['m_Points']['m_Paths'] for q in path]
    body = [_q16(min(x for x, _ in pts)), _q16(min(y for _, y in pts)), _q16(max(x for x, _ in pts)), _q16(max(y for _, y in pts))]
    if body != PIECES['Charge Hit'] or poly['m_Enabled'] or poly['m_IsTrigger']:
        raise ValueError('unsupported Massive Moss Charger body polygon')
    _, rigid = _one(records, 'Rigidbody2D')
    if rigid['m_BodyType'] != 0 or rigid['m_GravityScale'] != 0:
        raise ValueError('unsupported Massive Moss Charger rigid body')
    _, recoil = _one(records, 'Recoil')
    if recoil['recoilSpeedBase'] != 0 or recoil['freezeInPlace']:
        raise ValueError('unsupported Massive Moss Charger recoil')
    _, gate = _one(records, 'DeactivateIfPlayerdataTrue')
    if gate['boolName'] != DEFEATED:
        raise ValueError('unsupported Massive Moss Charger load gate')
    _, death = _one(records, 'EnemyDeathEffects')
    if death['playerDataName'] != 'MegaMossCharger':
        raise ValueError('unsupported Massive Moss Charger death')
    _corpse(sc.source, sc.file, death)
    matrix = sc.world(sc.go_transform[gid])
    if matrix[0][0] != 1 or matrix[1][1] != 1 or matrix[0][1] or matrix[1][0]:
        raise ValueError('unsupported Massive Moss Charger transform')
    children = _children(sc, gid)
    for name, want in (('Attack Range', ATTACK_RANGE), ('Wake Range', WAKE_RANGE), ('Terrain Checker', TERRAIN_CHECKER)):
        if name not in children:
            raise ValueError('Massive Moss Charger is missing ' + name)
        got = _local_box(sc, children, name)
        if got != want:
            raise ValueError(f'Massive Moss Charger {name} {got} is not the admitted {want}')
    _pieces(sc, children)
    return {
        'kind': 'MegaMossCharger', 'guest_enabled': True, 'fsm_sha256': CONTROL_SHA256,
        'initial_direction': 1, 'invincible': False, 'contact_damage': 1, 'no_corpse': True,
        # Its root body polygon loads disabled and the controller hands the guest its pieces' boxes (Mossy Control
        # switches them per state), so the spec's own box is the empty one at the origin.
        'no_body_collider': True,
        # The stand-in clip the common spec slots hold; the bank draws it.
        'art_bindings': {'walk': 'Sleep', 'turn': 'Sleep'},
        'limitations': [
            'The Slam Effect is not presented and the boss music is not played.',
            '`Terrain Checker` is three rays across its box rather than a trigger overlap; the body\'s contacts are'
            ' the collider pieces\' union box.',
            'A landing ends on the floor contact as well as at the start height (`In Air`).',
            'Random draws (WaitRandom, Left or Right?, Attack Choice) are a per-actor deterministic sample.'],
    }


def _source_art(s, sc, actor):
    from cook import FOCAL, CAM_Z, MAX_TEXTURE_AXIS, tk_sprite
    textures, collections, sprites, clips = {}, {}, {}, {}
    project = FOCAL / -CAM_Z
    lib_o = s.ref(sc.file, actor['tk2dSpriteAnimator']['library'])
    _, death = _one(_component_records(sc, actor['game_object']), 'EnemyDeathEffects')
    small_o = _corpse(s, sc.file, death)
    rows = [(o, {c['name']: c for c in s.read(o)['clips'] if c['name']}, clips) for o, clips in ((lib_o, CLIPS), (small_o, NIBBLER_CLIPS))]
    for lib_o, by_name, (name, frames, fps, wrap, loop) in ((o, named, row) for o, named, clips in rows for row in clips):
        clip = by_name.get(name)
        # `Escape`'s trigger frame is hk_sim::moss_charger::ESCAPE_TRIGGER_TICKS.
        if clip is None or (len(clip['frames']), clip['fps'], clip['wrapMode'], clip.get('loopStart', 0) if wrap == 1 else 0) \
                != (frames, fps, wrap, loop) or [i for i, f in enumerate(clip['frames']) if f.get('triggerEvent')] != ([5] if name == 'Escape' else []):
            raise ValueError('unsupported Massive Moss Charger animation: ' + name)
        keys = []
        for frame in clip['frames']:
            co = s.ref(lib_o.assets_file, frame['spriteCollection'])
            sid = s.sid(co)
            if sid not in collections:
                collections[sid] = s.read(co)
            key = (sid, frame['spriteId'])
            if key not in sprites:
                image, box = tk_sprite(s, co.assets_file, collections[sid], frame['spriteId'], textures)
                w, h = math.ceil((box[2] - box[0]) * project), math.ceil((box[3] - box[1]) * project)
                if w > MAX_TEXTURE_AXIS or h > MAX_TEXTURE_AXIS:
                    raise ValueError(f'Massive Moss Charger frame {key} {w}x{h} exceeds the texture axis')
                sprites[key] = (image, box, max(1, w), max(1, h))
            keys.append(key)
        clips[name] = {'record': clip, 'keys': keys}
    return sprites, clips


def _rust(sprite_rows, clip_rows, sequence):
    lines = ['// Generated by host/mega_moss_charger.py from the installed source; do not edit.',
             "// The Massive Moss Charger's bank (shared/hk-sim/src/mega_moss_charger.rs clip order).",
             "/// Per sprite: first part (frames after the anchor clip's first), parts, streamed.",
             f'pub static MEGA_ART_SPRITES: [(u16, u8, bool); {len(sprite_rows)}] = [']
    lines += [f'    ({a}, {b}, {str(bool(c)).lower()}),' for a, b, c in sprite_rows]
    lines += ['];', '/// Per art clip: first sequence entry, frames, fps (Q16), wrap, loop start.',
              f'pub static MEGA_ART_CLIPS: [(u16, u8, u32, u8, u8); {len(clip_rows)}] = [']
    lines += [f'    ({a}, {b}, {c}, {d}, {e}), // {n}' for a, b, c, d, e, n in clip_rows]
    lines += ['];', f'pub static MEGA_ART_SEQUENCE: [u16; {len(sequence)}] = [' + ', '.join(map(str, sequence)) + '];']
    return '\n'.join(lines) + '\n'


def cook_scene_bank(s, sc, boss, rows, atlas, frames, clips):
    """Append the boss's bank to the scene's actor atlas (as the Vengefly King's is) and return the report
    and a writer for data/mega_moss_charger_art.rs once the clip base is known."""
    from false_knight_art import append_bank, plan, scenery_rects
    sprites, art_clips = _source_art(s, sc, boss)
    base = [(ROOT / 'data/regions' / f'region-{r["chunk_id"]:03}' / 'room.hk').read_bytes() for r in rows]
    quantized, cut, decisions, totals = plan(sprites, art_clips, {}, scenery_rects(base), atlas._quantize,
                                             priority=BANK_CLIPS, page_limit=PAGE_LIMIT, stream_limit=STREAM_LIMIT,
                                             label='Massive Moss Charger')
    anchor, sprite_rows, clip_rows, sequence, _ = append_bank(
        atlas, frames, clips, sprites, art_clips, {}, quantized, cut, names=BANK_CLIPS,
        anchor_name='Massive Moss Charger parts')
    boss['turn_clip'] = anchor
    scene_id = rows[0]['scene_id']
    report = {'decisions': decisions, **totals, 'scene': scene_id,
              'code_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}

    def write(clip_base):
        path = ROOT / 'data/mega_moss_charger_art.rs'
        text = _rust(sprite_rows, clip_rows, sequence)
        if not path.is_file() or path.read_text() != text:
            path.write_text(text)
        report['anchor_clip'] = anchor + clip_base
        out = ROOT / '.hkpsx/mega-moss-charger'
        out.mkdir(parents=True, exist_ok=True)
        (out / f'art-{scene_id}.json').write_text(json.dumps(report, indent=2, default=str) + '\n')
    return report, write
