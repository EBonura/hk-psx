"""The Grubfather's rewards, for game/src/grubfather.rs.

Crossroads_38's `Grub King` carries one FSM, `King Control`, and his 46
`Reward N` children carry one each (`grub_reward_geo`,
`grub_rewards_heartpiece` or `grub_rewards_shinyitem`). None of them talks: he
has no `Conversation Control`, only a dream line behind an inactive `Dream
Dialogue`. So there is no text to cook, and the state machine is small enough
to port by hand. Its actions are not what the scene script kernel runs
(Tk2dPlayAnimationWithEvents and its frame trigger, GetPosition with
FloatInRange every frame, CheckGeoCap, SendEventByName into a child found by a
built string, FlingObjectsFromGlobalPool, SendRandomEvent), and adding them
would mean the kernel learning the animation clock, the coin pool and a
string-built child lookup for one owner.

What `King Control` does, in the order grubfather.rs runs it:

* `Pause` waits a frame. `Init Check`: `fatGrubKing` hides him (`Fat`); no grub
  saved is `Alone`; `grubsCollected == grubRewards` is `All Given`; otherwise
  `Beckon`.
* `Beckon`: every frame, the Knight's x below 0 or within [30, 42] is GIVE.
* `Cheer?`: the first time this scene load (`Given`), the `Cheer` clip to its
  end; then `Cheer Pause` (0.5 s), then `Gift Anim`.
* `Gift Anim`: the `Gift` clip; its trigger frame is `Activate Reward`:
  `grubRewards` + 1, and GIVE to `Reward <grubRewards>`. `Final Reward?`: below
  46 goes on to `Recover`; at 46 it sets `finalGrubRewardCollected` and stops.
* `Recover` waits for `Gift` to end, `Recover Pause` 1.3 s, `Recheck` reads the
  two counts again: all given is `All Given`, otherwise `At cap?` (the coin
  pool full waits another `Recover Pause`) and the next `Gift Anim`.

A `grub_reward_geo` reward flings its `Geo` from its own position as single
coins, each a weighted random draw of 1, 5 or 25 that falls back to the
smaller coin when what is left cannot pay it. The heart piece and the shiny
items are activated under `Loose Rewards`, flung, and picked up; their grants
are read the way host/pickups.py reads every other shiny (`items._shiny_grant`).

Every number, name and transition below is read from the install and asserted,
so an install whose Grubfather changed fails this cook.

The freed grubs' homes: the room also holds 43 `Grub Saved N` objects in its
background, each a tk2dSprite with `GrubBGControl` (grubNumber 1 to 43 and 46;
`Grub Saved 14` carries 46). Its IL (`_home_contract` asserts it): `Start`
deactivates the object when grubNumber > grubsCollected, otherwise starts `Idle`
and listens for its `waveRegion` trigger. `Idle` plays `Home Bounce` (a loop)
and plays an idle sound every Random(3, 10) s. A trigger entry with no wave
running starts `Wave`: it stops `Idle`, plays a wave sound, plays `Home Wave`
once to its end, then starts `Idle` again (so the bounce starts over). Each also
carries DeactivateIfPlayerdataTrue fatGrubKing, which nothing in the port sets.
`home_art` appends the two clips to the scene's actor bank (host/regions.py
postpack_actor_bank), cut at the largest scale any home is drawn at; `cook`
writes `HOMES` for the grubs a save can free: the port admits fewer grub jars
than the original's 46 grubs, so a home numbered past the admitted jar count can
never show and is left out. The idle and wave sounds are not reproduced.
"""
import hashlib, json, re
from source import Source, ROOT, dump
from scene import Scene
from shops import Catalog
from focus import fsm_variables, action_parameters
from props import _actions, _scalar, _variables, _kids
from geo import q16
from title_cards import ascii_text
import language

SCENE = 'Crossroads_38'
OBJECT = 'Grub King'
FSM = 'King Control'
OUTPUT = ROOT / 'data/grubfather.rs'
REPORT = ROOT / '.hkpsx/grubfather.json'
TICKS = 60
TRANSITIONS = {
    'Pause': [('FINISHED', 'Init Check')],
    'Init Check': [('ALONE', 'Alone'), ('ALL GIVEN', 'All Given'), ('FINISHED', 'Beckon'), ('FAT', 'Fat')],
    'Beckon': [('GIVE', 'Cheer?')],
    'Cheer?': [('FINISHED', 'Cheer Pause'), ('GIVE', 'Gift Anim')],
    'Cheer Pause': [('FINISHED', 'Gift Anim')],
    'Gift Anim': [('FINISHED', 'Activate Reward')],
    'Activate Reward': [('FINISHED', 'Final Reward?')],
    'Final Reward?': [('FINISHED', 'Recover')],
    'Recover': [('FINISHED', 'Recover Pause')],
    'Recover Pause': [('FINISHED', 'Recheck')],
    'Recheck': [('ALONE', ''), ('ALL GIVEN', 'All Given'), ('FINISHED', 'At cap?')],
    'At cap?': [('TRUE', 'Recover Pause'), ('FALSE', 'Gift Anim')],
}
GEO_TRANSITIONS = {
    'Idle': [('GIVE', 'Remaining?')],
    'Remaining?': [('END', 'End'), ('SMALL', 'Small'), ('MED', 'Med'), ('LARGE', 'Large')],
    'Large': [('LESS', 'Med'), ('FINISHED', 'Remaining?')],
    'Med': [('LESS', 'Small'), ('FINISHED', 'Remaining?')],
    'Small': [('FINISHED', 'Remaining?')],
}
# game/src/pickups.rs `Grant` variants, by what `items._shiny_grant` and the
# shiny's own state say it gives.
# Pale Ore is the shiny's `Trinket Num` 14 (`Ore`), so it rides the trinket grant.
GRANTS = {'charm': 'Grant::Charm({})', 'trinket': 'Grant::Trinket({})', 'rancid_egg': 'Grant::RancidEgg',
          'mask_shard': 'Grant::MaskShard'}


def _transitions(state):
    return [(t['fsmEvent']['name'], t['toState']) for t in state['transitions']]


def _check(states, contract, who):
    for name, expected in contract.items():
        if name not in states or _transitions(states[name]) != expected:
            raise ValueError(f'{who} {name} moved: {_transitions(states.get(name, {"transitions": []}))}')


def _fsm_of(sc, gid, name):
    found = [t['fsm'] for _c, (typ, t) in sc.objects.items()
             if typ == 'PlayMakerFSM' and t['m_GameObject']['m_PathID'] == gid and t['fsm']['name'] == name]
    if len(found) != 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} carries {len(found)} {name}')
    return found[0]


def _value(v):
    return v['value'] if isinstance(v, dict) else v


def _one(state, action):
    found = _actions(state, action)
    if len(found) != 1:
        raise ValueError(f'{state["name"]} has {len(found)} {action}')
    return found[0]


def _clip_ticks(library, name, upto=None):
    """Ticks until the clip's frame `upto` shows, or until a play-once clip ends."""
    clip = next(c for c in library['clips'] if c['name'] == name)
    frames = len(clip['frames']) if upto is None else upto
    ticks = frames * TICKS / clip['fps']
    if ticks != int(ticks):
        raise ValueError(f'{name} does not end on a tick')
    return int(ticks), clip


def _king(sc, source, states, gid):
    """The FSM's tests and times, asserted against the reading in the module doc."""
    check = states['Init Check']
    fat = _one(check, 'PlayerDataBoolTest')
    if (_scalar(fat['boolName']), fat['isTrue']) != ('fatGrubKing', 'FAT'):
        raise ValueError('Init Check no longer hides him on fatGrubKing')
    for state in ('Init Check', 'Recheck'):
        reads = [_scalar(a['intName']) for a in _actions(states[state], 'GetPlayerDataInt')]
        if reads != ['grubsCollected', 'grubRewards']:
            raise ValueError(f'{state} reads {reads}')
        compares = [(a['integer2'].get('name') or _value(a['integer2']), a['equal']) for a in _actions(states[state], 'IntCompare')]
        if compares != [(0, 'ALONE'), ('Rewards Given', 'ALL GIVEN')]:
            raise ValueError(f'{state} compares {compares}')
    below = _one(states['Beckon'], 'FloatCompare')
    if (_value(below['float2']), below['lessThan'], below['everyFrame']) != (0.0, 'GIVE', True):
        raise ValueError('Beckon no longer gives below x 0')
    rng = _one(states['Beckon'], 'FloatInRange')
    beckon = [_value(rng['lowerValue']), _value(rng['upperValue'])]
    if rng['trueEvent'] != 'GIVE' or not rng['everyFrame']:
        raise ValueError('Beckon range no longer gives every frame')
    given = _one(states['Cheer?'], 'BoolTest')
    if (given['boolVariable']['name'], given['isTrue']) != ('Given', 'FINISHED'):
        raise ValueError('Cheer? no longer skips the cheer once Given')

    def played(state, action, field):
        a = _one(states[state], action)
        return _scalar(a['clipName']), a[field]
    if played('Cheer?', 'Tk2dPlayAnimationWithEvents', 'animationCompleteEvent') != ('Cheer', 'FINISHED'):
        raise ValueError('Cheer? no longer waits for Cheer to end')
    if played('Gift Anim', 'Tk2dPlayAnimationWithEvents', 'animationTriggerEvent') != ('Gift', 'FINISHED'):
        raise ValueError('Gift Anim no longer rewards on the Gift trigger')
    if _one(states['Recover'], 'Tk2dWatchAnimationEvents')['animationCompleteEvent'] != 'FINISHED':
        raise ValueError('Recover no longer waits for Gift to end')
    # His drawn slots (host/npc_sources.py DRAWN, game/src/grubfather.rs `pose`) are the clips these states play.
    from npc_sources import DRAWN
    loops = {state: _scalar(_one(states[state], 'Tk2dPlayAnimation')['clipName'])
             for state in ('Alone', 'All Given', 'Beckon', 'Cheer Pause', 'Recover Pause')}
    slots = (loops['Alone'], loops['All Given'], loops['Beckon'], 'Cheer', 'Gift')
    if slots != DRAWN[(SCENE, OBJECT)] or loops['Cheer Pause'] != loops['All Given'] \
            or loops['Recover Pause'] != loops['All Given']:
        raise ValueError(f'King Control plays {loops}; the drawn slots are {DRAWN[(SCENE, OBJECT)]}')
    waits = {s: _value(_one(states[s], 'Wait')['time']) for s in ('Cheer Pause', 'Recover Pause')}
    increment = _one(states['Activate Reward'], 'IncrementPlayerDataInt')
    if _scalar(increment['intName']) != 'grubRewards':
        raise ValueError('Activate Reward no longer counts grubRewards')
    final = _one(states['Final Reward?'], 'IntCompare')
    final_count = _value(final['integer2'])
    if final['lessThan'] != 'FINISHED' or final['equal'] or final['greaterThan']:
        raise ValueError('Final Reward? moved')
    if _scalar(_one(states['Final Reward?'], 'SetPlayerDataBool')['boolName']) != 'finalGrubRewardCollected':
        raise ValueError('Final Reward? no longer sets finalGrubRewardCollected')
    cap = _one(states['At cap?'], 'CheckGeoCap')
    if (cap['IsAtCapEvent'], cap['IsUnderCapEvent']) != ('TRUE', 'FALSE'):
        raise ValueError('At cap? moved')
    animator = next(t for _c, (typ, t) in sc.objects.items()
                    if typ == 'tk2dSpriteAnimator' and t['m_GameObject']['m_PathID'] == gid)
    library = source.read(source.ref(sc.file, animator['library']))
    cheer, _ = _clip_ticks(library, 'Cheer')
    gift_end, gift = _clip_ticks(library, 'Gift')
    trigger = [i for i, f in enumerate(gift['frames']) if f.get('triggerEvent')]
    if len(trigger) != 1:
        raise ValueError(f'Gift triggers on frames {trigger}')
    gift_trigger, _ = _clip_ticks(library, 'Gift', trigger[0])
    for name, seconds in waits.items():
        if seconds * TICKS - round(seconds * TICKS) > 1e-3:
            raise ValueError(f'{name} waits {seconds} s, not whole ticks')
    return {'beckon': beckon, 'cheer': cheer, 'cheer_pause': round(waits['Cheer Pause'] * TICKS),
            'gift_trigger': gift_trigger, 'gift_rest': gift_end - gift_trigger,
            'recover_pause': round(waits['Recover Pause'] * TICKS), 'final': final_count}


def _geo_reward(fsm):
    """A `grub_reward_geo`'s Geo, its fling and its draw weights."""
    states = {s['name']: s for s in fsm['states']}
    _check(states, GEO_TRANSITIONS, 'grub_reward_geo')
    data = states['Remaining?']['actionData']
    i = next(i for i, n in enumerate(data['actionNames']) if n.endswith('SendRandomEvent'))
    pairs = action_parameters(data, i)
    params = [v for k, v in pairs if k is None]
    events = [p for p in params if isinstance(p, str)]
    weights = [_value(p) for p in params if isinstance(p, dict)]
    delay = [_value(v) for k, v in pairs if k == 'delay']
    if events != ['SMALL', 'MED', 'LARGE'] or len(weights) != 3 or delay != [0.0]:
        raise ValueError(f'Remaining? draws {events} {weights} after {delay}')
    percent = [round(w * 100) for w in weights]
    if sum(percent) != 100 or any(abs(w * 100 - p) > 1e-4 for w, p in zip(weights, percent)):
        raise ValueError(f'draw weights {weights} are not whole percents')
    coins = []
    for name in ('Large', 'Med'):
        less = _one(states[name], 'IntCompare')
        add = _one(states[name], 'IntAdd')
        if less['lessThan'] != 'LESS' or _value(add['add']) != -_value(less['integer2']):
            raise ValueError(f'{name} no longer pays what it tests')
        coins.append(_value(less['integer2']))
    if _value(_one(states['Small'], 'IntAdd')['add']) != -1:
        raise ValueError('Small no longer pays 1')
    flings = {name: _one(states[name], 'FlingObjectsFromGlobalPool') for name in ('Large', 'Med', 'Small')}
    shapes = {tuple(_value(f[k]) for k in ('spawnMin', 'spawnMax', 'speedMin', 'speedMax', 'angleMin', 'angleMax',
                                           'originVariationX', 'originVariationY')) for f in flings.values()}
    if len(shapes) != 1:
        raise ValueError('the three coin flings disagree')
    shape = shapes.pop()
    if shape[:2] != (1, 1) or shape[6:] != (0.0, 0.0):
        raise ValueError(f'a coin fling is no longer one coin from the reward: {shape}')
    return {'geo': _variables(fsm)['Geo'], 'weights': percent, 'coins': [1] + coins[::-1],
            'speed': list(shape[2:4]), 'angle': list(shape[4:6])}


def _grubsong(sc, gid, reward):
    """Reward 10 re-enables the same flung shiny on an unclaimed return."""
    from actors import _component_records
    states = {s['name']: s for s in reward['states']}
    if (sc.sid(gid) != 'level68:104' or sc.active(gid) or
            not all(_value(_one(states[name], 'ActivateGameObject')['activate']) for name in ('Give', 'Activated'))):
        raise ValueError('Grubsong activation changed')
    shiny = _fsm_of(sc, gid, 'Shiny Control')
    variables = _variables(shiny)
    states = {s['name']: s for s in shiny['states']}
    _check(states, {'Fling Grub': [('FINISHED', 'In Air')], 'In Air': [('STOPPED', 'Land')],
                    'Land': [('FINISHED', 'Idle')], 'Idle': [('START INSPECT', 'Hero Down')]}, 'Grubsong')
    source = sc.source
    settings = source.file('globalgamemanagers').objects.values()
    tags = source.read(next(o for o in settings if o.type.name == 'TagManager'))['tags']
    gravity = source.read(next(o for o in settings if o.type.name == 'Physics2DSettings'))['m_Gravity']
    tag = sc.gos[gid]['m_Tag'] - 20000
    checks = _actions(states['Fling?'], 'StringCompare')
    if (not variables['Fling On Start'] or variables['PD Bool Name'] != 'gotCharm_3'
            or not 0 <= tag < len(tags) or tags[tag] != 'Extra Tag'
            or not any(_value(c['compareTo']) == tags[tag] and c['equalEvent'] == 'GRUB' for c in checks)):
        raise ValueError('Grubsong no longer chooses Fling Grub')
    fling = _one(states['Fling Grub'], 'FlingObject')
    scale = _value(_one(states['Fling?'], 'SetGravity2dScale')['gravityScale'])
    stop = _one(states['In Air'], 'FloatCompare')
    data = states['Land']['actionData']
    actions = [n.split('.')[-1] for n, on in zip(data['actionNames'], data['actionEnabled']) if on]
    if ([_value(fling[k]) for k in ('speedMin', 'speedMax', 'angleMin', 'angleMax')] != [20, 20, 75, 110]
            or abs(gravity['y'] * scale + 51) > 1e-5 or gravity['x'] or _value(stop['float2']) != 1
            or stop['lessThan'] != 'STOPPED' or actions != ['SetVelocity2d', 'StopParticleEmitter']):
        raise ValueError('Grubsong flight changed')
    parts = {t: v for _, t, v in _component_records(sc, gid)}
    box, bounce = parts['BoxCollider2D'], parts['ObjectBounce']
    m = source.read(source.ref(sc.file, box['m_Material']))
    matrix = sc.world(sc.go_transform[gid])
    if (box['m_IsTrigger'] or any(box['m_Offset'].values()) or parts['Rigidbody2D']['m_LinearDamping']
            or [round(abs(matrix[i][i]) * box['m_Size'][k] * 32768) for i, k in enumerate('xy')] != [17203] * 2
            or m['bounciness'] or round(m['friction'] * 65536) != 13107
            or (bounce['m_Enabled'], bounce['bounceFactor'], bounce['speedThreshold']) != (1, 0.5, 1)):
        raise ValueError('Grubsong contact changed')


def _item_grant(sc, item_name, loose):
    """A reward's item under `Loose Rewards`: its Grant and its message line."""
    from items import _shiny_grant
    from pickups import _name
    kids = _kids(sc, loose)
    if item_name not in kids:
        raise ValueError(f'Loose Rewards has no {item_name}')
    gid = kids[item_name]
    fsms = {t['fsm']['name']: t['fsm'] for _c, (typ, t) in sc.objects.items()
            if typ == 'PlayMakerFSM' and t['m_GameObject']['m_PathID'] == gid}
    if 'Heart Container Control' in fsms:
        return ('mask_shard', 0), ''
    fsm = fsms['Shiny Control']
    grant = _shiny_grant(fsm, _variables(fsm))
    route, state = grant['route'], grant.get('state', '')
    ui = language.sheet(sc.source, 'UI')
    if route == 'charm' and grant.get('charm_id'):
        kind = ('charm', grant['charm_id'])
    elif route == 'trinket' and state.startswith('Trink '):
        kind = ('trinket', grant['trinket_num'])
    elif route == 'trinket' and state == 'Egg':
        kind = ('rancid_egg', 0)
    elif route == 'trinket' and state == 'Ore':
        if [w['field'] for w in grant['writes'] if w['field']] != ['ore']:
            raise ValueError(f'the Ore state writes {grant["writes"]}')
        state_ = next(s for s in fsm['states'] if s['name'] == 'Ore')
        keys = [_scalar(a['convName']) for a in _actions(state_, 'GetLanguageString')]
        if len(keys) != 1 or keys[0] not in ui:
            raise ValueError(f'Ore names {keys}')
        return ('trinket', grant['trinket_num']), ascii_text(ui[keys[0]])
    else:
        raise ValueError(f'{item_name} grants {grant}, which the port has no Grant for')
    return kind, _name(fsm, kind, ui)


HOME_BEHAVIOUR = 'GrubBGControl'
HOME_CLIPS = ('Home Bounce', 'Home Wave')


def _home_contract(source):
    """`GrubBGControl`'s IL, as the module doc reads it."""
    from inspect_il import inspect
    text = inspect(source.directory / 'Managed/Assembly-CSharp.dll', [HOME_BEHAVIOUR, '<Idle>d__10', '<Wave>d__11'])

    def body(name):
        parts = [p for p in text.split('\n\n') if p.startswith(name + ' ')]
        if len(parts) != 1:
            raise ValueError(f'{name}: {len(parts)} bodies')
        return parts[0]

    def ops(name):
        return [line[5:].split(None, 1) + [''] for line in body(name).split('\n')[1:]]

    def has(name, *sequence):
        flat = [f'{op} {arg}'.strip() for op, arg, *_ in ops(name)]
        at = 0
        for want in sequence:
            while at < len(flat) and flat[at] != want:
                at += 1
            if at == len(flat):
                raise ValueError(f'{name} no longer runs {want!r} in order ({sequence})')
            at += 1

    # Start: grubNumber > grubsCollected deactivates it, else Idle and the wave trigger.
    has(f'{HOME_BEHAVIOUR}::Start', "ldstr 'grubsCollected'", 'callvirt GetPlayerDataInt', 'ldfld grubNumber',
        'ldloc.0 None', 'ble.s 50', 'ldc.i4.0 None', 'callvirt SetActive', 'call Idle', 'call StartCoroutine',
        'ldfld waveRegion', 'callvirt add_OnTriggerEntered')
    # The trigger: a wave only when none runs.
    has(f'{HOME_BEHAVIOUR}::<Start>b__9_0', 'ldfld waveRoutine', 'brtrue.s 27', 'call Wave', 'call StartCoroutine',
        'stfld waveRoutine')
    has('<Idle>d__10::MoveNext', "ldstr 'Home Bounce'", 'callvirt Play', 'ldc.r4 3.0', 'ldc.r4 10.0', 'call Range',
        'ldflda idleSounds', 'call SpawnAndPlayOneShot')
    has('<Wave>d__11::MoveNext', 'ldfld idleRoutine', 'call StopCoroutine', 'ldflda waveSounds',
        'call SpawnAndPlayOneShot', "ldstr 'Home Wave'", 'call PlayAnimWait', 'ldnull None', 'stfld waveRoutine',
        'call Idle', 'call StartCoroutine', 'stfld idleRoutine')


def home_sources(sc):
    """Every `GrubBGControl` home of the scene, by grubNumber: where it sits, its scale and its wave box."""
    from props import _box_world
    found = [(c, t) for c, (typ, t) in sc.objects.items() if typ == HOME_BEHAVIOUR]
    homes, library, collection = {}, set(), set()
    for _cid, control in found:
        gid = control['m_GameObject']['m_PathID']

        def one(kind, owner=gid):
            hits = [t for _c, (typ, t) in sc.objects.items()
                    if typ == kind and t.get('m_GameObject', {}).get('m_PathID') == owner]
            if len(hits) != 1:
                raise ValueError(f'{sc.gos[owner]["m_Name"]} carries {len(hits)} {kind}')
            return hits[0]
        if not sc.active(gid) or not control['m_Enabled']:
            raise ValueError(f'{sc.gos[gid]["m_Name"]} starts switched off; GrubBGControl.Start would not run')
        number = control['grubNumber']
        if not isinstance(number, int) or number <= 0 or number in homes:
            raise ValueError(f'grubNumber {number!r} of {sc.gos[gid]["m_Name"]}')
        hide = one('DeactivateIfPlayerdataTrue')
        if hide.get('boolName') != 'fatGrubKing':
            raise ValueError(f'{sc.gos[gid]["m_Name"]} hides on {hide.get("boolName")!r}')
        sprite, animator = one('tk2dSprite'), one('tk2dSpriteAnimator')
        library.add(sc.source.sid(sc.source.ref(sc.file, animator['library'])))
        collection.add(sc.source.sid(sc.source.ref(sc.file, sprite['collection'])))
        if any(abs(sprite['_scale'][k] - 1) > 1e-6 for k in 'xy'):
            raise ValueError(f'{sc.gos[gid]["m_Name"]} scales its sprite')
        # Most homes are turned a few degrees (up to about 8) and scaled a little unevenly. The guest draws an
        # upright rectangle, so each axis keeps its own length and the turn is dropped; a larger turn is refused.
        import math
        matrix = sc.world(sc.go_transform[gid])
        sx, sy = math.hypot(matrix[0][0], matrix[1][0]), math.hypot(matrix[0][1], matrix[1][1])
        det = matrix[0][0] * matrix[1][1] - matrix[0][1] * matrix[1][0]
        turn = math.degrees(math.atan2(matrix[1][0], abs(matrix[0][0])))
        if matrix[1][1] <= 0 or abs(turn) > 10 or not sx or not sy:
            raise ValueError(f'{sc.gos[gid]["m_Name"]} is turned {turn:.1f} degrees or flipped on y')
        region = control['waveRegion']['m_PathID']
        if not region or region not in sc.objects:
            raise ValueError(f'{sc.gos[gid]["m_Name"]} has no wave region')
        region_go = sc.objects[region][1]['m_GameObject']['m_PathID']
        box = one('BoxCollider2D', region_go)
        if not box['m_IsTrigger'] or not box['m_Enabled']:
            raise ValueError(f'{sc.gos[gid]["m_Name"]}\'s wave region is not a trigger')
        x, y, z = sc.point(gid)
        # Some homes' `Wave Region` objects start switched off (nothing turns them on): those grubs never wave.
        homes[number] = {'number': number, 'name': sc.gos[gid]['m_Name'], 'position': [x, y], 'z': z,
                         'size': [sx, sy], 'mirrored': det < 0,
                         'wave': list(_box_world(sc, region_go, box)) if sc.active(region_go) else None}
    if found and (len(library) != 1 or len(collection) != 1):
        raise ValueError(f'the grub homes use more than one library or collection: {library} {collection}')
    return [homes[n] for n in sorted(homes)], (library.pop() if library else None)


def home_art(source, sc, atlas, frames, clips):
    """Append `Home Bounce` and `Home Wave` to a scene actor bank, or None for a scene without grub homes.

    The frames are sized for the home drawn largest (FOCAL/(z-CAM_Z) times its scale), on one palette."""
    from cook import FOCAL, CAM_Z, tk_sprite, guest_wrap
    homes, library_sid = home_sources(sc)
    if not homes:
        return None
    _home_contract(source)
    library_o = next(o for o in [source.ref(sc.file, t['library']) for _c, (typ, t) in sc.objects.items()
                                 if typ == 'tk2dSpriteAnimator'] if source.sid(o) == library_sid)
    library = source.read(library_o)
    scale = max(FOCAL / (h['z'] - CAM_Z) * max(h['size']) for h in homes)
    textures, collections, order, images = {}, {}, [], {}
    table = []
    for name in HOME_CLIPS:
        clip = next((c for c in library['clips'] if c['name'] == name), None)
        if clip is None:
            raise ValueError(f'the grub library has no {name!r}')
        keys = []
        for f in clip['frames']:
            co = source.ref(library_o.assets_file, f['spriteCollection'])
            key = (source.sid(co), f['spriteId'])
            if key not in images:
                if key[0] not in collections:
                    collections[key[0]] = source.read(co)
                im, box = tk_sprite(source, co.assets_file, collections[key[0]], f['spriteId'], textures)
                images[key] = (im, list(box))
                order.append(key)
            keys.append(key)
        table.append((name, clip, keys))
    firsts = atlas.add_frames_shared([(images[k][0], (images[k][1][2] - images[k][1][0]) * scale,
                                       (images[k][1][3] - images[k][1][1]) * scale) for k in order])
    texture = dict(zip(order, firsts))
    first_clip = len(clips)
    for name, clip, keys in table:
        start = len(frames)
        for key in keys:
            frames.append({'texture': texture[key], 'box': images[key][1], 'sprite': f'{key[0]}:{key[1]}', 'event': {}})
        clips.append({'name': f'{library_sid}/{name}', 'start': start, 'count': len(keys), 'fps': clip['fps'],
                      'wrap': guest_wrap(clip), 'loopStart': clip.get('loopStart', 0)})
    wave = table[1][1]
    ticks = len(wave['frames']) * TICKS / wave['fps']
    if ticks != int(ticks) or table[0][1]['wrapMode'] != 0 or wave['wrapMode'] != 2:
        raise ValueError('Home Bounce is no longer a loop, or Home Wave no longer plays once in whole ticks')
    return {'first_clip': first_clip, 'wave_ticks': int(ticks), 'scale': scale, 'images': len(order)}


def bind_home_art(record, clip_base):
    """One view's binding: the scene-wide clip indices of `Home Bounce` and `Home Wave`."""
    if record is None:
        return None
    return {'clips': [clip_base + record['first_clip'] + k for k in range(len(HOME_CLIPS))],
            'wave_ticks': record['wave_ticks']}


def _admitted_jars():
    """How many grub jars the port places (data/props.rs, written by hk-cook props before this runs)."""
    text = (ROOT / 'data/props.rs').read_text()
    count = len(re.findall(r'\bGrub\{scene:', text))
    if count == 0:
        raise ValueError('data/props.rs places no grub jar')
    return count


def _homes_rust(sc, regions, scene):
    from cook import FOCAL, CAM_Z
    rows = [r for r in regions['regions'] if r['scene_id'] == scene['scene_id']]
    bound = {json.dumps(r.get('grub_homes'), sort_keys=True) for r in rows}
    if len(bound) != 1 or rows[0].get('grub_homes') is None:
        raise ValueError(f'{SCENE}\'s views disagree on the grub home clips, or none carries them: {bound}')
    binding = rows[0]['grub_homes']
    homes, _ = home_sources(sc)
    jars = _admitted_jars()
    drawn = [h for h in homes if h['number'] <= jars]

    def home(h):
        scale = FOCAL / (h['z'] - CAM_Z)
        size = [round(scale * h['size'][0] * 4096) * (-1 if h['mirrored'] else 1), round(scale * h['size'][1] * 4096)]
        wave = 'Some([' + ','.join(str(q16(v)) for v in h['wave']) + '])' if h['wave'] else 'None'
        return (f'Home{{number:{h["number"]},position:[{q16(h["position"][0])},{q16(h["position"][1])}],'
                f'scale:{round(scale * 4096)},size:[{size[0]},{size[1]}],wave:{wave}}}')
    lines = ['/// The `Grub Saved N` homes a save can show (grubNumber up to the admitted grub jars), by number.',
             f'pub const HOME_COUNT:usize={len(drawn)};',
             f'pub static HOMES:[Home;HOME_COUNT]=[' + ','.join(home(h) for h in drawn) + '];',
             '/// `Home Bounce` and `Home Wave`: their clip indices in every view of the room (the scene actor bank).',
             f'pub const HOME_CLIPS:[u16;2]=[{binding["clips"][0]},{binding["clips"][1]}];',
             '/// `Home Wave` played once to its end (PlayAnimWait), in ticks.',
             f'pub const WAVE_TICKS:u16={binding["wave_ticks"]};']
    report = {'jars': jars, 'homes': len(homes), 'drawn': [h['number'] for h in drawn],
              'left_out': [h['number'] for h in homes if h['number'] > jars], 'binding': binding}
    return lines, report


def cook():
    source = Source()
    catalog = Catalog(source)
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    scene = next(s for s in regions['scenes'] if s['scene_name'] == SCENE)
    sc = Scene(source, catalog.files[SCENE])
    gid = next(g for g, go in sc.gos.items() if go['m_Name'] == OBJECT)
    fsm = _fsm_of(sc, gid, FSM)
    states = {s['name']: s for s in fsm['states']}
    _check(states, TRANSITIONS, FSM)
    king = _king(sc, source, states, gid)
    parent = fsm_variables(fsm)['Rewards Parent']['m_PathID']
    rewards_parent = _kids(sc, gid).get('Rewards Parent')
    if rewards_parent != parent:
        raise ValueError('Rewards Parent is no longer the Grub King\'s child')
    loose = [g for g, go in sc.gos.items() if go['m_Name'] == 'Loose Rewards']
    if len(loose) != 1:
        raise ValueError('expected one Loose Rewards')
    rewards, fling, origin = {}, None, None
    for name, kid in _kids(sc, parent).items():
        number = int(re.fullmatch(r'Reward (\d+)', name)[1])
        fsms = [t['fsm'] for _c, (typ, t) in sc.objects.items()
                if typ == 'PlayMakerFSM' and t['m_GameObject']['m_PathID'] == kid]
        if len(fsms) != 1:
            raise ValueError(f'{name} carries {len(fsms)} FSMs')
        f = fsms[0]
        if f['name'] == 'grub_reward_geo':
            geo = _geo_reward(f)
            shape = {k: geo[k] for k in ('weights', 'coins', 'speed', 'angle')}
            if fling not in (None, shape):
                raise ValueError(f'{name} flings differently from the others')
            fling = shape
            at = list(sc.point(kid)[:2])
            if origin not in (None, at[0]):
                raise ValueError(f'{name} stands apart from the other Geo rewards')
            origin = at[0]
            rewards[number] = ('geo', geo['geo'], at[1])
        elif f['name'] in ('grub_rewards_heartpiece', 'grub_rewards_shinyitem'):
            item = _variables(f).get('Piece Name') or _variables(f).get('Item Name')
            if number == 5:
                import math
                piece = _kids(sc, loose[0])[item]
                # Gift's cloud and trail originate at the reward, not the King.
                if (item != 'Heart Piece' or sc.sid(piece) != 'level68:381'
                        or math.ceil(math.dist(sc.point(kid), sc.point(piece)) * 60 / 12) != 93):
                    raise ValueError('Grubfather Reward 5 changed')
            if number == 10:
                _grubsong(sc, _kids(sc, loose[0])[item], f)
            rewards[number] = ('item',) + _item_grant(sc, item, loose[0])
        else:
            raise ValueError(f'{name} runs {f["name"]}')
    if sorted(rewards) != list(range(1, king['final'] + 1)):
        raise ValueError(f'rewards {sorted(rewards)} do not run 1 to {king["final"]}')

    if rewards[5] != ('item', ('mask_shard', 0), ''):
        raise ValueError('Grubfather Reward 5 is not the Heart Piece')
    if rewards[10][0:2] != ('item', ('charm', 3)):
        raise ValueError('Grubfather Reward 10 is not Grubsong')
    def rust_reward(r):
        if r[0] == 'geo':
            return f'Reward::Geo({r[1]},{q16(r[2])})'
        (kind, value), name = r[1], r[2]
        return f'Reward::Item({GRANTS[kind].format(value)},{json.dumps(name)})'

    lines = ['// Generated by host/grubfather.py from the local Windows source; no retail payload is embedded.',
             f'pub const GRUBFATHER_SCENE:usize={scene["scene_id"]};',
             f'pub const GRUBFATHER_SOURCE:u32={gid};',
             '/// `Beckon`\'s FloatInRange on the Knight\'s x (Q16 world units).',
             f'pub const BECKON_X:[i32;2]=[{q16(king["beckon"][0])},{q16(king["beckon"][1])}];',
             f'pub const CHEER_TICKS:u16={king["cheer"]};',
             f'pub const CHEER_PAUSE_TICKS:u16={king["cheer_pause"]};',
             f'pub const GIFT_TRIGGER_TICKS:u16={king["gift_trigger"]};',
             f'pub const GIFT_REST_TICKS:u16={king["gift_rest"]};',
             f'pub const RECOVER_PAUSE_TICKS:u16={king["recover_pause"]};',
             '/// The x every `grub_reward_geo` flings from (Q16 world units); each has its own y.',
             f'pub const REWARD_X:i32={q16(origin)};',
             '/// FlingObjectsFromGlobalPool: speed and angle ranges (Q16).',
             f'pub const REWARD_SPEED:[i32;2]=[{q16(fling["speed"][0])},{q16(fling["speed"][1])}];',
             f'pub const REWARD_ANGLE:[i32;2]=[{q16(fling["angle"][0])},{q16(fling["angle"][1])}];',
             '/// `Remaining?`\'s SendRandomEvent weights in percent, small, medium, large.',
             f'pub const DRAW_PERCENT:[u8;3]=[{",".join(map(str, fling["weights"]))}];',
             '/// What each draw pays: the coin values `Small`, `Med` and `Large` take off.',
             f'pub const COIN_VALUES:[u16;3]=[{",".join(map(str, fling["coins"]))}];',
             '/// `Reward 1` to `Reward N`, in order; `grubRewards` after the gift is the number.',
             f'pub static REWARDS:[Reward;{len(rewards)}]=[' + ','.join(rust_reward(rewards[n]) for n in sorted(rewards)) + '];']
    home_lines, homes = _homes_rust(sc, regions, scene)
    lines += home_lines
    OUTPUT.write_text('\n'.join(lines) + '\n')
    items = {n: [r[1][0], r[1][1], r[2]] for n, r in rewards.items() if r[0] == 'item'}
    dump(REPORT, {'format': 'HKGRUB01', 'scene': SCENE, 'scene_id': scene['scene_id'], 'source': gid,
                  'king': king, 'origin': origin, 'fling': fling,
                  'geo': {n: r[1:] for n, r in rewards.items() if r[0] == 'geo'}, 'items': items, 'homes': homes,
                  'sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
                  'not_reproduced': ['his voice (the dream dialogue)',
                                     'Fat (fatGrubKing has no producer in the port)', 'StoryRecord_visited',
                                     'the shinies are handed over at once rather than flung out of Loose Rewards',
                                     'the Heart Piece cloud and trail effects',
                                     'the dream dialogue',
                                     'the grub homes\' idle and wave sounds',
                                     'the grub homes past the admitted grub jars (they can never show)',
                                     'the grub homes are drawn over the background scenery rather than sorted into '
                                     'it at their depth']})
    print(f'Grubfather: {len(rewards)} rewards, {len(items)} items '
          f'({", ".join(f"{n}: {v[0]}" for n, v in sorted(items.items()))}); grub homes {homes["drawn"]} of '
          f'{homes["homes"]} ({homes["jars"]} jars admitted)', flush=True)


if __name__ == '__main__':
    cook()
