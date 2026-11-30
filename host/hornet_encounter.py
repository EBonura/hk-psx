"""Recognize Hornet's three Greenpath sightings for guest admission.

The controller is shared/hk-sim/src/hornet_encounter.rs; this module admits only a placement whose
serialized shape matches the one that was read to write it, and proves every number the controller
holds against the install, so a changed install stops admitting her rather than running her wrong.

The three objects are `Hornet Encounter GP1` (Fungus1_02, object 645), `GP2` (Fungus1_10, 1108) and
`GP3` (Fungus1_30, 860). Each carries the `Hornet Encounter` FSM and plays her NPC library
(sharedassets19.assets:91); none carries a HealthManager or a DamageHero, so unlike every other actor
the port admits they are not found through `actor_sources`' HealthManager scan: `sources` below finds
them by the FSM, and `actors.actor_sources` appends what it returns. One recognizer covers the three,
told apart by the FSM's structure (its fingerprint), and each variant is pinned to its own placement
geometry: a sighting is one authored object, not a prefab, so its trigger boxes are hk-sim constants
proven here rather than spec fields.

What each does (states as authored; docs/HORNET.md, "Greenpath sightings"):
- GP1, gate 0: `Idle` until `Turn Range`; `Turn` (scale -1, clip Turn, counter 1); `Turned` (Idle,
  `Wait(5)`, or `Evade Range` -> `Evade Antic`, `Evade`: x -25 for 3 s, Grass, Hornet_Fight_Yell_03);
  else `TurnToLeave` (scale +1, Turn) and `Leave` (Run, x -9, 5 s). `Init` above the gate also
  destroys `CameraLockArea H` (`Remove Cam`).
- GP2, gate 1: `Idle` until `Evade Range`; `Leave`: Run, x -10, 5 s, counter 2, scale +1.
- GP3, gate 2: `Idle` until `Evade Range`; `Leave`: counter 3, Jump Full, (7, 28), hornet_jump;
  `In Air` until a bottom collision; `Land`: hornet_ground_land, Soft Land, stop; `Jump Out`: Jump,
  y 28 every frame for 2 s, hornet_jump.
"""
import hashlib

from focus import action_fields, fsm_variables
from runner import ASSEMBLIES, fsm_fingerprint

FSM_NAME = 'Hornet Encounter'
# `fsm_fingerprint` of each variant's FSM, which is also what tells the three apart.
FSM_SHA256 = {
    'Gp1': '7e9523e3de4388932647c51b104936842957571a8126ba77aedc62fe7f732877',
    'Gp2': '861fc37ac957b8b9fa07a87b81dcd6be6545a1009991b5a554a55b57545590fc',
    'Gp3': '839bd3448571b96ae5c47a6088002ade98ce390346bfb30406cc959332c34fea',
}
# The generic range trigger (`FSM`: Init, Detect, Enter, Exit) every child runs, by child: its string
# variables name the bool it writes, so the two differ only there (`_children` reads the name too).
TRIGGER_SHA256 = {'Evade Range': '7eaf863da2f3d2cc3cff81fe80ea79cd6945db090e10ea6607127bb6be94fc3c',
                  'Turn Range': 'c346253fec1f69cea669ae28df09554540cb947ed69f21d3a3a85cbaeb243c88'}
SIGHTINGS = ('Gp1', 'Gp2', 'Gp3')
# Per variant: the scene, the object's name, its gate (`Init`'s IntCompare), authored scale sign,
# layer, gravity scale, the children, and the clips in `Sighting::clips()` order.
VARIANTS = {
    'Gp1': {'scene': 'Fungus1_02', 'name': 'Hornet Encounter GP1', 'gate': 0, 'scale': 1, 'layer': 0,
            'gravity': 0., 'children': ('Evade Range', 'Grass', 'Turn Range'),
            'clips': ('Idle', 'Turn', 'Evade Antic', 'Evade', 'Run')},
    'Gp2': {'scene': 'Fungus1_10', 'name': 'Hornet Encounter GP2', 'gate': 1, 'scale': -1, 'layer': 0,
            'gravity': 0., 'children': ('Evade Range',), 'clips': ('Idle', 'Run')},
    'Gp3': {'scene': 'Fungus1_30', 'name': 'Hornet Encounter GP3', 'gate': 2, 'scale': -1, 'layer': 18,
            'gravity': 1., 'children': ('Evade Range',),
            'clips': ('Idle', 'Jump Full', 'Soft Land', 'Jump')},
}
# `hornet_encounter::Sighting` as a byte.
SIGHTING_ID = {'Gp1': 0, 'Gp2': 1, 'Gp3': 2}
# `ActorController::HornetEncounter::clips` beyond the walk and turn slots (`EXTRA_CLIPS`).
EXTRA_SLOTS = ('hornet0', 'hornet1', 'hornet2')
# Trigger and body boxes in the object frame at scale +1, Q16 [x0, y0, x1, y1]: the constants
# `hornet_encounter.rs` carries.
BOXES = {
    ('Gp1', 'Turn Range'): (-32768, -616871, 784093, 581372),
    ('Gp1', 'Evade Range'): (-395400, -616871, 32768, 581372),
    ('Gp2', 'Evade Range'): (-740954, -164608, 32768, 581372),
    ('Gp3', 'Evade Range'): (-598954, -292242, 232210, 581370),
}
GP3_BODY_Q16 = (-33656, -101376, 36899, 25950)
COMPONENTS = ['AudioSource', 'MeshFilter', 'MeshRenderer', 'PlayMakerFSM', 'Rigidbody2D', 'Transform',
              'tk2dSprite', 'tk2dSpriteAnimator']
HERO_DETECTOR = 13
# name: (frames, fps, wrapMode); the library is 12 fps throughout, which is the controller's
# five ticks a frame.
CLIPS = {'Idle': (6, 12., 0), 'Turn': (3, 12., 2), 'Evade Antic': (3, 12., 2), 'Evade': (3, 12., 2),
         'Run': (8, 12., 0), 'Jump Full': (10, 12., 1), 'Soft Land': (3, 12., 2), 'Jump': (4, 12., 2)}
# The one-shots `AudioPlaySimple` names, by the scene_sfx row that carries the same asset.
SOUNDS = {'Hornet_Fight_Yell_03': 'sharedassets105.assets:12', 'hornet_jump': 'resources.assets:1268',
          'hornet_ground_land': 'sharedassets28.assets:9'}
COUNTER = 'hornetGreenpath'


def _near(a, b, tolerance=1e-6):
    return abs(float(a) - float(b)) <= tolerance


def _assemblies(source):
    for name, expected in ASSEMBLIES.items():
        if hashlib.sha256((source.directory / 'Managed' / name).read_bytes()).hexdigest() != expected:
            raise ValueError('Hornet Encounter actions require a fresh source audit: ' + name)


def _state(fsm, name):
    found = [st for st in fsm['states'] if st['name'] == name]
    if len(found) != 1:
        raise ValueError(f'Hornet Encounter has no single state {name}')
    return found[0]


def _value(value):
    """A compact literal; `None` for PlayMaker's `None` (a variable slot with no name), which
    `SetVelocity2d` and `SetScale` read as 'leave this axis as it is'."""
    if isinstance(value, dict) and 'useVariable' in value:
        if value['useVariable']:
            if not value.get('name'):
                return None
            raise ValueError('a Hornet Encounter literal is written from a variable')
        return value.get('value')
    return value


def _literals(fsm, state, action, keys, index=0):
    """The `index`th enabled `action` of `state`: its compact scalars, none bound to a variable."""
    data = _state(fsm, state)['actionData']
    found = [i for i, n in enumerate(data['actionNames'])
             if n.rsplit('.', 1)[-1] == action and data['actionEnabled'][i]]
    if len(found) <= index:
        raise ValueError(f'Hornet Encounter {state} no longer carries {action}')
    fields = action_fields(data, found[index])
    return [_value(fields.get(key)) for key in keys]


def _actions(fsm, state):
    data = _state(fsm, state)['actionData']
    return [n.rsplit('.', 1)[-1] for i, n in enumerate(data['actionNames']) if data['actionEnabled'][i]]


def _transitions(fsm, state):
    return sorted((t['fsmEvent']['name'], t['toState']) for t in _state(fsm, state)['transitions'])


def _audio(source, sc, fsm, state):
    """The clip `state`'s `AudioPlaySimple` plays, as its asset sid (None for an empty one)."""
    data = _state(fsm, state)['actionData']
    names = [n.rsplit('.', 1)[-1] for n in data['actionNames']]
    at = names.index('AudioPlaySimple')
    start = data['actionStartIndex'][at]
    end = data['actionStartIndex'][at + 1] if at + 1 < len(names) else len(data['paramName'])
    for j in range(start, end):
        if data['paramName'][j] == 'oneShotClip' and data['paramDataType'][j] == 24:
            ref = data['fsmObjectParams'][data['paramDataPos'][j]]['value']
            if not ref or not ref.get('m_PathID'):
                return None
            return source.sid(source.ref(sc.file, ref))
    raise ValueError(f'Hornet Encounter {state} AudioPlaySimple has no clip parameter')


def _expect(condition, what):
    if not condition:
        raise ValueError('Hornet Encounter ' + what + ' is not the admitted one')


def _q(values):
    return [round(v * 65536) for v in values]


def _sequence(source, sc, fsm, variant):
    """Every number `hornet_encounter.rs` holds, read off the FSM rather than trusted."""
    spec = VARIANTS[variant]
    _expect(_literals(fsm, 'Init', 'GetPlayerDataInt', ['intName']) == [COUNTER], 'counter read')
    integer2, = _literals(fsm, 'Init', 'IntCompare', ['integer2'])
    _expect(integer2 == spec['gate'], f'{variant} gate {integer2}')
    _expect(_transitions(fsm, 'Destroy') == [] and _actions(fsm, 'Destroy') == ['DestroySelf'], 'Destroy')
    if variant == 'Gp1':
        _expect(_transitions(fsm, 'Init') == [('DESTROY', 'Remove Cam'), ('FINISHED', 'Idle')], 'GP1 Init')
        _expect(_literals(fsm, 'Remove Cam', 'FindGameObject', ['objectName']) == ['CameraLockArea H'], 'GP1 Remove Cam')
        _expect(_transitions(fsm, 'Idle') == [('TURN', 'Turn')], 'GP1 Idle')
        _expect(_literals(fsm, 'Turn', 'SetScale', ['x']) == [-1.], 'GP1 Turn scale')
        _expect(_literals(fsm, 'Turn', 'Tk2dPlayAnimationWithEvents', ['clipName', 'animationCompleteEvent'])
                == ['Turn', 'FINISHED'], 'GP1 Turn clip')
        _expect(_literals(fsm, 'Turn', 'SetPlayerDataInt', ['intName', 'value']) == [COUNTER, 1], 'GP1 count')
        _expect(_actions(fsm, 'Turned') == ['BoolTest', 'Tk2dPlayAnimation', 'Wait'], 'GP1 Turned order')
        _expect(_transitions(fsm, 'Turned') == [('EVADE', 'Evade Antic'), ('LEAVE', 'TurnToLeave')], 'GP1 Turned')
        _expect(_literals(fsm, 'Turned', 'Wait', ['time']) == [5.], 'GP1 Turned wait')
        _expect(_literals(fsm, 'Evade Antic', 'SetScale', ['x']) == [-1.], 'GP1 Evade Antic scale')
        _expect(_literals(fsm, 'Evade', 'SetVelocity2d', ['x', 'y']) == [-25., None], 'GP1 Evade velocity')
        _expect(_literals(fsm, 'Evade', 'Wait', ['time']) == [3.], 'GP1 Evade wait')
        _expect(_audio(source, sc, fsm, 'Evade') == SOUNDS['Hornet_Fight_Yell_03'], 'GP1 Evade yell')
        _expect(_literals(fsm, 'TurnToLeave', 'SetScale', ['x']) == [1.], 'GP1 TurnToLeave scale')
        _expect(_literals(fsm, 'Leave', 'SetVelocity2d', ['x', 'y']) == [-9., None], 'GP1 Leave velocity')
        _expect(_literals(fsm, 'Leave', 'Wait', ['time']) == [5.], 'GP1 Leave wait')
        _expect(_audio(source, sc, fsm, 'Leave') is None, 'GP1 Leave sound')
    elif variant == 'Gp2':
        _expect(_transitions(fsm, 'Idle') == [('EVADE', 'Leave')], 'GP2 Idle')
        _expect(_literals(fsm, 'Leave', 'SetVelocity2d', ['x', 'y']) == [-10., None], 'GP2 Leave velocity')
        _expect(_literals(fsm, 'Leave', 'Wait', ['time']) == [5.], 'GP2 Leave wait')
        _expect(_literals(fsm, 'Leave', 'SetPlayerDataInt', ['intName', 'value']) == [COUNTER, 2], 'GP2 count')
        _expect(_literals(fsm, 'Leave', 'SetScale', ['x']) == [1.], 'GP2 Leave scale')
        _expect(_audio(source, sc, fsm, 'Leave') is None, 'GP2 Leave sound')
    else:
        _expect(_transitions(fsm, 'Idle') == [('EVADE', 'Leave')], 'GP3 Idle')
        _expect(_literals(fsm, 'Leave', 'SetPlayerDataInt', ['intName', 'value']) == [COUNTER, 3], 'GP3 count')
        _expect(_literals(fsm, 'Leave', 'SetVelocity2d', ['x', 'y', 'everyFrame']) == [7., 28., False], 'GP3 jump')
        _expect('NextFrameEvent' in _actions(fsm, 'Leave'), 'GP3 Leave frame')
        _expect(_audio(source, sc, fsm, 'Leave') == SOUNDS['hornet_jump'], 'GP3 jump sound')
        _expect(_transitions(fsm, 'In Air') == [('LANDED', 'Land')], 'GP3 In Air')
        for action in ('CheckCollisionSideEnter', 'CheckCollisionSide'):
            _expect(_literals(fsm, 'In Air', action, ['bottomHitEvent', 'topHitEvent', 'leftHitEvent', 'rightHitEvent'])
                    == ['LANDED', '', '', ''], 'GP3 landing test')
        _expect(_audio(source, sc, fsm, 'Land') == SOUNDS['hornet_ground_land'], 'GP3 land sound')
        _expect(_literals(fsm, 'Land', 'SetVelocity2d', ['x', 'y']) == [0., None], 'GP3 Land stop')
        _expect(_literals(fsm, 'Land', 'Tk2dPlayAnimationWithEvents', ['clipName', 'animationCompleteEvent'])
                == ['Soft Land', 'FINISHED'], 'GP3 Land clip')
        _expect(_literals(fsm, 'Jump Out', 'SetVelocity2d', ['x', 'y', 'everyFrame']) == [None, 28., True], 'GP3 Jump Out')
        _expect(_literals(fsm, 'Jump Out', 'Wait', ['time']) == [2.], 'GP3 Jump Out wait')
        _expect(_audio(source, sc, fsm, 'Jump Out') == SOUNDS['hornet_jump'], 'GP3 Jump Out sound')
    # Every clip a state names is one the variant cooks.
    played = set()
    for st in fsm['states']:
        for action in ('Tk2dPlayAnimation', 'Tk2dPlayAnimationWithEvents'):
            for i in range(_actions(fsm, st['name']).count(action)):
                played.add(_literals(fsm, st['name'], action, ['clipName'], i)[0])
    _expect(played | {'Idle'} == set(spec['clips']), f'{variant} clip set {sorted(played)}')


def _children(sc, gid, variant, origin, scale):
    """The trigger children: layer, the generic trigger FSM and the bool it writes, and the box."""
    from actors import _component_records
    out = {}
    for child in sc.transforms[sc.go_transform[gid]]['m_Children']:
        tid = child['m_PathID']
        kid = sc.transforms[tid]['m_GameObject']['m_PathID']
        out[sc.gos[kid]['m_Name']] = (kid, tid)
    _expect(tuple(sorted(out)) == VARIANTS[variant]['children'], f'{variant} children {sorted(out)}')
    for name, (kid, tid) in out.items():
        if name == 'Grass':
            continue  # GP1's particle child, not presented (see the limitations)
        records = _component_records(sc, kid)
        _expect(sc.active(kid) and sc.gos[kid]['m_Layer'] == HERO_DETECTOR, f'{variant} {name} layer')
        _expect(sorted(t for _, t, _ in records) == ['BoxCollider2D', 'PlayMakerFSM', 'Transform'], f'{variant} {name} parts')
        fsm = next(d['fsm'] for _, t, d in records if t == 'PlayMakerFSM')
        _expect(fsm_fingerprint(fsm) == TRIGGER_SHA256[name], f'{variant} {name} trigger FSM')
        names = fsm_variables(fsm)
        _expect(names.get('Bool Name') == name and names.get('FSM Name') == FSM_NAME, f'{variant} {name} bool')
        box = next(d for _, t, d in records if t == 'BoxCollider2D')
        _expect(box['m_Enabled'] and box['m_IsTrigger'] and box['m_EdgeRadius'] == 0, f'{variant} {name} trigger')
        m = sc.world(tid)
        _expect(abs(m[0][1]) < 1e-6 and abs(m[1][0]) < 1e-6 and _near(abs(m[0][0]), 1) and _near(m[1][1], 1),
                f'{variant} {name} transform')
        cx = m[0][3] + m[0][0] * box['m_Offset']['x'] - origin[0]
        cy = m[1][3] + m[1][1] * box['m_Offset']['y'] - origin[1]
        hw, hh = box['m_Size']['x'] / 2, box['m_Size']['y'] / 2
        # Into the object frame at scale +1: x through the authored scale sign.
        xs = sorted(v * scale for v in (cx - hw, cx + hw))
        actual = tuple(_q([xs[0], cy - hh, xs[1], cy + hh]))
        _expect(actual == BOXES[(variant, name)], f'{variant} {name} box {actual}')
    return out


def _clips(source, sc, actor, variant):
    animator = actor['tk2dSpriteAnimator']
    _expect(animator['m_Enabled'] and not animator['isRealtime'] and animator['playAutomatically'], 'animator')
    library_object = source.ref(sc.file, animator['library'])
    library = source.read(library_object)
    _expect(library['clips'][animator['defaultClipId']]['name'] == 'Idle', 'default clip')
    clips = {clip['name']: clip for clip in library['clips'] if clip['name']}
    for name in VARIANTS[variant]['clips']:
        clip = clips.get(name)
        _expect(clip is not None and (len(clip['frames']), clip['fps'], clip['wrapMode']) == CLIPS[name], 'clip ' + name)
        _expect(not any(frame.get('triggerEvent') for frame in clip['frames']), 'frame events of ' + name)
    return library_object


def recognize(sc, actor, fsm):
    """One sighting, by its FSM's fingerprint, with its placement proven."""
    source = sc.source
    from actors import _component_records
    _assemblies(source)
    gid = actor['game_object']
    digest = fsm_fingerprint(fsm)
    variant = next((v for v, sha in FSM_SHA256.items() if sha == digest), None)
    if variant is None:
        raise ValueError('unverified Hornet Encounter FSM variant')
    spec = VARIANTS[variant]
    records = _component_records(sc, gid)
    kinds = sorted(kind for _, kind, _ in records)
    want = sorted(COMPONENTS + (['BoxCollider2D'] if variant == 'Gp3' else []))
    # No HealthManager and no DamageHero: nothing hits her and she hurts nothing.
    _expect(kinds == want, f'{variant} component set {kinds}')
    _expect(sc.gos[gid]['m_Name'] == spec['name'] and sc.gos[gid]['m_Layer'] == spec['layer'], f'{variant} object')
    # GP1 alone has a global transition: a spell anywhere sends it to `Evade Antic`.
    globals_ = sorted((t['fsmEvent']['name'], t['toState']) for t in fsm.get('globalTransitions', []))
    _expect(fsm['startState'] == 'Init' and globals_ == ([('HERO CAST SPELL', 'Evade Antic')] if variant == 'Gp1' else []),
            f'{variant} start')
    m = sc.world(sc.go_transform[gid])
    scale = 1 if m[0][0] > 0 else -1
    _expect(abs(m[0][1]) < 1e-6 and abs(m[1][0]) < 1e-6 and _near(abs(m[0][0]), 1) and _near(m[1][1], 1)
            and scale == spec['scale'], f'{variant} transform')
    body = next(d for _, t, d in records if t == 'Rigidbody2D')
    _expect(body['m_BodyType'] == 0 and body['m_Simulated'] and _near(body['m_Mass'], 1)
            and _near(body['m_LinearDamping'], 0) and _near(body['m_GravityScale'], spec['gravity']), f'{variant} body')
    sprite = actor['tk2dSprite']
    _expect(sprite['_color'] == {'r': 1., 'g': 1., 'b': 1., 'a': 1.}
            and sprite['_scale'] == {'x': 1., 'y': 1., 'z': 1.}, f'{variant} sprite')
    origin = actor['position'][:2]
    if variant == 'Gp3':
        box = next(d for _, t, d in records if t == 'BoxCollider2D')
        _expect(box['m_Enabled'] and not box['m_IsTrigger'] and box['m_EdgeRadius'] == 0, 'GP3 body box')
        o, z = box['m_Offset'], box['m_Size']
        local = tuple(_q([o['x'] - z['x'] / 2, o['y'] - z['y'] / 2, o['x'] + z['x'] / 2, o['y'] + z['y'] / 2]))
        _expect(local == GP3_BODY_Q16, f'GP3 body box {local}')
        # Constraints 4 is FreezeRotation, which the guest's upright body is.
        _expect(body['m_Constraints'] == 4, 'GP3 constraints')
    _children(sc, gid, variant, origin, scale)
    _sequence(source, sc, fsm, variant)
    library_object = _clips(source, sc, actor, variant)
    clips = spec['clips']
    art = {'walk': clips[0], 'turn': clips[1]}
    art.update({slot: name for slot, name in zip(EXTRA_SLOTS, clips[2:])})
    return {
        'kind': 'HornetEncounter', 'guest_enabled': True, 'no_corpse': True,
        # No body collider on GP1 and GP2; GP3's is its terrain body, not a hurt surface.
        'no_body_collider': variant != 'Gp3',
        # No HealthManager: the runtime never strikes her, and the spec says invincible besides.
        'invincible': True, 'no_health_manager': True,
        'sighting': variant, 'sighting_id': SIGHTING_ID[variant],
        'fsm_sha256': FSM_SHA256[variant], 'assemblies_sha256': dict(ASSEMBLIES),
        'library_source': source.sid(library_object),
        # The authored pose: a positive scale is the art as authored, which the guest writes as -1.
        'initial_direction': -scale,
        # GP1's `Remove Cam`: `Init` above the gate destroys this scene object before the first frame
        # (host/regions.py postpack_camera_locks marks the lock; game/src/camera.rs skips it on load).
        'removes_camera_lock': 'CameraLockArea H' if variant == 'Gp1' else None,
        'art_bindings': art,
        'limitations': [
            "GP1's `Grass` particle burst (`PlayParticleEmitter` in `Evade`) is not presented.",
            'A sighting that leaves the actor neighbourhood freezes where it is instead of finishing'
            ' its wait, and the guest removes one that reaches the edge of the validated coordinate'
            ' range; both happen outside the room she runs from.',
            "GP3's jump is integrated at 60 Hz against the source's 50 Hz fixed step, on the guest's"
            ' bounded actor terrain solver; her landing is the step ending on a floor.',
            'The objects have no HealthManager, so the nail, spells and the Dream Nail pass through'
            ' her, as in the source.',
        ],
    }


def sources(sc, bounds=None):
    """Actor records for the scene's `Hornet Encounter` objects, admitted or refused.

    They have no HealthManager, so `actor_sources`' scan never sees them. The record has the
    fields that scan writes, with a stand-in HealthManager (`NO_HEALTH`): `generated_actor_records`
    reads one, and the guest never consults it for this controller.
    """
    from actors import _colliders, _component_records
    from scene import ADDITIVE_ID_BASE
    result = []
    for sid, (typ, tree) in sc.objects.items():
        if typ != 'PlayMakerFSM' or tree['fsm']['name'] != FSM_NAME or not tree['m_Enabled']:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not sc.active(gid):
            continue
        position = sc.point(gid)
        if bounds and not (bounds[0] <= position[0] <= bounds[2] and bounds[1] <= position[1] <= bounds[3]):
            continue
        records = _component_records(sc, gid)
        actor = {'source': sc.sid(sid), 'spec_source_id': sid, 'game_object': gid,
                 'name': sc.gos[gid]['m_Name'], 'position': position,
                 'health': NO_HEALTH['hp'], 'health_manager': dict(NO_HEALTH),
                 'colliders': _colliders(sc, gid, records), 'components': {str(i): kind for i, kind, _ in records},
                 'movement_supported': False, 'fsm_ids': [sc.sid(sid)],
                 'limitations': ['Hornet Encounter variant not admitted.']}
        for component_id, kind, component in records:
            if kind in ('tk2dSprite', 'tk2dSpriteAnimator', 'Rigidbody2D'):
                actor[kind] = component
                actor[kind + '_source'] = sc.sid(component_id)
        try:
            control = recognize(sc, actor, tree['fsm'])
            actor['movement_control'] = control
            actor['movement_supported'] = sid < ADDITIVE_ID_BASE
            actor['limitations'] = list(control['limitations'])
        except (ValueError, KeyError, StopIteration) as error:
            actor['movement_error'] = str(error)
        result.append(actor)
    return result


# What `generated_actor_records` reads off a HealthManager, for an object that has none: one point so
# `ActorHealth` starts alive, invincible, and none of the variants.
NO_HEALTH = {'hp': 1, 'invincible': True, 'invincibleFromDirection': 0, 'hasSpecialDeath': False,
             'hasAlternateHitAnimation': False, 'damageOverride': False}
