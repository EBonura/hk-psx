"""Recognize Fungus1_20_v02's Vengefly King (`Giant Buzzer`), seat its summons and cook its art bank.

The controller is shared/hk-sim/src/vengefly_king.rs and the guest side game/src/enemies/vengefly_king.rs.
This is the Zote rescue: the King hangs asleep with Zote in its jaws until something hits it, so the fight
is optional and off the route. Its three FSMs are pinned by digest: `Big Buzzer` (the fight),
`Encounter Control` (a rescue already made destroys it) and `FSM` (`zoteDead`, never true here).

Each `Buzzer Summon` the fight creates is an EnemySpawner that, three times in four, releases a `Buzzer`
there a second later. There are at most ten summons of two spawners, so twenty `Buzzer`s are seated with
the scene, parked (no tick, draw or hit) until a release, the way Gruz Mother's reserve flies wait
(host/gruzzer.py). They are the scene's own `Buzzer` (the same prefab, sharedassets32:274, and the same
library), which is what the Vengefly port admits; the spawned prefab's `chaser` differs from the placed
one's only in `Start Alert`, which the guest gives a released fly by startling it at once.

The art is a boss bank (docs/BOSS-ART.md, the Moss Knight's path): the eight clips `Big Buzzer` and the
corpse play, and Zote's rescue and conversation clips, cut into parts that live in the scene's own texture pages.
"""
import copy
import hashlib
import json
import math
from pathlib import Path

from actors import _component_records
from false_knight import fsm_digest
from runner import ASSEMBLIES, _one

ROOT = Path(__file__).resolve().parents[1]
NAME = 'Giant Buzzer'
FSM_SHA256 = {
    'Big Buzzer': 'e96240d5dabdf46754181fa00688c628986cfe19888c9d27578e66ddee1e9b5a',
    'Encounter Control': '9b4ae71b0e24a0ed78fa879f126d05d8242b3463f5d97b283d87817c4c3658a4',
    'FSM': '80f90e4e80d7facecbbb9bd564eda27cb706d11a03c9f0ea690c48d36ae1c017',
}
ZOTE_SHA256 = '110d0b65a6402f04'
CORPSE_SHA256 = '43c99981b36ac8d7'
# Bank clips in `vengefly_king::Clip` order: (name, frames, fps, wrapMode, loopStart); Zote's last.
CLIPS = (('Idle', 5, 10, 0, 0), ('Fly', 5, 12, 0, 0), ('Startle', 6, 12, 2, 0), ('Roar', 15, 12, 2, 0),
         ('Turn Fly', 8, 12, 1, 3), ('Swoop Antic', 4, 10, 2, 0), ('Swoop', 11, 10, 0, 0), ('Death', 8, 12, 0, 0))
ZOTE_CLIPS = (('Land', 6, 12, 2, 0), ('Stand', 7, 12, 2, 0), ('Idle', 5, 12, 0, 0),
              ('Talk L', 14, 12, 1, 9), ('Talk R', 14, 12, 1, 9),
              ('Look Left', 6, 12, 1, 1), ('Look Right', 6, 12, 1, 1))
BANK_CLIPS = tuple(c[0] for c in CLIPS) + tuple('Zote ' + c[0] for c in ZOTE_CLIPS)
# Scene objects `Big Buzzer` reads, world units (vengefly_king.rs reads them from data/vengefly_king_art.rs).
MARKERS = ('Marker R1', 'Marker R2')
RANGE = 'Buzzer Range'
# The numbers vengefly_king.rs carries as constants, asserted against the FSM here.
STATE_VALUES = {
    ('Intro Fly', 'ChaseObject'): {'speedMax': 6., 'acceleration': .3},
    ('Intro Fly', 'Wait'): {'time': 2.},
    ('Intro Roar Antic', 'Wait'): {'time': .332},
    ('Idle', 'DistanceFly'): {'distance': 13., 'speedMax': 6., 'targetsHeight': True, 'height': 5.},
    ('Idle', 'RandomFloat'): {'min': .15, 'max': .22},
    ('Idle', 'WaitRandom'): {'timeMin': 3., 'timeMax': 4.},
    ('Lurk', 'ChaseObject'): {'speedMax': 6.},
    ('Swoop L', 'SetVelocity2d'): {'x': -20.},
    ('Swoop R', 'SetVelocity2d'): {'x': 20.},
    ('Swoop L', 'Wait'): {'time': .8},
    ('Summon Antic', 'Wait'): {'time': .332},
    ('Roar Left', 'Wait'): {'time': .5},
    ('Roar Right', 'Wait'): {'time': .5},
}
FLOATS = {'Swoop Height': 14.3}
INTS = {'Summons': 10}
# `Summon`'s two creations; vengefly_king.rs's SUMMON_AT.
SUMMON_AT = ((55., 25.), (38., 25.))
# Twenty `Buzzer`s: two spawners a summon, ten summons a fight.
RESERVES = 20
# Synthetic placement ids for the reserves: above every object id of the scene file (checked) and below
# scene.ADDITIVE_ID_BASE, where merged additive objects start.
RESERVE_ID_BASE = 90_000
PAGE_LIMIT = 18
STREAM_LIMIT = 0


def _near(a, b, tolerance=1e-4):
    return abs(float(a) - float(b)) <= tolerance


def _q16(value):
    return round(value * 65536)


def _value(field):
    if isinstance(field, dict):
        if 'value' in field and not field.get('useVariable'):
            return field['value']
        return field.get('name')
    return field


def _fsms(records):
    return {d['fsm']['name']: d for _, t, d in records if t == 'PlayMakerFSM'}


def _check_fsm(fsm):
    from focus import action_fields
    states = {s['name']: s for s in fsm['states']}
    for (state, action), want in STATE_VALUES.items():
        data = states[state]['actionData']
        names = [n.rsplit('.', 1)[-1] for n in data['actionNames']]
        if action not in names:
            raise ValueError(f'Vengefly King {state} lacks {action}')
        fields = action_fields(data, names.index(action))
        for key, value in want.items():
            got = _value(fields[key])
            if (isinstance(value, float) and not _near(got, value)) or (not isinstance(value, float) and got != value):
                raise ValueError(f'Vengefly King {state}.{action}.{key} is {got}, not {value}')
    variables = fsm['variables']
    floats = {v['name']: v['value'] for v in variables.get('floatVariables', [])}
    ints = {v['name']: v['value'] for v in variables.get('intVariables', [])}
    if any(not _near(floats.get(k), v) for k, v in FLOATS.items()) or any(ints.get(k) != v for k, v in INTS.items()):
        raise ValueError('Vengefly King FSM variables changed')


def _world_box(sc, gid):
    records = _component_records(sc, gid)
    boxes = [d for _, t, d in records if t == 'BoxCollider2D']
    if len(boxes) != 1:
        raise ValueError('Vengefly King needs one box on ' + sc.gos[gid]['m_Name'])
    b = boxes[0]
    m = sc.world(sc.go_transform[gid])
    if abs(m[0][1]) > 1e-6 or abs(m[1][0]) > 1e-6 or m[0][0] <= 0 or m[1][1] <= 0:
        raise ValueError('rotated or mirrored ' + sc.gos[gid]['m_Name'])
    cx, cy = m[0][3] + m[0][0] * b['m_Offset']['x'], m[1][3] + m[1][1] * b['m_Offset']['y']
    hx, hy = m[0][0] * b['m_Size']['x'] / 2, m[1][1] * b['m_Size']['y'] / 2
    return [_q16(cx - hx), _q16(cy - hy), _q16(cx + hx), _q16(cy + hy)]


def _named(sc, name):
    found = [g for g, go in sc.gos.items() if go['m_Name'] == name]
    if len(found) != 1:
        raise ValueError(f'Vengefly King needs one {name}, has {len(found)}')
    return found[0]


def _prefab(s, file, ref, name):
    o = s.ref(file, ref)
    go = s.read(o)
    if go['m_Name'] != name:
        raise ValueError(f'Vengefly King prefab is {go["m_Name"]}, not {name}')
    parts = {}
    for c in go['m_Component']:
        co = s.ref(o.assets_file, c['component'])
        parts.setdefault(s.typename(co), []).append((co, s.read(co)))
    return o, parts


def _zote(s, sc, fsm):
    """`Unfurl`'s `Zote Buzzer Encounter`: gravity 1, its box, and its `Land` clip."""
    data = {st['name']: st for st in fsm['states']}['Unfurl']['actionData']
    refs = [p['value'] for p in data['fsmGameObjectParams'] if not p['useVariable'] and p['value']['m_PathID']]
    if len(refs) != 1:
        raise ValueError('Vengefly King Unfurl creates more than Zote')
    o, parts = _prefab(s, sc.file, refs[0], 'Zote Buzzer Encounter')
    body = parts['Rigidbody2D'][0][1]
    box = parts['BoxCollider2D'][0][1]
    sprite = parts['tk2dSprite'][0][1]
    control = [d for _, d in parts['PlayMakerFSM'] if d['fsm']['name'] == 'Zote Buzzer Control']
    if body['m_BodyType'] != 0 or not _near(body['m_GravityScale'], 1) or box['m_IsTrigger'] or len(control) != 1 \
            or fsm_digest(control[0]['fsm'])[:16] != ZOTE_SHA256 or sprite['_scale'] != {'x': 1., 'y': 1., 'z': 1.}:
        raise ValueError('unsupported Zote Buzzer Encounter')
    idle = next(st for st in control[0]['fsm']['states'] if st['name'] == 'Idle')
    created = [s.sid(s.ref(o.assets_file, p['value'])) for p in idle['actionData']['fsmGameObjectParams']
               if not p['useVariable'] and p['value']['m_PathID']]
    if created != ['sharedassets148.assets:35']:
        raise ValueError('Zote Idle no longer creates the conversation prefab')
    off, size = box['m_Offset'], box['m_Size']
    local = [_q16(off['x'] - size['x'] / 2), _q16(off['y'] - size['y'] / 2),
             _q16(off['x'] + size['x'] / 2), _q16(off['y'] + size['y'] / 2)]
    animator_o, animator = parts['tk2dSpriteAnimator'][0]
    library = s.ref(animator_o.assets_file, animator['library'])
    if s.sid(library) != 'sharedassets7.assets:659':
        raise ValueError('Zote landing and conversation no longer share a library')
    return o, local, library


def _corpse(s, sc, death):
    """`Corpse Giant Buzzer`: no Rigidbody2D (it hangs where the King died), the same library."""
    o, parts = _prefab(s, sc.file, death['corpsePrefab'], 'Corpse Giant Buzzer')
    control = [d for _, d in parts.get('PlayMakerFSM', []) if d['fsm']['name'] == 'corpse']
    if 'Rigidbody2D' in parts or len(control) != 1 or fsm_digest(control[0]['fsm'])[:16] != CORPSE_SHA256:
        raise ValueError('unsupported Corpse Giant Buzzer')


def recognize(sc, actor):
    """The Zote rescue's King: hangs until hit, flies, swoops and summons."""
    source = sc.source
    for name, expected in ASSEMBLIES.items():
        if hashlib.sha256((source.directory / 'Managed' / name).read_bytes()).hexdigest() != expected:
            raise ValueError('Vengefly King methods require a fresh source audit: ' + name)
    gid = actor['game_object']
    records = _component_records(sc, gid)
    fsms = _fsms(records)
    if {k: fsm_digest(v['fsm']) for k, v in fsms.items()} != FSM_SHA256:
        raise ValueError('Vengefly King FSMs changed')
    big = fsms['Big Buzzer']['fsm']
    _check_fsm(big)
    health = actor['health_manager']
    if health['hp'] != 55 or health['smallGeoDrops'] != 40 or health['mediumGeoDrops'] != 5 or health['largeGeoDrops'] \
            or health['invincible'] or health['invincibleFromDirection'] or health['preventInvincibleEffect'] \
            or not _near(health['invulnerableTime'], .25) or health['hasSpecialDeath']:
        raise ValueError('unsupported Vengefly King HealthManager variant')
    _, rigid = _one(records, 'Rigidbody2D')
    if rigid['m_BodyType'] != 0 or rigid['m_GravityScale'] != 0:
        raise ValueError('unsupported Vengefly King rigid body')
    if any(t == 'Recoil' for _, t, _ in records):
        raise ValueError('Vengefly King has a Recoil')
    _, damage = _one(records, 'DamageHero')
    if damage['damageDealt'] != 1 or not damage['m_Enabled']:
        raise ValueError('unsupported Vengefly King contact damage')
    _, death = _one(records, 'EnemyDeathEffects')
    if death['deathBroadcastEvent'] != 'SAVE' or death['playerDataName'] != 'BigBuzzer':
        raise ValueError('unsupported Vengefly King death')
    _corpse(source, sc, death)
    sprite = actor['tk2dSprite']
    if sprite['_color'] != {'r': 1., 'g': 1., 'b': 1., 'a': 1.} or sprite['_scale'] != {'x': 1., 'y': 1., 'z': 1.}:
        raise ValueError('unsupported Vengefly King sprite')
    matrix = sc.world(sc.go_transform[gid])
    if matrix[0][0] != 1 or matrix[1][1] != 1 or matrix[0][1] or matrix[1][0]:
        raise ValueError('unsupported Vengefly King transform')
    markers = []
    for name in MARKERS:
        m = sc.world(sc.go_transform[_named(sc, name)])
        markers.append([_q16(m[0][3]), _q16(m[1][3])])
    zote_o, zote_box, zote_library = _zote(source, sc, big)
    return {
        'kind': 'VengeflyKing', 'guest_enabled': True, 'fsm_sha256': FSM_SHA256,
        'markers_q16': markers, 'range_q16': _world_box(sc, _named(sc, RANGE)), 'zote_box_q16': zote_box,
        'zote_library_source': source.sid(zote_library), 'initial_direction': -1, 'invincible': False, 'contact_damage': 1,
        'no_corpse': True,
        # The stand-in clip the common spec slots hold (`Snap`, which no FSM here plays); the bank draws it.
        'art_bindings': {'walk': 'Snap', 'turn': 'Snap'},
        'limitations': [
            'The art is a boss bank of the eight clips Big Buzzer and its corpse play and Zote\'s rescue; the roar wave,'
            ' blood, the swoop dust and Death Fall are not presented; the corpse\'s Steam and Blow are the scene\'s boss'
            ' effects (host/hk-cook break_effects/fx.rs collect_vengefly_king).',
            'Its sounds (the buzz loop, roars, swoop) are not played.',
            'The hurt box is the box tk2d writes from the frame showing; the body is the serialized box.',
            'A Buzzer Summon\'s descent and fade-in are not drawn: its fly appears where the tween ends, a second'
            ' later, the second spawner of a summon one tick after the first.',
            'Zote speaks at his landing position. The Knight approaches and faces him using the existing hero art,'
            ' without the original Walk and Turn clips.',
            'Random draws (Accel, Chooser, WaitRandom, the spawner roll) are a per-actor deterministic sample.'],
    }


def zote_conversation(source, scene_id):
    """Idle creates a prefab at the landing actor, so both its box and marker are relative to him."""
    from scene import Scene
    from npc_sources import _child, _trigger
    from npcs import _fsms, fsm_variables
    sc = Scene(source, 'sharedassets148.assets')
    gid = _named(sc, 'Zote Buzzer Convo')
    fsms = _fsms(sc, gid)
    control = fsm_variables(fsms['npc_control'][1])
    if not control['Can Talk'] or fsm_digest(fsms['Conversation Control'][1]) != \
            '44784e0de49378756b1b8e30b0c2627a78e08adfe82bf62f4aa75e66808c6552':
        raise ValueError('unsupported Zote Buzzer Convo')
    animator = next(t for kind, t in sc.objects.values() if kind == 'tk2dSpriteAnimator'
                    and t['m_GameObject']['m_PathID'] == gid)
    if source.sid(source.ref(sc.file, animator['library'])) != 'sharedassets7.assets:659':
        raise ValueError('Zote Buzzer Convo no longer shares the landing library')
    return sc, {'scene_id': scene_id, 'game_object': gid, 'name': sc.gos[gid]['m_Name'],
                'source': sc.sid(gid), 'marker': sc.point(_child(sc, gid, 'Prompt Marker'))[:2],
                'bounds': [_q16(v) for v in _trigger(sc, gid)], 'prompt': control['Prompt Name']}


def reserves(sc, king, actors):
    """The twenty parked `Buzzer`s the summons release, made from one of the scene's own Buzzers (the
    same prefab and library) and seated at the King so every view that lists it lists them."""
    buzzers = [a for a in actors if a.get('movement_supported') and a['movement_control']['kind'] == 'Vengefly'
               and a['name'].startswith('Buzzer')]
    if not buzzers:
        raise ValueError('Vengefly King has no Buzzer to seat its summons from')
    from scene import ADDITIVE_ID_BASE
    if max(sc.objects) >= RESERVE_ID_BASE or RESERVE_ID_BASE + RESERVES > ADDITIVE_ID_BASE:
        raise ValueError('Vengefly King reserve ids collide with scene object ids')
    model = buzzers[0]
    x, y = model['position'][:2]
    box = model['colliders'][0]['bounds']
    local = [_q16(box[0] - x), _q16(box[1] - y), _q16(box[2] - x), _q16(box[3] - y)]
    out = []
    for n in range(RESERVES):
        r = copy.deepcopy(model)
        r['spec_source_id'] = RESERVE_ID_BASE + n
        r['source'] = sc.sid(RESERVE_ID_BASE + n)
        r['position'] = list(king['position'])
        r['movement_control']['body_bounds_q16'] = local
        r['reserve'] = True
        r['limitations'] = list(r['limitations']) + [
            'A Vengefly King summon: parked until a Buzzer Summon releases it; chaser\'s Start Alert is a startle.']
        out.append(r)
    return out


def _source_art(s, sc, actor):
    from cook import FOCAL, CAM_Z, MAX_TEXTURE_AXIS, tk_sprite
    textures, collections, sprites, clips, boxes = {}, {}, {}, {}, {}
    project = FOCAL / -CAM_Z
    king_lib = s.ref(sc.file, actor['tk2dSpriteAnimator']['library'])
    big = _fsms(_component_records(sc, actor['game_object']))['Big Buzzer']['fsm']
    _, _, zote_lib = _zote(s, sc, big)
    for clip_name, spec, lib_o in [(c[0], c, king_lib) for c in CLIPS] + [('Zote ' + c[0], c, zote_lib) for c in ZOTE_CLIPS]:
        by_name = {c['name']: c for c in s.read(lib_o)['clips'] if c['name']}
        name, frames, fps, wrap, loop = spec
        clip = by_name.get(name)
        if clip is None or (len(clip['frames']), clip['fps'], clip['wrapMode'], clip.get('loopStart', 0) if wrap == 1 else 0) \
                != (frames, fps, wrap, loop) or any(f.get('triggerEvent') for f in clip['frames']):
            raise ValueError('unsupported Vengefly King animation: ' + clip_name)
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
                    raise ValueError(f'Vengefly King frame {key} {w}x{h} exceeds the texture axis')
                sprites[key] = (image, box, max(1, w), max(1, h))
                d = collections[sid]['spriteDefinitions'][frame['spriteId']]
                if d['colliderType'] == 2 and lib_o is king_lib:
                    (cx, cy), (hx, hy) = [(v['x'], v['y']) for v in d['colliderVertices'][:2]]
                    boxes[key] = [_q16(cx - hx), _q16(cy - hy), _q16(cx + hx), _q16(cy + hy)]
                else:
                    boxes[key] = None
            keys.append(key)
        clips[clip_name] = {'record': clip, 'keys': keys}
    return sprites, clips, boxes


def _rust(sprite_rows, clip_rows, sequence, sprite_boxes, geometry):
    box = lambda v: '[' + ', '.join(str(x) for x in v) + ']'
    lines = ['// Generated by host/vengefly_king.py from the installed source; do not edit.',
             '// The Vengefly King\'s bank (shared/hk-sim/src/vengefly_king.rs clip order) and its scene geometry.',
             '/// Per sprite: first part (frames after the anchor clip\'s first), parts, streamed.',
             f'pub static VK_ART_SPRITES: [(u16, u8, bool); {len(sprite_rows)}] = [']
    lines += [f'    ({a}, {b}, {str(bool(c)).lower()}),' for a, b, c in sprite_rows]
    lines += ['];', '/// Per art clip: first sequence entry, frames, fps (Q16), wrap, loop start.',
              f'pub static VK_ART_CLIPS: [(u16, u8, u32, u8, u8); {len(clip_rows)}] = [']
    lines += [f'    ({a}, {b}, {c}, {d}, {e}), // {n}' for a, b, c, d, e, n in clip_rows]
    lines += ['];', f'pub static VK_ART_SEQUENCE: [u16; {len(sequence)}] = [' + ', '.join(map(str, sequence)) + '];',
              '/// Per sprite, the box tk2d writes into the body collider (facing left, Q16), or zeros for one that',
              '/// leaves the last in place (Zote\'s).',
              f'pub static VK_SPRITE_BOX: [[i32; 4]; {len(sprite_boxes)}] = [']
    lines += ['    ' + (box(b) if b is not None else '[0, 0, 0, 0]') + ',' for b in sprite_boxes]
    lines += ['];']
    for name, value in geometry.items():
        if isinstance(value[0], list):
            lines.append(f'pub static {name}: [[i32; 2]; {len(value)}] = [' + ', '.join(box(p) for p in value) + '];')
        else:
            lines.append(f'pub static {name}: [i32; 4] = {box(value)};')
    return '\n'.join(lines) + '\n'


def cook_scene_bank(s, sc, king, rows, atlas, frames, clips):
    """Append the King's bank to the scene's actor atlas (as the Moss Knight's is) and return the report and a
    writer for data/vengefly_king_art.rs once the clip base is known."""
    from false_knight_art import append_bank, plan, scenery_rects
    sprites, art_clips, boxes = _source_art(s, sc, king)
    sprite_boxes = [boxes[k] for k in dict.fromkeys(k for name in BANK_CLIPS for k in art_clips[name]['keys'])]
    base = [(ROOT / 'data/regions' / f'region-{r["chunk_id"]:03}' / 'room.hk').read_bytes() for r in rows]
    quantized, cut, decisions, totals = plan(sprites, art_clips, {}, scenery_rects(base), atlas._quantize,
                                             priority=BANK_CLIPS, page_limit=PAGE_LIMIT, stream_limit=STREAM_LIMIT,
                                             label='Vengefly King')
    anchor, sprite_rows, clip_rows, sequence, _ = append_bank(
        atlas, frames, clips, sprites, art_clips, {}, quantized, cut, names=BANK_CLIPS, anchor_name='Vengefly King parts')
    king['turn_clip'] = anchor
    control = king['movement_control']
    geometry = {'VK_RANGE': control['range_q16'], 'VK_MARKERS': control['markers_q16'], 'VK_ZOTE_BOX': control['zote_box_q16']}
    scene_id = rows[0]['scene_id']
    report = {'decisions': decisions, **totals, 'scene': scene_id,
              'code_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}

    def write(clip_base):
        path = ROOT / 'data/vengefly_king_art.rs'
        text = _rust(sprite_rows, clip_rows, sequence, sprite_boxes, geometry)
        if not path.is_file() or path.read_text() != text:
            path.write_text(text)
        report['anchor_clip'] = anchor + clip_base
        out = ROOT / '.hkpsx/vengefly-king'
        out.mkdir(parents=True, exist_ok=True)
        (out / f'art-{scene_id}.json').write_text(json.dumps(report, indent=2, default=str) + '\n')
    return report, write
