"""Table-driven recognizer for enemies that run their original PlayMaker trees on the compact actor tier.

A family is a row of host/enemy_families.json: the name prefixes and components that select it, the FSMs it
carries (by name, with the host/false_knight.py digest of each, so retail data that drifts fails the cook),
which of them the port drops as inert plumbing (and why), the child object whose trigger box the tree
listens on, and the sprite clips the guest binds. The guest side is `hk_sim::fsm_actor`; the banks and the
geometry tables come from host/hk-fsm `enemy_family.rs`. Rust twin of this file: host/hk-cook/src/enemy_family.rs
(the parity gate compares the control records of the two).
"""
import json
import math
from pathlib import Path

from false_knight import fsm_digest

MANIFEST = json.loads(Path(__file__).with_name('enemy_families.json').read_text())['families']
BASIS_TOLERANCE = 1e-5


def _near(a, b, tolerance=1e-6):
    return abs(float(a) - float(b)) <= tolerance


def row_for(name):
    """The manifest row whose name prefix starts `name` (and no `exclude_prefixes` entry does), or None."""
    return next((row for row in MANIFEST if any(name.startswith(p) for p in row['name_prefixes'])
                 and not any(name.startswith(p) for p in row.get('exclude_prefixes', []))), None)


def _children(sc, gid):
    result = {}
    for child in sc.transforms[sc.go_transform[gid]]['m_Children']:
        tid = child['m_PathID']
        kid = sc.transforms[tid]['m_GameObject']['m_PathID']
        result[sc.gos[kid]['m_Name']] = (kid, tid)
    return result


def _rotation_q16(sc, gid, any_angle, scaled=False):
    """The rotation of the actor's world basis in Q16 degrees: a quarter turn of unit scale, or (for a family whose tree
    turns its object) any proper rotation of unit scale; anything else is refused."""
    matrix = sc.world(sc.go_transform[gid])
    degrees = math.degrees(math.atan2(matrix[1][0], matrix[0][0]))
    if any_angle:
        cos, sin = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
        rotation = round(degrees % 360 * 65536) % (360 * 65536)
    else:
        quarter = round(degrees / 90) % 4
        cos, sin = [(1, 0), (0, 1), (-1, 0), (0, -1)][quarter]
        rotation = quarter * 90 * 65536
    # A `scaled` row admits a uniform positive scale: the basis divided by it must be the rotation.
    s = math.hypot(matrix[0][0], matrix[1][0]) if scaled else 1
    if s <= 0 or any(abs(matrix[i][j] / s - value) > BASIS_TOLERANCE
                     for i, row in enumerate([[cos, -sin], [sin, cos]]) for j, value in enumerate(row)):
        raise ValueError('unsupported enemy family rotation or scale')
    return rotation


def recognize(sc, actor):
    """The control record of a placement of a manifest family, or a ValueError naming what differs."""
    from actors import _component_records
    name = sc.gos[actor['game_object']]['m_Name']
    row = row_for(name)
    if row is None:
        raise ValueError('no enemy family row names ' + name)
    gid = actor['game_object']
    records = _component_records(sc, gid)
    kinds = {kind for _, kind, _ in records}
    if any(component not in kinds for component in row['components']):
        raise ValueError(f'{row["name"]}: a required component is missing')
    if any('only_actor' in f and not f.get('inert') for f in row['fsms']):
        raise ValueError('only inert FSMs may be placement-specific')
    wanted = {(f['on'], f['name']): f for f in row['fsms'] if f.get('only_actor', name) == name}
    found = {}
    for _, kind, data in records:
        if kind == 'PlayMakerFSM':
            key = ('', data['fsm']['name'])
            if key in found:
                raise ValueError(f'{row["name"]}: duplicate PlayMaker FSM {key}')
            found[key] = data
    children = _children(sc, gid)
    for (on, fsm_name) in wanted:
        if on and on not in children:
            raise ValueError(f'{row["name"]}: missing child {on}')
    for on, (kid, _) in children.items():
        for _, kind, data in _component_records(sc, kid):
            if kind == 'PlayMakerFSM':
                key = (on, data['fsm']['name'])
                if key in found:
                    raise ValueError(f'{row["name"]}: duplicate PlayMaker FSM {key}')
                found[key] = data
    if set(found) != set(wanted):
        raise ValueError(f'{row["name"]}: unexpected PlayMaker FSM set {sorted(found)}')
    # A row with `activator`: the placement's FSMs are authored off and its FSMActivator switches them on (FSMActivator.Activate,
    # Assembly-CSharp.dll), so the guest seats them running, as the Fat Fly's.
    activator = row.get('activator', False)
    if activator and not any(kind == 'FSMActivator' and data['m_Enabled'] for _, kind, data in records):
        raise ValueError(f'{row["name"]}: no enabled FSMActivator to switch its trees on')
    # Variables whose initial value differs between placements: `vary` ones are the placement's (the guest writes them
    # after the tree starts), `unread_initials` ones the tree writes before it reads; the digest leaves both out.
    vary, unread = list(row.get('vary', [])), list(row.get('unread_initials', []))
    for key, data in found.items():
        if (not data['m_Enabled'] and not activator) or fsm_digest(data['fsm'], ignore=tuple(vary + unread)) != wanted[key]['digest']:
            raise ValueError(f'{row["name"]}: FSM {key[1]} differs from the pinned original')
    vary_q16 = []
    for name in vary:
        values = [v['value'] for data in found.values() for v in data['fsm']['variables']['floatVariables'] if v['name'] == name]
        if len(values) != 1:
            raise ValueError(f'{row["name"]}: expected one float variable {name}')
        vary_q16.append(round(values[0] * 65536))
    trigger = row.get('trigger_child')
    # A tree that listens on no trigger box gets a box at the origin it never reads.
    trigger_q16 = [0, 0, 0, 0]
    if trigger is not None:
        kid, tid = children[trigger]
        local = sc.transforms[tid]
        # Seated: unit scale and no turn. A child moved off the origin (the Prayer Slug's Wake Region) carries its box with it.
        if not sc.active(kid) \
                or local['m_LocalScale'] != {'x': 1., 'y': 1., 'z': 1.} \
                or local['m_LocalRotation'] != {'x': 0., 'y': 0., 'z': 0., 'w': 1.}:
            raise ValueError(f'{row["name"]}: the {trigger} child is not seated on the actor')
        boxes = [d for _, k, d in _component_records(sc, kid) if k == 'BoxCollider2D']
        if len(boxes) != 1 or not boxes[0]['m_Enabled'] or not boxes[0]['m_IsTrigger']:
            raise ValueError(f'{row["name"]}: unsupported {trigger} trigger')
        box = boxes[0]
        at, size = local['m_LocalPosition'], box['m_Size']
        offset = {'x': box['m_Offset']['x'] + at['x'], 'y': box['m_Offset']['y'] + at['y']}
        # The trigger's box in the actor's own frame (the guest turns it with the placement), Q16.
        trigger_q16 = [round((offset['x'] - size['x'] / 2) * 65536), round((offset['y'] - size['y'] / 2) * 65536),
                       round((offset['x'] + size['x'] / 2) * 65536), round((offset['y'] + size['y'] / 2) * 65536)]
    # A placement box rides in ActorSpec.bounds. The guest mirrors both it and the art
    # as the tree changes facing. Only an upright basis and a centred wake trigger fit.
    placement_box = row.get('body') == 'placement_box'
    if placement_box:
        matrix = sc.world(sc.go_transform[gid])
        direction = 1 if matrix[0][0] < 0 else -1
        if trigger_q16[0] != -trigger_q16[2] or any(
                not _near(matrix[i][j], value, BASIS_TOLERANCE)
                for i, basis in enumerate(((-direction, 0), (0, 1))) for j, value in enumerate(basis)):
            raise ValueError('unsupported placement box basis or trigger')
        rotation_q16 = 0
    else:
        rotation_q16 = _rotation_q16(sc, gid, row.get('turns', False), row.get('scaled', False))
    # `sprite_child`: the tk2dSprite and its animator are on a child seated on the object (unturned, scale 1, at its origin), so
    # the object's transform is the sprite's; its tree turns that child (the guest draws by it). The art cook reads them from
    # the actor record.
    if row.get('sprite_child'):
        if row['sprite_child'] not in children:
            raise ValueError(f'{row["name"]}: missing child {row["sprite_child"]}')
        kid, tid = children[row['sprite_child']]
        local = sc.transforms[tid]
        if not sc.active(kid) or local['m_LocalScale'] != {'x': 1., 'y': 1., 'z': 1.} \
                or local['m_LocalRotation'] != {'x': 0., 'y': 0., 'z': 0., 'w': 1.} \
                or local['m_LocalPosition']['x'] != 0 or local['m_LocalPosition']['y'] != 0:
            raise ValueError(f'{row["name"]}: the {row["sprite_child"]} child is not seated on the actor')
        for component_id, kind, component in _component_records(sc, kid):
            if kind in ('tk2dSprite', 'tk2dSpriteAnimator'):
                actor[kind] = component
                actor[kind + '_source'] = sc.sid(component_id)
    animator = actor.get('tk2dSpriteAnimator')
    sprite = actor.get('tk2dSprite')
    if animator is None or sprite is None or sprite['_scale'] != {'x': 1., 'y': 1., 'z': 1.}:
        raise ValueError(f'{row["name"]}: unsupported sprite scale')
    library = sc.source.read(sc.source.ref(sc.file, animator['library']))
    have = {c['name'] for c in library['clips'] if c['name']}
    if any(clip not in have for clip in row['clips']):
        raise ValueError(f'{row["name"]}: animation library lacks a clip')
    if activator:
        # FSMActivator.Activate plays the animator's default clip: that is what the object shows until its tree plays one.
        clip_names = [c['name'] for c in library['clips']]
        if not 0 <= animator['defaultClipId'] < len(clip_names) or clip_names[animator['defaultClipId']] != row['rest']:
            raise ValueError(f'{row["name"]}: the default clip FSMActivator plays is not {row["rest"]}')
    elif not row.get('moves', False):
        # (A moving family's tree plays its clip on its first step, so its rest frame is never seen.)
        # The prefab's sprite is the last frame of the rest clip, which the tree never plays at rest: the guest shows that
        # frame until the first trigger.
        rest = next(c for c in library['clips'] if c['name'] == row['rest'])
        if rest['frames'][-1]['spriteId'] != sprite['_spriteId']:
            raise ValueError(f'{row["name"]}: the authored sprite is not the last frame of {row["rest"]}')
    bindings = {'walk': row['rest'], 'turn': row['rest']}
    # A tree that sets the object's x scale as it starts draws at that scale (the Lazy Flyer's SetScale x = 1 or -1).
    extra = {'art_sx': row['scale_x']} if 'scale_x' in row else {}
    # `blocks_from`: an invincible HealthManager that blocks from one direction (HealthManager.IsBlockingByDirection); the
    # guest tests the direction (`fsm_actor::blocks`), so the spec's own flag is off.
    if row.get('blocks_from', 0):
        health = actor['health_manager']
        if not health['invincible'] or health['invincibleFromDirection'] != row['blocks_from']:
            raise ValueError(f'{row["name"]}: the HealthManager does not block from direction {row["blocks_from"]}')
        extra.update({'invincible': False, 'invincible_from_direction': row['blocks_from']})
    # `body: boxes`: the family table carries the body boxes, not the spec.
    if row.get('body') == 'boxes':
        extra['family_body'] = True
    if placement_box:
        extra.update(placement_box=True, initial_direction=direction)
    # `after_flag`: the placements come from a loader's alternative scene, merged under HK_POST_BOSS_SCENES (host/scene.py);
    # the guest seats them only once the bool is set (`fsm_actor::after_flag`).
    if row.get('after_flag'):
        if sc.after_flag(gid) != row['after_flag']:
            raise ValueError(f'{row["name"]}: not a placement of an alternative scene loaded after {row["after_flag"]}')
        extra['admit_from_additive_scene'] = True
    bindings.update({f'f{i}': clip for i, clip in enumerate(row['clips'])})
    return {'kind': 'FsmActor', 'guest_enabled': True, 'family': row['name'], 'family_id': row['id'],
            'rotation_q16': rotation_q16, 'vary_q16': vary_q16, 'trigger_q16': trigger_q16, 'no_corpse': True, 'art_axes': 'basis',
            'art_bindings': bindings, **extra, 'limitations': list(row['limitations'])}
