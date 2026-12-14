"""Verify and cook the original Hollow Shade against .hkpsx/shade/CONTRACT.md.

The Shade can appear in any scene the Knight died in, so its art cannot live
in a per-view atlas. Frames stay in linked RAM and reach VRAM through the
existing 64x64 animation slots; only a single 16-colour CLUT is resident.
"""
import hashlib, json, math
from pathlib import Path
from PIL import Image
from source import Source, ROOT, dump
from cook import tk_sprite, FOCAL, CAM_Z
from geo import q16, rust_array
from materials import quantize_alpha_coverage
from focus import action_fields
from combat import ticks

SHADE = 4541
SHADE_FSM = 21414
DEATH = 6109
DEATH_FSM = 20803
HERO_DEATH_FSM = 21158
LIBRARY = 22801
COLLECTION = 21382
CLUT = (320, 482, 16, 1)
# Free CLUT rows above the dialogue palette at x320.
CLUT_ROWS = 14
# The animation slot caps a single upload; the largest Shade frame is far under.
SLOT_BYTES = 2048
CLIPS = {'Idle': (12, 12., 0), 'Startle': (7, 12., 2), 'Fly': (5, 12., 0), 'TurnToFly': (9, 12., 1),
         'Slash Antic': (6, 12., 2), 'Slash': (2, 24., 2), 'Slash CD': (2, 12., 2),
         'Retreat Start': (7, 16., 2), 'Retreat End': (7, 16., 2),
         'Death Start': (1, 12., 6), 'Death': (12, 16., 2), 'Slash Effect': (2, 24., 2)}
# Clip order the guest indexes; Slash Effect is the child's, and stays last.
ORDER = ['Idle', 'Startle', 'Fly', 'TurnToFly', 'Slash Antic', 'Slash', 'Slash CD',
         'Retreat Start', 'Retreat End', 'Death Start', 'Death', 'Slash Effect']
BODY_SIZE = (0.5, 1.14)
BODY_OFFSET = (0.0, -0.37)
ALERT_RADIUS = 7.27
SLASH_SCALE = 1.2700315713882446
SLASH_LOCAL = (-0.0486297607421875, -0.0116996765136718)
# Fly and Position, the two states the controller reproduces.
FLY_ACTIONS = {
    'ChaseObject': {'speedMax': 4., 'acceleration': .2, 'targetSpread': 0.},
    'ChaseObjectV2': {'speedMax': 4., 'accelerationForce': 8.},
    'WaitRandom': {'timeMin': 1., 'timeMax': 2., 'finishEvent': 'ATTACK'},
    'FaceObject': {'spriteFacesRight': False, 'playNewAnimation': True, 'newAnimationClip': 'TurnToFly'},
    'Tk2dPlayAnimation': {'clipName': 'Fly'},
}
POSITION_ACTIONS = {
    'DistanceFly': {'distance': 3., 'speedMax': 4., 'acceleration': .2, 'targetsHeight': True, 'height': 0.},
    'Wait': {'time': 6., 'finishEvent': 'END'},
}
TRANSITIONS = {
    'Idle': [('ALERT', 'Startle'), ('TOOK DAMAGE', 'Startle'), ('FRIENDLY', 'Friendly Idle')],
    'Startle': [('FINISHED', 'Fly'), ('FRIENDLY', 'Friendly Idle')],
    'Fly': [('ATTACK', 'Quake?'), ('RETREAT', 'Retreat Start')],
    'Position': [('ATTACK', 'Slash Antic'), ('RETREAT', 'Retreat Start'), ('QUAKE', 'Quake Antic'),
                 ('SCREAM', 'Scream Antic'), ('END', 'Quake?')],
    'Slash Antic': [('FINISHED', 'Check Dir')],
    'Check Dir': [('RIGHT', 'Right'), ('LEFT', 'Left')],
    'Right': [('FINISHED', 'Slash')],
    'Left': [('FINISHED', 'Slash')],
    'Slash': [('SLASH', 'Slash Box')],
    'Slash Box': [('FINISHED', 'Slash CD')],
    'Slash CD': [('FINISHED', 'Fly')],
    'Retreat Start': [('FINISHED', 'Retreat')],
    'Retreat': [('FINISHED', 'Retreat End')],
    'Retreat End': [('FINISHED', 'Retreat Reset')],
    'Retreat Reset': [('FINISHED', 'Idle')],
}
# The Fireball branch hk_sim::shade reproduces (Vengeful Spirit is a first-part spell): each state's transitions,
# then the audited actions (by name, the fields that select the one meant). hk_sim::shade holds the times in ticks.
FIREBALL_TRANSITIONS = {
    'Attack Choice': [('SLASH', 'Q Other?'), ('FIREBALL', 'Sp Check')],
    'Sp Check': [('CAST', 'Fireball Pos'), ('RETURN', 'Attack Choice')],
    'Fireball Pos': [('ATTACK', 'Cast Antic'), ('RETREAT', 'Retreat Start')],
    'Cast Antic': [('WAIT', 'Cast Charge')],
    'Cast Charge': [('FINISHED', 'Check Dir 2')],
    'Check Dir 2': [('RIGHT', 'Right 2'), ('LEFT', 'Left 2')],
    'Left 2': [('FINISHED', 'Charge Wait')],
    'Right 2': [('FINISHED', 'Charge Wait')],
    'Charge Wait': [('WAIT', 'Check Dir 3')],
    'Check Dir 3': [('RIGHT', 'Shoot R'), ('LEFT', 'Shoot L')],
    'Shoot R': [('FINISHED', 'Cast')],
    'Shoot L': [('FINISHED', 'Cast')],
    'Cast': [('FINISHED', 'Decel')],
    'Decel': [('FINISHED', 'Cooldown')],
    'Cooldown': [('FINISHED', 'Fly')],
    'Quake?': [('FINISHED', 'Scream?'), ('QUAKE', 'Quake Antic')],
    'Scream?': [('FINISHED', 'Attack Choice'), ('SCREAM', 'Scream Antic')],
    'Q Other?': [('QUAKE', 'Will Quake'), ('SCREAM', 'Will Scream'), ('FINISHED', 'Position')],
    'Will Quake': [('FINISHED', 'Position')],
    'Will Scream': [('FINISHED', 'Position')],
}
FIREBALL_ACTIONS = {
    'Init': {'GetPlayerDataInt': {'intName': 'shadeFireballLevel'}},
    'Attack Choice': {'SendRandomEvent': {'1': 'FIREBALL', '2': 'SLASH', '4': .2, '5': .8}},
    'Sp Check': {'IntCompare': {'integer1': 'SP', 'integer2': 1, 'equal': 'CAST', 'lessThan': 'RETURN',
                                'greaterThan': 'CAST'}},
    'Fireball Pos': {'IntOperator': {'integer1': 'SP', 'integer2': 1},
                     'DistanceFly': {'distance': 12., 'speedMax': 4., 'acceleration': .2, 'targetsHeight': True,
                                     'height': 0.},
                     'FloatTestToBool': {'float1': 'Distance', 'float2': 12., 'tolerance': 1.},
                     'Wait': {'time': 3., 'finishEvent': 'ATTACK'}},
    'Cast Antic': {'Wait': {'time': .5, 'finishEvent': 'WAIT'}, 'Tk2dPlayAnimation': {'clipName': 'Cast Antic'}},
    'Cast Charge': {'SetVelocity2d': {'x': 0., 'y': 0.}, 'Tk2dPlayAnimation': {'clipName': 'Cast Charge'}},
    'Left 2': {'SetFloatValue': {'floatVariable': 'X Speed', 'floatValue': 10.}, 'SetScale': {'x': -2., 'y': 2.}},
    'Right 2': {'SetFloatValue': {'floatVariable': 'X Speed', 'floatValue': -10.}, 'SetScale': {'x': 2., 'y': 2.}},
    'Charge Wait': {'Wait': {'time': .25, 'finishEvent': 'WAIT'}},
    # An empty variable name is PlayMaker's None: that axis is left as it is (Cast Charge zeroed it).
    'Shoot R': {'SetVelocity2d': {'x': 20., 'y': ''}},
    'Shoot L': {'SetVelocity2d': {'x': -20., 'y': ''}, 'SetScale': {'x': -1.}},
    'Cast': {'Tk2dPlayAnimationWithEvents': {'clipName': 'Cast'}, 'SetVelocity2d': {'x': 'X Speed', 'y': ''},
             'NextFrameEvent': {'sendEvent': 'FINISHED'}, 'SendEventByName': {'sendEvent': 'AverageShake'}},
    'Decel': {'Tk2dWatchAnimationEvents': {'animationCompleteEvent': 'FINISHED'}},
    'Cooldown': {'Tk2dPlayAnimation': {'clipName': 'Fly'}, 'Wait': {'time': .25, 'finishEvent': 'FINISHED'}},
}
# Each slows both speeds by its factor every fixed step (GetVelocity2d, two FloatMultiplyV2, SetVelocity2d).
FIREBALL_DECELERATIONS = {'Cast Antic': .8, 'Decel': .9, 'Cooldown': .9}
# Shoot R and Shoot L make the Shadow Ball; Left 2 and Right 2 the Shade Cast Ring.
SHADOW_BALL = 5351
SHADOW_BALL_FSM = 22349
CAST_RING = 4038
CAST_RING_SCALE = 2.
# The Quake and Scream branches: a first-part run can raise neither `quakeLevel` (Desolate Dive) nor `screamLevel`
# (Howling Wraiths), so each must still be gated on its level above 0 (equal or less than 0 sends FINISHED).
LEVEL_GATES = {'Quake?': 'Quake Level', 'Scream?': 'Scream Level', 'Will Quake': 'Quake Level',
               'Will Scream': 'Scream Level'}
# The spell body clips, appended after ORDER; the effect clips (`EFFECTS`) are cut into slot-sized pieces.
SPELL_ORDER = ['Cast Antic', 'Cast Charge', 'Cast']
SPELL_CLIPS = {'Cast Antic': (2, 12., 2), 'Cast Charge': (3, 12., 3), 'Cast': (8, 12., 2)}
EFFECTS = ['Cast Ring', 'Fireball', 'Fireball End']
EFFECT_CLIPS = {'Cast Ring': (8, 20., 2), 'Fireball': (6, 20., 1), 'Fireball End': (4, 24., 2)}
# A piece is at most one animation slot wide and tall.
PIECE = 64


def _near(a, b):
    return abs(float(a) - float(b)) <= 1e-6


def _scalar(value):
    if isinstance(value, dict):
        return value['name'] if value.get('useVariable') else value['value']
    return value


def _components(source, file, gid):
    go = source.read(file.objects[gid])
    out = []
    for c in go['m_Component']:
        obj = source.ref(file, c['component'])
        out.append((source.typename(obj), obj))
    return go, out


def _one(components, name):
    matches = [obj for typename, obj in components if typename == name]
    if len(matches) != 1:
        raise ValueError('expected one ' + name + ' on the Hollow Shade')
    return matches[0]


def _child(source, file, gid, name):
    go = source.read(file.objects[gid])
    transform = source.ref(file, [c['component'] for c in go['m_Component']][0])
    for ref in source.read(transform)['m_Children']:
        child = source.read(source.ref(file, ref))
        target = source.read(file.objects[child['m_GameObject']['m_PathID']])
        if target['m_Name'] == name:
            return child['m_GameObject']['m_PathID'], child
    raise ValueError('missing Hollow Shade child: ' + name)


def _state_actions(fsm, name):
    state = next((s for s in fsm['states'] if s['name'] == name), None)
    if state is None:
        raise ValueError('missing Shade Control state: ' + name)
    return state


def _matches(actual, fields):
    for key, value in fields.items():
        got = _scalar(actual.get(key))
        if isinstance(value, float) and isinstance(got, (int, float)) and not isinstance(got, bool):
            if not _near(got, value):
                return False
        elif got != value:
            return False
    return True


def _check_actions(fsm, state_name, expected):
    """Exactly one enabled action of each name must carry the audited fields.

    A state may hold several actions of one name (Remove Geo writes both
    `geoPool` and `geo`), so the fields select which one is meant.
    """
    data = _state_actions(fsm, state_name)['actionData']
    for action, fields in expected.items():
        hits = [i for i, n in enumerate(data['actionNames'])
                if n.rsplit('.', 1)[-1] == action and data['actionEnabled'][i]
                and _matches(action_fields(data, i), fields)]
        if len(hits) != 1:
            raise ValueError(f'unsupported Shade action set: {state_name}/{action}')


# nail_clash_tink's answer to the hero's nail (layer 16) on the Slash child: by
# the slash's direction, the HeroController method each No Box state calls.
PARRY_RECOILS = {'No Box Right': 'RecoilLeft', 'No Box Left': 'RecoilRight', 'No Box Up': 'RecoilDown',
                 'No Box Down': 'Bounce'}


# iTween.EaseType.easeInOutCubic.
EASE_IN_OUT_CUBIC = 5


def _check_retreat(fsm):
    """Retreat Start turns the body collider off and Retreat Reset back on; the
    retreat itself is iTweenMoveTo to Start Pos over 1 s on easeInOutCubic."""
    _check_actions(fsm, 'Retreat Start', {'SetCollider': {'active': False}})
    _check_actions(fsm, 'Retreat Reset', {'SetCollider': {'active': True}})
    data = _state_actions(fsm, 'Retreat')['actionData']
    tweens = [i for i, n in enumerate(data['actionNames']) if n.rsplit('.', 1)[-1] == 'iTweenMoveTo' and data['actionEnabled'][i]]
    if len(tweens) != 1 or not _near(_scalar(action_fields(data, tweens[0])['time']), 1.):
        raise ValueError('unsupported Shade Retreat tween')
    i = tweens[0]
    end = data['actionStartIndex'][i + 1] if i + 1 < len(data['actionNames']) else len(data['paramName'])
    ease = [int.from_bytes(bytes(data['byteData'][data['paramDataPos'][k]:data['paramDataPos'][k] + 4]), 'little')
            for k in range(data['actionStartIndex'][i], end) if data['paramName'][k] == 'easeType']
    if ease != [EASE_IN_OUT_CUBIC]:
        raise ValueError(f'Shade Retreat tween eases with {ease}')


def _check_parry(source, slash_components):
    fsms = [source.read(obj)['fsm'] for typename, obj in slash_components if typename == 'PlayMakerFSM']
    if len(fsms) != 1 or fsms[0]['name'] != 'nail_clash_tink':
        raise ValueError('unsupported Hollow Shade Slash parry')
    fsm = fsms[0]
    _check_actions(fsm, 'Detecting', {'Trigger2dEventLayer': {'collideLayer': 16, 'sendEvent': 'TAKE DAMAGE'}})
    data = _state_actions(fsm, 'Blocked Hit')['actionData']
    calls = [action_fields(data, i)['functionCall']['FunctionName'] for i, n in enumerate(data['actionNames'])
             if n.rsplit('.', 1)[-1] == 'SendMessage' and data['actionEnabled'][i]]
    if calls != ['FreezeMoment', 'NailParry']:
        raise ValueError('nail_clash_tink Blocked Hit now calls ' + repr(calls))
    _check_actions(fsm, 'Blocked Hit', {'SendEventByName': {'sendEvent': 'EnemyKillShake'}})
    for state, method in PARRY_RECOILS.items():
        _check_actions(fsm, state, {'CallMethodProper': {'behaviour': 'HeroController', 'methodName': method}})


def _parry_invuln(source):
    """`NailParry` sets parryInvulnTimer to INVUL_TIME_PARRY."""
    from charms import hero_constants
    _, hero = hero_constants(source)
    return hero['INVUL_TIME_PARRY']


def _fields(fsm, state, action):
    data = _state_actions(fsm, state)['actionData']
    return [action_fields(data, i) for i, n in enumerate(data['actionNames'])
            if n.rsplit('.', 1)[-1] == action and data['actionEnabled'][i]]


def _audit_fireball(source, resources, fsm, states):
    """The Fireball branch as hk_sim::shade runs it, the level gates that keep the Quake and the Scream out of a
    first-part Shade, Hero Death Anim's records of the level and the casts, and the Shadow Ball and Cast Ring."""
    for name, transitions in FIREBALL_TRANSITIONS.items():
        if name not in states or [(t['fsmEvent']['name'], t['toState']) for t in states[name]['transitions']] != transitions:
            raise ValueError('unsupported Shade Control spell transitions: ' + name)
    for name, actions in FIREBALL_ACTIONS.items():
        _check_actions(fsm, name, actions)
    # Sp Check's first gate: Fireball Level below 1 RETURNs to the roll.
    if not any(_scalar(g.get('integer1')) == 'Fireball Level' and _scalar(g.get('integer2')) == 1
               and _scalar(g.get('lessThan')) == 'RETURN' for g in _fields(fsm, 'Sp Check', 'IntCompare')):
        raise ValueError('Sp Check no longer gates on Fireball Level')
    # IntOperator's operation is an enum the compact reader leaves out: Subtract is 1.
    data = _state_actions(fsm, 'Fireball Pos')['actionData']
    op = [i for i, n in enumerate(data['actionNames']) if n.endswith('IntOperator')]
    k = next(k for k in range(data['actionStartIndex'][op[0]], len(data['paramName'])) if data['paramName'][k] == 'operation')
    if int.from_bytes(bytes(data['byteData'][data['paramDataPos'][k]:data['paramDataPos'][k] + 4]), 'little') != 1:
        raise ValueError('Fireball Pos no longer spends SP')
    for state, factor in FIREBALL_DECELERATIONS.items():
        got = sorted(_scalar(f['multiplyBy']) for f in _fields(fsm, state, 'FloatMultiplyV2'))
        if len(got) != 2 or not all(_near(g, factor) for g in got):
            raise ValueError(f'{state} no longer slows both speeds by {factor}')
    for state, variable in LEVEL_GATES.items():
        gates = [g for g in _fields(fsm, state, 'IntCompare') if _scalar(g.get('integer1')) == variable]
        if not any(_scalar(g.get('integer2')) == 0 and _scalar(g.get('equal')) == 'FINISHED'
                   and _scalar(g.get('lessThan')) == 'FINISHED' for g in gates):
            raise ValueError('Shade spell branch is no longer gated on its level: ' + state)
    hero = source.read(resources.objects[HERO_DEATH_FSM])['fsm']
    _check_actions(hero, 'Set Shade', {
        'SetPlayerDataInt': {'intName': 'shadeFireballLevel'},
        'FindClosest': {'withTag': 'Shade Marker', 'ignoreOwner': True, 'mustBeVisible': False},
        'GetFsmInt': {'fsmName': 'Spawn Offset', 'variableName': 'Special Type'},
        'Vector3AddXYZ': {'addX': 'Shade Offset X', 'addY': 'Shade Offset Y'},
    })
    for axis in ('X', 'Y'):
        _check_actions(hero, 'Set Shade', {
            'GetFsmFloat': {'fsmName': 'Spawn Offset', 'variableName': axis},
            'SetPlayerDataFloat': {'floatName': 'shadePosition' + axis, 'value': 'Shade ' + axis},
        })
    switch = _fields(hero, 'Check MP', 'IntSwitch')
    if len(switch) != 1 or [_scalar(switch[0].get(str(k))) for k in range(5, 10)] != [0, 33, 66, 99, 132]:
        raise ValueError('Check MP no longer maps MPReserveMax 0 to 132 onto five casts')
    for n in range(1, 6):
        _check_actions(hero, f'MP {n}', {'SetPlayerDataInt': {'intName': 'shadeMP', 'value': n}})
    # The Shadow Ball: a gravity-free trigger flying on its own for `Shadow ball`'s Wait 1 and Fade, hurting 1.
    for state in ('Shoot R', 'Shoot L'):
        data = _state_actions(fsm, state)['actionData']
        made = [action_fields(data, i, objects=True)['gameObject']['value']['m_PathID']
                for i, n in enumerate(data['actionNames']) if n.endswith('CreateObject')]
        if made != [SHADOW_BALL]:
            raise ValueError(f'{state} no longer makes the Shadow Ball')
    for state in ('Left 2', 'Right 2'):
        data = _state_actions(fsm, state)['actionData']
        made = [action_fields(data, i, objects=True)['gameObject']['value']['m_PathID']
                for i, n in enumerate(data['actionNames']) if n.endswith('CreateObject')]
        if made != [CAST_RING]:
            raise ValueError(f'{state} no longer makes the Shade Cast Ring')
    go, components = _components(source, resources, SHADOW_BALL)
    box = source.read(_one(components, 'BoxCollider2D'))
    body = source.read(_one(components, 'Rigidbody2D'))
    if go['m_Name'] != 'Shadow Ball' or not box['m_IsTrigger'] or body['m_GravityScale'] != 0:
        raise ValueError('unsupported Shadow Ball')
    animator = source.read(_one(components, 'tk2dSpriteAnimator'))
    if animator['library']['m_PathID'] != LIBRARY or not animator['playAutomatically']:
        raise ValueError('the Shadow Ball no longer plays its own clip from the Shade library')
    ball = source.read(resources.objects[SHADOW_BALL_FSM])['fsm']
    if [(st['name'], [(t['fsmEvent']['name'], t['toState']) for t in st['transitions']]) for st in ball['states']] \
            != [('Wait', [('WAIT', 'Fade')]), ('Fade', [('WAIT', 'Destroy')]), ('Destroy', [])]:
        raise ValueError('unsupported Shadow ball FSM')
    _check_actions(ball, 'Wait', {'Wait': {'time': 1., 'finishEvent': 'WAIT'}})
    _check_actions(ball, 'Fade', {'Tk2dPlayAnimationWithEvents': {'clipName': 'Fireball End',
                                                                   'animationCompleteEvent': 'WAIT'}})
    # Fade multiplies a copy of the speed and never sets it back, so the ball keeps flying at 20.
    if any(n.rsplit('.', 1)[-1].startswith('SetVelocity') for n in _state_actions(ball, 'Fade')['actionData']['actionNames']):
        raise ValueError('Shadow ball Fade now changes its speed')
    fsms = [source.read(obj)['fsm'] for typename, obj in components if typename == 'PlayMakerFSM']
    damage = next(f for f in fsms if f['name'] == 'damages_hero')
    ints = {v['name']: v['value'] for v in damage['variables']['intVariables']}
    if ints.get('damageDealt') != 1 or ints.get('hazardType') != 1:
        raise ValueError('unsupported Shadow Ball damage')
    w, h = box['m_Size']['x'] / 2, box['m_Size']['y'] / 2
    ox, oy = box['m_Offset']['x'], box['m_Offset']['y']
    ring_go, ring_components = _components(source, resources, CAST_RING)
    ring_animator = source.read(_one(ring_components, 'tk2dSpriteAnimator'))
    if ring_animator['library']['m_PathID'] != LIBRARY or not ring_animator['playAutomatically']:
        raise ValueError('the Shade Cast Ring no longer plays its own clip from the Shade library')
    return {'ball_bounds': [ox - w, oy - h, ox + w, oy + h], 'ball_clip': ring_animator and animator['defaultClipId'],
            'ring_clip': ring_animator['defaultClipId']}


def lake_alert(source, resources, fsm):
    """The special marker disables the normal alert circle. Its replacement
    sends a parent event on entry even without line of sight."""
    _check_actions(fsm, 'Lake', {'SetScale': {'x': 1.0}, 'FindChild': {'childName': 'Alert Range Lake'}})
    toggles = [(a['gameObject']['gameObject']['name'], _scalar(a['activate']))
               for a in _fields(fsm, 'Lake', 'ActivateGameObject')]
    switch, = _fields(fsm, 'Special Type', 'IntSwitch')
    if (toggles != [('Alerter', False), ('Alert Range Lake', True)]
            or (_scalar(switch['5']), _scalar(switch['8'])) != (1, 'LAKE')):
        raise ValueError('changed Lake Shade gate')
    gid, tr = _child(source, resources, SHADE, 'Alert Range Lake')
    go, parts = _components(source, resources, gid)
    box = source.read(_one(parts, 'BoxCollider2D'))
    trigger = source.read(_one(parts, 'PlayMakerFSM'))['fsm']
    variables = trigger['variables']
    flags = {v['name']: v['value'] for v in variables['boolVariables']}
    events = {v['name']: v['value'] for v in variables['stringVariables']}
    if (go['m_IsActive'] or go['m_Layer'] != 13 or not box['m_IsTrigger'] or not box['m_Enabled']
            or any(tr['m_LocalPosition'][k] or tr['m_LocalScale'][k] != 1 for k in 'xy')
            or tr['m_LocalRotation']['w'] != 1 or box['m_EdgeRadius']
            or flags != {'Send to Parent': 1, 'Deparent': 0}
            or events != {'Enter Event': 'ALERT', 'Exit Event': '', 'Stay Event': ''}):
        raise ValueError('changed Lake Shade detector')
    return [q16(box['m_Offset'][k] + sign * box['m_Size'][k] / 2)
            for sign in (-1, 1) for k in 'xy']


def audit(source):
    """Raise unless the live prefab still matches the audited contract."""
    resources = source.file('resources.assets')
    go, components = _components(source, resources, SHADE)
    if go['m_Name'] != 'Hollow Shade' or go.get('m_TagString', '') not in ('', 'Untagged'):
        raise ValueError('changed Hollow Shade identity')
    body = source.read(_one(components, 'BoxCollider2D'))
    if body['m_IsTrigger'] or body['m_EdgeRadius'] != 0 \
            or not all(_near(body['m_Size'][k], v) for k, v in zip('xy', BODY_SIZE)) \
            or not all(_near(body['m_Offset'][k], v) for k, v in zip('xy', BODY_OFFSET)):
        raise ValueError('unsupported Hollow Shade body collider')
    rigid = source.read(_one(components, 'Rigidbody2D'))
    if rigid['m_BodyType'] != 0 or rigid['m_GravityScale'] != 0 or rigid['m_LinearDamping'] != 0 \
            or rigid['m_Constraints'] != 4:
        raise ValueError('unsupported Hollow Shade rigid body')
    recoil = source.read(_one(components, 'Recoil'))
    if recoil['freezeInPlace'] or recoil['recoilSpeedBase'] != 15 or not _near(recoil['recoilDuration'], .15) \
            or recoil['preventRecoilUp']:
        raise ValueError('unsupported Hollow Shade recoil variant')
    damage = source.read(_one(components, 'DamageHero'))
    if damage['damageDealt'] != 1 or damage['hazardType'] != 1:
        raise ValueError('unsupported Hollow Shade contact damage')
    health = source.read(_one(components, 'HealthManager'))
    if health['hp'] != 10 or health['smallGeoDrops'] or health['mediumGeoDrops'] or health['largeGeoDrops']:
        raise ValueError('unsupported Hollow Shade health manager')
    alert_gid, _ = _child(source, resources, SHADE, 'Alert Range New')
    alert_go, alert_components = _components(source, resources, alert_gid)
    circle = source.read(_one(alert_components, 'CircleCollider2D'))
    if not alert_go['m_IsActive'] or not circle['m_IsTrigger'] or not _near(circle['m_Radius'], ALERT_RADIUS) \
            or circle['m_Offset'] != {'x': 0., 'y': 0.}:
        raise ValueError('unsupported Hollow Shade alert range')
    slash_gid, slash_transform = _child(source, resources, SHADE, 'Slash')
    slash_go, slash_components = _components(source, resources, slash_gid)
    if slash_go['m_IsActive'] or not _near(slash_transform['m_LocalScale']['x'], SLASH_SCALE) \
            or not all(_near(slash_transform['m_LocalPosition'][k], v) for k, v in zip('xy', SLASH_LOCAL)):
        raise ValueError('unsupported Hollow Shade Slash child placement')
    polygon = source.read(_one(slash_components, 'PolygonCollider2D'))
    if not polygon['m_IsTrigger'] or len(polygon['m_Points']['m_Paths']) != 1:
        raise ValueError('unsupported Hollow Shade Slash collider')
    _check_parry(source, slash_components)
    slash_damage = source.read(_one(slash_components, 'DamageHero'))
    if slash_damage['damageDealt'] != 1 or slash_damage['hazardType'] != 1:
        raise ValueError('unsupported Hollow Shade Slash damage')
    path = [(p['x'] * SLASH_SCALE + SLASH_LOCAL[0], p['y'] + SLASH_LOCAL[1]) for p in polygon['m_Points']['m_Paths'][0]]
    slash_bounds = [min(p[0] for p in path), min(p[1] for p in path),
                    max(p[0] for p in path), max(p[1] for p in path)]
    fsm = source.read(resources.objects[SHADE_FSM])['fsm']
    if fsm['name'] != 'Shade Control' or fsm['startState'] != 'Pause':
        raise ValueError('unsupported Shade Control entry')
    states = {s['name']: s for s in fsm['states']}
    for name, transitions in TRANSITIONS.items():
        if name not in states or [(t['fsmEvent']['name'], t['toState']) for t in states[name]['transitions']] != transitions:
            raise ValueError('unsupported Shade Control transitions: ' + name)
    _check_actions(fsm, 'Fly', FLY_ACTIONS)
    _check_actions(fsm, 'Position', POSITION_ACTIONS)
    _check_actions(fsm, 'Slash Antic', {'Tk2dPlayAnimationWithEvents': {'clipName': 'Slash Antic'},
                                        'DistanceFly': {'distance': 3., 'speedMax': 4., 'acceleration': .2}})
    _check_actions(fsm, 'Slash', {'Wait': {'time': .0829999968409538, 'finishEvent': 'SLASH'}})
    _check_retreat(fsm)
    _check_actions(fsm, 'Right', {'SetVelocity2d': {'x': 8.}})
    _check_actions(fsm, 'Left', {'SetVelocity2d': {'x': -8.}})
    variables = {v['name']: v['value'] for group in fsm['variables'].values() if isinstance(group, list)
                 for v in group if isinstance(v, dict) and 'name' in v and 'value' in v}
    if not _near(variables.get('Max Roam', 0), 25.):
        raise ValueError('unsupported Shade Max Roam')
    spells = _audit_fireball(source, resources, fsm, states)
    death = source.read(resources.objects[DEATH_FSM])['fsm']
    if death['name'] != 'Shade Control' or death['startState'] != 'Death Start':
        raise ValueError('unsupported Hollow Shade Death entry')
    _check_actions(death, 'Death Start', {'SetPlayerDataInt': {'intName': 'geoPool', 'value': 0},
                                          'Wait': {'time': .5, 'finishEvent': 'FINISHED'}})
    hero = source.read(resources.objects[HERO_DEATH_FSM])['fsm']
    _check_actions(hero, 'Remove Geo', {'SetPlayerDataInt': {'intName': 'geo', 'value': 0}})
    _check_actions(hero, 'Drain Soul', {'SetPlayerDataInt': {'intName': 'MPReserve', 'value': 0}})
    library = source.read(resources.objects[LIBRARY])
    by_name = {c['name']: c for c in library['clips'] if c['name']}
    for name, (frames, fps, wrap) in CLIPS.items():
        clip = by_name.get(name)
        if clip is None or (len(clip['frames']), clip['fps'], clip['wrapMode']) != (frames, fps, wrap):
            raise ValueError('unsupported Hollow Shade animation: ' + name)
    for name, (frames, fps, wrap) in list(SPELL_CLIPS.items()) + list(EFFECT_CLIPS.items()):
        clip = by_name.get(name)
        if clip is None or (len(clip['frames']), clip['fps'], clip['wrapMode']) != (frames, fps, wrap):
            raise ValueError('unsupported Hollow Shade animation: ' + name)
    clip_ids = {c['name']: i for i, c in enumerate(library['clips']) if c['name']}
    if clip_ids['Fireball'] != spells.pop('ball_clip') or clip_ids['Cast Ring'] != spells.pop('ring_clip'):
        raise ValueError('the Shadow Ball or the Cast Ring no longer starts on its own clip')
    return by_name, slash_bounds, {'body': list(BODY_SIZE), 'body_offset': list(BODY_OFFSET),
                                   'lake_box': lake_alert(source, resources, fsm),
                                   'alert_radius': ALERT_RADIUS, 'hp': health['hp'], 'slash_bounds': slash_bounds,
                                   'parry_invuln_seconds': _parry_invuln(source), **spells}


def cook():
    source = Source()
    by_name, slash_bounds, facts = audit(source)
    resources = source.file('resources.assets')
    scale = FOCAL / -CAM_Z
    textures = {}
    images = []
    boxes = []
    art_sources = []

    def load(collection_ref, index, grow=1.):
        """One frame at the sprite's unit density; `grow` scales its quad (the texels with it)."""
        obj = source.ref(resources, collection_ref)
        im, box = tk_sprite(source, obj.assets_file, source.read(obj), index, textures)
        dims = tuple(max(1, math.ceil((box[i + 2] - box[i]) * scale)) for i in (0, 1))
        return im.resize(dims, Image.Resampling.LANCZOS), [v * grow for v in box], f'{source.sid(obj)}:{index}'

    def sprite(collection_ref, index):
        im, box, sid = load(collection_ref, index)
        images.append(im)
        boxes.append(box)
        art_sources.append(sid)
        return len(images) - 1

    def pieces_of(im, box, sid):
        """A frame cut into a grid of pieces no larger than one animation slot, each its own frame with its share
        of the quad. Returns the first piece's index and the count."""
        nx, ny = -(-im.width // PIECE), -(-im.height // PIECE)
        xs = [round(k * im.width / nx) for k in range(nx + 1)]
        ys = [round(k * im.height / ny) for k in range(ny + 1)]
        at = lambda lo, hi, t, n: lo + (hi - lo) * t / n
        first = len(images)
        for j in range(ny):
            for i in range(nx):
                images.append(im.crop((xs[i], ys[j], xs[i + 1], ys[j + 1])))
                # Image rows run down from the top (box[3]).
                boxes.append([at(box[0], box[2], xs[i], im.width), at(box[3], box[1], ys[j + 1], im.height),
                              at(box[0], box[2], xs[i + 1], im.width), at(box[3], box[1], ys[j], im.height)])
                art_sources.append(sid if nx * ny == 1 else f'{sid}#{i},{j}')
        return first, nx * ny

    clips = []
    for name in ORDER + SPELL_ORDER:
        clip = by_name[name]
        start = len(images)
        for frame in clip['frames']:
            sprite(frame['spriteCollection'], frame['spriteId'])
        clips.append(dict(name=name, start=start, count=len(clip['frames']),
                          fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
    # The effects the cast makes, after the body clips, each frame as its pieces.
    effects, pieces = [], []
    for name in EFFECTS:
        clip = by_name[name]
        grow = CAST_RING_SCALE if name == 'Cast Ring' else 1.
        start = len(pieces)
        for frame in clip['frames']:
            pieces.append(pieces_of(*load(frame['spriteCollection'], frame['spriteId'], grow)))
        effects.append(dict(name=name, start=start, count=len(clip['frames']),
                            fps=int(clip['fps']), wrap=clip['wrapMode'], loop=int(clip.get('loopStart', 0))))
    if any(im.width > PIECE or im.height > PIECE for im in images):
        raise ValueError('a Hollow Shade frame is still larger than one animation slot')
    # 53 frames exceed one 256x256 quantizer sheet, so clips are grouped into
    # sheets of at most that size, each with its own CLUT. Grouping by clip
    # keeps every frame of one animation on a single palette.
    def shelf(sizes, limit=256):
        """Shelf packing; None when this set cannot fit one sheet."""
        order = sorted(range(len(sizes)), key=lambda i: -sizes[i][1])
        positions = [None] * len(sizes)
        x = y = row = 0
        for i in order:
            w, h = sizes[i]
            if w > limit or h > limit:
                return None
            if x + w > limit:
                x = 0
                y += row
                row = 0
            if y + h > limit:
                return None
            positions[i] = (x, y)
            x += w
            row = max(row, h)
        return positions

    # Each clip's frames (an effect's: all its pieces) share a sheet and so a palette.
    ranges = [range(c['start'], c['start'] + c['count']) for c in clips]
    for e in effects:
        first, _ = pieces[e['start']]
        last, n = pieces[e['start'] + e['count'] - 1]
        ranges.append(range(first, last + n))
    # The spell art starts a sheet of its own, so the palettes and texels of the art cooked before it stay as they were;
    # it takes the body sheet's palette rather than a row of its own.
    spell_start = clips[len(ORDER)]['start']
    groups = []
    current = []
    for frames_of in ranges:
        candidate = current + list(frames_of)
        if frames_of.start == spell_start and current:
            groups.append(current)
            current = list(frames_of)
        elif shelf([images[i].size for i in candidate]) is None:
            if not current:
                raise ValueError('a single Hollow Shade clip does not fit one sheet')
            groups.append(current)
            current = list(frames_of)
        else:
            current = candidate
    if current:
        groups.append(current)
    palettes = []
    blob = bytearray()
    frames = [None] * len(images)
    sheets = []
    for clut_index, group in enumerate(groups):
        sizes = [images[i].size for i in group]
        positions = shelf(sizes)
        sheet = Image.new('RGBA', (256, 256))
        for i, origin in zip(group, positions):
            sheet.paste(images[i], origin)
        sheets.append(sheet)
        if group[0] >= spell_start:
            # The spell art takes the body's palette (the CLUT block has no row to spare, tests/test_clut_rows.py):
            # each texel's coverage class as the quantizer decides it, then the nearest colour of that class.
            from ability_art import coverage_texels
            for i in group:
                im = images[i]
                texels = coverage_texels(im, palettes[0])
                if len(texels) > SLOT_BYTES:
                    raise ValueError('Hollow Shade frame exceeds one animation slot')
                frames[i] = dict(offset=len(blob), width=im.width, height=im.height, bounds=boxes[i], clut=0)
                blob.extend(texels)
            continue
        sw, sh, palette, packed = quantize_alpha_coverage(sheet, 128)
        palettes.append(palette)
        for i, (x0, y0) in zip(group, positions):
            im = images[i]
            stride = (im.width + 3) // 4 * 2
            texels = bytearray(stride * im.height)
            for y in range(im.height):
                for x in range(im.width):
                    b = packed[(y + y0) * ((sw + 1) // 2) + (x + x0) // 2]
                    n = (b >> (((x + x0) & 1) * 4)) & 15
                    texels[y * stride + x // 2] |= n << ((x & 1) * 4)
            if len(texels) > SLOT_BYTES:
                raise ValueError('Hollow Shade frame exceeds one animation slot')
            frames[i] = dict(offset=len(blob), width=im.width, height=im.height,
                             bounds=boxes[i], clut=clut_index)
            blob.extend(texels)
    if len(palettes) > CLUT_ROWS:
        raise ValueError('Hollow Shade palettes exceed the free CLUT rows')
    palette = b''.join(palettes)
    payload = bytes(palette) + bytes(blob)
    rust = ['// Generated source Hollow Shade art; no embedded retail source dump.',
            f'pub const CLUT_RECT:(u16,u16,u16,u16)=({CLUT[0]},{CLUT[1]},{CLUT[2]},{CLUT[3]});',
            f'pub const PALETTE_BYTES:usize={len(palette)};',
            f'pub const PALETTE_COUNT:usize={len(palettes)};',
            f'pub const SHADE_HP:u16={facts["hp"]};',
            'pub const SLASH_BOUNDS:[i32;4]=' + rust_array([q16(v) for v in slash_bounds]) + ';',
            'pub const BODY_BOUNDS:[i32;4]=' + rust_array([q16(v) for v in (
                BODY_OFFSET[0] - BODY_SIZE[0] / 2, BODY_OFFSET[1] - BODY_SIZE[1] / 2,
                BODY_OFFSET[0] + BODY_SIZE[0] / 2, BODY_OFFSET[1] + BODY_SIZE[1] / 2)]) + ';',
            f'pub const ALERT_RADIUS:i32={q16(ALERT_RADIUS)};',
            '/// `NailParry`: parryInvulnTimer = INVUL_TIME_PARRY, in 60 Hz ticks.',
            f'pub const PARRY_INVULN_TICKS:u16={ticks(facts["parry_invuln_seconds"])};',
            '/// The Shadow Ball\'s trigger box, ball-local as authored (flying right).',
            'pub const BALL_BOUNDS:[i32;4]=' + rust_array([q16(v) for v in facts['ball_bounds']]) + ';',
            'pub const SHADE_CLIPS:&[Clip]=&[' + ','.join(
                'Clip{' + ','.join(f'{k}:{c[k]}' for k in ('start', 'count', 'fps', 'wrap')) + '}'
                for c in clips) + '];',
            '/// The cast\'s effects (Cast Ring, the Shadow Ball\'s Fireball and Fireball End): each frame is',
            '/// `EFFECT_PIECES[start + n]`, the first of its pieces in SHADE_FRAMES and how many there are.',
            'pub const EFFECT_CLIPS:&[Clip]=&[' + ','.join(
                'Clip{' + ','.join(f'{k}:{c[k]}' for k in ('start', 'count', 'fps', 'wrap')) + '}'
                for c in effects) + '];',
            'pub const EFFECT_PIECES:&[(u16,u8)]=&[' + ','.join(f'({a},{b})' for a, b in pieces) + '];',
            '/// tk2d `loopStart` of each clip, for the LoopSection wrap (shade::Clip is shared with the ability art).',
            'pub const SHADE_LOOP_STARTS:&[u8]=&[' + ','.join(str(c['loop']) for c in clips) + '];',
            'pub const EFFECT_LOOP_STARTS:&[u8]=&[' + ','.join(str(c['loop']) for c in effects) + '];',
            'pub const SHADE_FRAMES:&[Frame]=&[']
    for f in frames:
        rust.append('Frame{' + f'offset:{f["offset"]},width:{f["width"]},height:{f["height"]},clut:{f["clut"]},'
                    + 'bounds:' + rust_array([q16(v) for v in f['bounds']]) + '},')
    rust.append('];')
    for i, name in enumerate(ORDER + SPELL_ORDER):
        rust.append(f'pub const CLIP_{name.upper().replace(" ", "_")}:usize={i};')
    for i, name in enumerate(EFFECTS):
        rust.append(f'pub const EFFECT_{name.upper().replace(" ", "_")}:usize={i};')
    text = '\n'.join(rust) + '\n'
    (ROOT / 'data/shade.rs').write_text(text)
    (ROOT / 'data/shade.hk').write_bytes(payload)
    report = {'frames': len(frames), 'bytes': len(payload), 'palette_bytes': len(palette),
              'palettes': len(palettes), 'clip_groups': [[clips[c]['name'] for c in range(len(clips))
                  if clips[c]['start'] in g] + [e['name'] for e in effects if pieces[e['start']][0] in g] for g in groups],
              'effects': effects, 'effect_pieces': pieces,
              'clut_rect': list(CLUT), 'clips': clips, 'source_art': art_sources,
              'largest_frame_bytes': max((f['width'] + 3) // 4 * 2 * f['height'] for f in frames),
              'facts': facts, 'image_dimensions': [im.size for im in images],
              'limitations': [
                  'Frames reach VRAM through the existing 64x64 animation slots; only the 16-colour CLUT is resident.',
                  'Every particle system, the death orbs, the Soul Orb HUD event, the light effect and all Shade audio are not presented.',
                  'Parrying the Slash (nail_clash_tink) recoils the Knight and gives the parry invulnerability; FreezeMoment(3), '
                  'NailParryRecover and the Nail Clash Effect are not reproduced, as for the Mawlek.',
                  'The Slash polygon becomes its axis-aligned bounds and the retreat iTween path a straight line (on its easeInOutCubic).',
                  'The Fireball branch runs from the shadeFireballLevel and shadeMP the death recorded: Cast Antic, Cast Charge and '
                  'Cast are drawn, with the Shade Cast Ring and the Shadow Ball (Fireball, Fireball End) cut into slot-sized '
                  'pieces. Not presented: Charge Particles, Shade Particles emission changes, the ObjectJitter of Cast Antic, '
                  'Black Wave Default R (a WaveEffectControl sprite), the Shadow Ball particles and light, hollow_shade_fireball.',
                  'The Cast Ring is cooked at the sprite unit density and drawn at its 2x scale.',
                  'The Quake, Scream, Friendly and Jar branches are unreachable in the first part (the audit proves the '
                  'Quake and Scream gates on their levels) and are not implemented.'],
              'payload_sha256': hashlib.sha256(payload).hexdigest(),
              'rust_sha256': hashlib.sha256(text.encode()).hexdigest(),
              'source_sha256': {name: hashlib.sha256((source.directory / name).read_bytes()).hexdigest()
                                for name in list(source.files) + ['Managed/Assembly-CSharp.dll']},
              'tool_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    dump(ROOT / '.hkpsx/shade-provenance.json', report)
    Path(ROOT / '.hkpsx/shade').mkdir(parents=True, exist_ok=True)
    for i, sheet in enumerate(sheets):
        sheet.save(ROOT / f'.hkpsx/shade/art{i}.png')
    print(f'Hollow Shade: {len(frames)} frames, {len(palettes)} palettes, {len(payload)} bytes, '
          f'largest {report["largest_frame_bytes"]}')
    return report


if __name__ == '__main__':
    cook()
