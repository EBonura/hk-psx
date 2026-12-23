"""The lifts of the admitted scenes (`Lift Control`), for shared/hk-sim/src/lift.rs and game/src/lift.rs.

shared/hk-sim/src/lift.rs documents the FSM. This reads every active placement, asserts the states, transitions and
actions that run it, and evaluates the numbers it acts on:

* `Init`'s float actions on its own variables (`Speed Down` = -`Speed`, and on the Mines lifts `Hero Mid Y` = the
  midpoint of `Bot Start Y` and `Top Start Y` where those actions are enabled), then the split its FloatCompare
  holds `Hero Y` against (a literal 12 in Room_Town_Stag_Station);
* `Up`'s and `Down`'s every-frame FloatCompare (lessThan / greaterThan TOUCHED): the call split;
* `Move Up` / `Move Down`: a per-second `Translate` in y by `Speed` / `Speed Down`, ended by the FloatCompare against
  `Top Start Y` / `Bot Start Y`; `Bob`'s and `Reached Top`'s `Wait`;
* the lift's own solid BoxCollider2D, and the `Head Checker` child's trigger when `Move Down` answers SEND COLLIDE;
* the SpriteRenderers under the child `Init` binds as `Sprites Folder`: the art that moves with it.

A placement whose FSM holds a `Check Active` state (a PlayerData gate before `Init`: Dirtmouth's `Mines Exit Lift`
waits for mineLiftOpened, which only Crystal Peak sets) is left out and reported: the cook keeps baking it where it
stands, as the source leaves it in `Inactive`.

The region cook (host/cook.py) puts each moving renderer into every view of its scene (`lift_renderers`), since the
lift travels between views; `cook` then joins the region report: per catalogue slot, the draws the guest hides and
draws again at the lift's height, and the cooked edges of its collider, which the guest excludes in favour of the
moving box. Regenerate with

    .venv/bin/python host/lift.py
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

FSM = 'Lift Control'
HEAD_FSM = 'Check Hero Head'
TICKS_PER_SECOND = 60
STATES = ('Init', 'Start Up', 'Start Down', 'Up', 'Down', 'Bob', 'Up or Down?', 'Move Up', 'Move Down',
          'Reached Top', 'Reached Bot')
# (state, event) -> state: the control flow shared/hk-sim/src/lift.rs runs.
FLOW = {('Init', 'START UP'): 'Start Up', ('Init', 'START DOWN'): 'Start Down',
        ('Start Up', 'FINISHED'): 'Up', ('Start Down', 'FINISHED'): 'Down',
        ('Up', 'TOUCHED'): 'Bob', ('Down', 'TOUCHED'): 'Bob', ('Bob', 'FINISHED'): 'Up or Down?',
        ('Up or Down?', 'MOVE UP'): 'Move Up', ('Up or Down?', 'MOVE DOWN'): 'Move Down',
        ('Move Up', 'DEST REACHED'): 'Reached Top', ('Move Down', 'DEST REACHED'): 'Reached Bot',
        ('Reached Top', 'FINISHED'): 'Up', ('Reached Bot', 'FINISHED'): 'Down'}
OUTPUT = ROOT / 'data/lift.rs'
REPORT = ROOT / '.hkpsx/lift.json'


class Refused(Exception):
    pass


def q16(value):
    return round(value * 65536)


def _components(sc, gid):
    from breakables import _components as components
    return list(components(sc, gid))


def _fsm(sc, gid, name):
    found = [t['fsm'] for _, k, t in _components(sc, gid) if k == 'PlayMakerFSM' and t['fsm']['name'] == name]
    return found[0] if len(found) == 1 else None


def _children(sc, gid):
    out = {}
    for ref in sc.transforms[sc.go_transform[gid]]['m_Children']:
        kid = sc.transforms[ref['m_PathID']]['m_GameObject']['m_PathID']
        out.setdefault(sc.gos[kid]['m_Name'], kid)
    return out


def _descendants(sc, gid):
    stack, out = [gid], []
    while stack:
        current = stack.pop()
        out.append(current)
        stack.extend(_children(sc, current).values())
    return out


def _word(field):
    """A compact scalar as ('var', name) or ('lit', value)."""
    if isinstance(field, dict) and 'useVariable' in field:
        return ('var', field['name']) if field['useVariable'] else ('lit', field.get('value'))
    return ('lit', field)


def _box(sc, gid, tree):
    off, size = tree['m_Offset'], tree['m_Size']
    corners = [sc.point(gid, off['x'] + dx, off['y'] + dy)[:2]
               for dx in (-size['x'] / 2, size['x'] / 2) for dy in (-size['y'] / 2, size['y'] / 2)]
    return [min(c[0] for c in corners), min(c[1] for c in corners),
            max(c[0] for c in corners), max(c[1] for c in corners)]


def _boxes(sc, gid, trigger):
    return [(sc.sid(i), t) for i, k, t in _components(sc, gid)
            if k == 'BoxCollider2D' and t['m_Enabled'] and bool(t['m_IsTrigger']) == trigger]


def _transitions(fsm):
    return {(s['name'], t['fsmEvent']['name']): t['toState'] for s in fsm['states'] for t in s['transitions']}


def _state_actions(fsm, name):
    """(action, fields) of one state's enabled actions in order, FsmGameObject fields decoded."""
    from focus import action_fields
    data = next(s for s in fsm['states'] if s['name'] == name)['actionData']
    return [(raw.rsplit('.', 1)[-1], action_fields(data, index, True))
            for index, raw in enumerate(data['actionNames']) if data['actionEnabled'][index]]


def placement(sc, gid, fsm):
    """One `Lift Control` placement as a record, or Refused with the reason."""
    from breakables import _fsm_variables
    names = {s['name'] for s in fsm['states']}
    if 'Check Active' in names:
        gate = [f for a, f in _state_actions(fsm, 'Check Active') if a == 'PlayerDataBoolTest']
        raise Refused('Check Active waits for PlayerData ' + ', '.join(_word(f['boolName'])[1] for f in gate))
    missing = [s for s in STATES if s not in names]
    if missing:
        raise Refused(f'states missing: {missing}')
    flow = _transitions(fsm)
    wrong = {k: v for k, v in FLOW.items() if flow.get(k) != v}
    if wrong:
        raise Refused(f'transitions differ: {wrong}')
    variables = {k: v for k, v in _fsm_variables(fsm).items() if isinstance(v, (int, float))}

    def value(field):
        kind, v = _word(field)
        if kind == 'var':
            if v not in variables:
                raise Refused(f'reads unknown float variable {v!r}')
            return float(variables[v])
        return float(v)

    def name(field):
        kind, v = _word(field)
        if kind != 'var':
            raise Refused(f'expected a variable, found {field}')
        return v
    # `Init`: its own float arithmetic, in order, then the split.
    split = None
    sprites = None
    for action, f in _state_actions(fsm, 'Init'):
        if action == 'SetFloatValue':
            variables[name(f['floatVariable'])] = value(f['floatValue'])
        elif action == 'FloatMultiply':
            variables[name(f['floatVariable'])] *= value(f['multiplyBy'])
        elif action == 'FloatSubtract':
            variables[name(f['floatVariable'])] -= value(f['subtract'])
        elif action == 'FloatAdd':
            variables[name(f['floatVariable'])] += value(f['add'])
        elif action == 'FloatCompare':
            if (name(f['float1']) != 'Hero Y' or _word(f['lessThan'])[1] != 'START DOWN'
                    or _word(f['greaterThan'])[1] != 'START UP'):
                raise Refused('Init no longer splits on Hero Y')
            split = value(f['float2'])
        elif action == 'FindChild' and _word(f.get('storeResult'))[1] == 'Sprites Folder':
            sprites = _word(f['childName'])[1]
    if split is None:
        raise Refused('Init holds no FloatCompare')
    bottom, top, speed = variables['Bot Start Y'], variables['Top Start Y'], variables['Speed']
    if variables.get('Speed Down') != -speed:
        raise Refused('Speed Down is not -Speed after Init')

    def compare(state, side):
        found = [f for a, f in _state_actions(fsm, state) if a == 'FloatCompare']
        if len(found) != 1 or name(found[0]['float1']) != 'Hero Y' or _word(found[0][side])[1] != 'TOUCHED':
            raise Refused(f'{state} no longer calls on Hero Y ({side})')
        if not any(a == 'Collision2dEvent' and _word(f['collideTag'])[1] == 'Player'
                   and _word(f['sendEvent'])[1] == 'TOUCHED' for a, f in _state_actions(fsm, state)):
            raise Refused(f'{state} no longer answers a Player contact')
        return value(found[0]['float2'])
    call_up, call_down = compare('Up', 'lessThan'), compare('Down', 'greaterThan')
    if call_up != call_down:
        raise Refused('Up and Down call on different splits')

    def translate(state, variable, end, side):
        moves = [f for a, f in _state_actions(fsm, state) if a == 'Translate']
        if (len(moves) != 1 or name(moves[0]['y']) != variable or not _word(moves[0]['perSecond'])[1]
                or _word(moves[0]['x'])[0] == 'lit' and _word(moves[0]['x'])[1]):
            raise Refused(f'{state} no longer translates by {variable} per second')
        ends = [f for a, f in _state_actions(fsm, state) if a == 'FloatCompare']
        if len(ends) != 1 or name(ends[0]['float2']) != end or _word(ends[0][side])[1] != 'DEST REACHED':
            raise Refused(f'{state} no longer stops at {end}')
    translate('Move Up', 'Speed', 'Top Start Y', 'greaterThan')
    translate('Move Down', 'Speed Down', 'Bot Start Y', 'lessThan')

    def wait(state):
        waits = [value(f['time']) for a, f in _state_actions(fsm, state) if a == 'Wait']
        if len(waits) != 1:
            raise Refused(f'{state} holds {len(waits)} waits')
        return round(waits[0] * TICKS_PER_SECOND)
    bob, settle = wait('Bob'), wait('Reached Top')
    if wait('Reached Bot') != settle:
        raise Refused('the two Reached states settle differently')
    # Lift::sprite_y samples the two moves in each direction, with the
    # authored ease order reversed at the top. Neither moves the collider.
    import struct
    from focus import action_fields
    from scene_triggers import _param
    for state in ('Bob', 'Reached Top', 'Reached Bot'):
        row = next(s for s in fsm['states'] if s['name'] == state)
        moves = []
        data = row['actionData']
        for index, action in enumerate(data['actionNames']):
            if not data['actionEnabled'][index] or action.rsplit('.', 1)[-1] != 'iTweenMoveBy':
                continue
            f = action_fields(data, index, True)
            def literal(key, fmt):
                slot = _param(data, index, key)
                pos = data['paramDataPos'][slot]
                return struct.unpack_from(fmt, bytes(data['byteData']), pos)
            x, y, z, variable = literal('vector', '<3f?')
            if (x or z or variable or literal('loopType', '<i')[0] or literal('space', '<i')[0]
                    or _word(f['gameObject']['gameObject']) != ('var', 'Sprites Folder')):
                raise Refused(f'{state} no longer moves the sprites vertically')
            moves.append((round(value(f['delay']) * TICKS_PER_SECOND),
                          round(value(f['time']) * TICKS_PER_SECOND),
                          q16(y), literal('easeType', '<i')[0]))
        expected = [(0, 9, 3932, 12), (9, 9, -3932, 13)] if state == 'Reached Top' else [
            (0, 9, -3932, 13), (9, 9, 3932, 12)]
        if sorted(moves) != expected:
            raise Refused(f'{state} lift movement changed: {moves}')
    solid = _boxes(sc, gid, trigger=False)
    if len(solid) != 1:
        raise Refused(f'{len(solid)} solid box colliders')
    collider_source, collider = solid[0]
    authored = sc.point(gid)[1]
    if abs(authored - bottom) > 1e-3 and abs(authored - top) > 1e-3:
        raise Refused(f'placed at y {authored:.3f}, neither floor')
    world = _box(sc, gid, collider)
    head = None
    children = _children(sc, gid)
    if flow.get(('Move Down', 'SEND COLLIDE')) == 'Move Up':
        checker = children.get('Head Checker')
        head_fsm = _fsm(sc, checker, HEAD_FSM) if checker is not None else None
        if head_fsm is None or not any(a == 'SendTrigger2DEvent' and _word(f['sendEvent'])[1] == 'SEND COLLIDE'
                                       for a, f in _state_actions(head_fsm, 'Init')):
            raise Refused('Move Down answers SEND COLLIDE but no Head Checker sends it')
        triggers = _boxes(sc, checker, trigger=True)
        if len(triggers) != 1:
            raise Refused('the Head Checker carries no single trigger box')
        head = _box(sc, checker, triggers[0][1])
    if sprites not in children:
        raise Refused(f'Init binds Sprites Folder to {sprites!r}, which is not a child')
    renderers, refused, cogs = [], [], {}
    for kid in _descendants(sc, children[sprites]):
        kinds = {k for _, k, _ in _components(sc, kid)}
        for i, k, t in _components(sc, kid):
            if k != 'SpriteRenderer' or not t['m_Enabled'] or not sc.active(kid):
                continue
            if 'MaskByYPos' in kinds:
                refused.append(sc.sid(i))
            else:
                renderers.append(sc.sid(i))
                rotors = [v['fsm'] for _, kind, v in _components(sc, kid)
                          if kind == 'PlayMakerFSM' and v['m_Enabled'] and v['fsm']['name'] == 'Rotate']
                if not rotors:
                    continue
                # Lift Control sends to BroadcastAll (PlayMaker Fsm.Event's
                # target 4). Both active components receive each event.
                direction = {'cog1': 1, 'cog2': -1}.get(sc.gos[kid]['m_Name'])
                if direction is None or len(rotors) != 2:
                    raise Refused('unexpected lift cog controllers')
                for rotor in rotors:
                    transitions = _transitions(rotor)
                    for state, sign in [('Moving Up', direction), ('Moving Down', -direction)]:
                        actions = [f for a, f in _state_actions(rotor, state) if a == 'Rotate']
                        if (transitions.get(('Idle', state.upper())) != state
                                or transitions.get((state, 'STOP MOVING')) != 'Idle'
                                or len(actions) != 1 or _word(actions[0]['zAngle']) != ('lit', sign * 360)
                                or not all(actions[0][flag] for flag in ('perSecond', 'everyFrame', 'fixedUpdate'))):
                            raise Refused('lift cog movement changed')
                cogs[sc.sid(i)] = (direction, *sc.point(kid)[:2])
    if cogs:
        for state, event in [('Move Up', 'MOVING UP'), ('Move Down', 'MOVING DOWN'),
                             ('Reached Top', 'STOP MOVING'), ('Reached Bot', 'STOP MOVING')]:
            if not any(a == 'SendEventByName' and f['eventTarget']['target'] == 4
                       and _word(f['sendEvent']) == ('lit', event) for a, f in _state_actions(fsm, state)):
                raise Refused(f'{state} no longer broadcasts {event}')
    if refused:
        raise Refused(f'MaskByYPos renderers under the lift: {refused}')
    return {'game_object': sc.sid(gid), 'name': sc.gos[gid]['m_Name'], 'authored_y': authored,
            'bottom': bottom, 'top': top, 'start_split': split, 'call_split': call_up, 'speed': speed,
            'bob_ticks': bob, 'settle_ticks': settle, 'collider_source': collider_source,
            'collider': [world[0], world[1] - authored, world[2], world[3] - authored],
            'head': None if head is None else [head[0], head[1] - authored, head[2], head[3] - authored],
            'renderer_sources': renderers, 'cogs': cogs}


def scene_lifts(sc):
    """(records, refusals) for every active `Lift Control` of one parsed scene."""
    records, refusals = [], []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != 'PlayMakerFSM' or tree['fsm']['name'] != FSM:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        try:
            records.append(placement(sc, gid, tree['fsm']))
        except Refused as error:
            refusals.append({'game_object': sc.sid(gid), 'name': sc.gos[gid]['m_Name'], 'reason': str(error)})
    return records, refusals


def lift_renderers(sc):
    """The SpriteRenderer component ids host/cook.py forces into every view of this scene."""
    records, _ = scene_lifts(sc)
    return {int(source.split(':')[-1]) for r in records for source in r['renderer_sources']}


def lift_scenes(report):
    """(scene id, scene name, file) of the report's scenes whose file names the FSM, by a byte scan."""
    from source import Source
    from shops import _contains
    directory = Source().directory
    return [(s['scene_id'], s['scene_name'], s['file']) for s in report['scenes']
            if _contains(directory / s['file'], FSM.encode())]


def cook(report=None):
    from source import Source, dump
    from scene import Scene
    from battle_gates import edge_scratch_slots
    report = report or json.loads((ROOT / 'data/regions.json').read_text())
    source = Source()
    lifts, refusals = [], []
    for scene_id, scene_name, scene_file in lift_scenes(report):
        records, refused = scene_lifts(Scene(source, scene_file))
        for r in records:
            r.update(scene_id=scene_id, scene_name=scene_name)
        lifts.extend(records)
        refusals.extend(dict(r, scene=scene_name) for r in refused)
    budget = edge_scratch_slots()
    views = []
    cogs = [None] * len(lifts)
    for slot, region in enumerate(report['regions']):
        mine = [i for i, r in enumerate(lifts) if r['scene_id'] == region['scene_id']]
        if not mine:
            continue
        scene_json = json.loads((ROOT / f'data/regions/region-{region["chunk_id"]:03}/scene.json').read_text())
        draw_sources = [d['source'] for d in scene_json['draws']]
        for index in mine:
            lift = lifts[index]
            draws = [d for d, s in enumerate(draw_sources) if s in lift['renderer_sources']]
            # Moving draws retain their order. Certify the leading cogs in every
            # view so the game needs just one pivot table per lift.
            pivots = []
            for d in draws:
                cog = lift['cogs'].get(draw_sources[d])
                if cog is None:
                    break
                direction, x, y = cog
                points = scene_json['draws'][d]['points']
                r = x - points[0][0]
                if r <= 0 or len(points) != 4 or any(abs(p[0] - x - dx * r) > 1e-5
                                                    or abs(p[1] - y - dy * r) > 1e-5
                                                    for p, (dx, dy) in zip(points, ((-1, 1), (1, 1), (-1, -1), (1, -1)))):
                    raise ValueError(f'slot {slot}: cog is not a square centered on its pivot')
                pivots.append([q16(x), q16(y), direction * q16(r)])
            if len(pivots) != len(lift['cogs']) or cogs[index] not in (None, pivots):
                raise ValueError(f'slot {slot}: inconsistent lift cog order')
            cogs[index] = pivots
            edges = [e for e, s in enumerate(region['edge_sources']) if s == lift['collider_source']]
            if len(edges) > budget:
                raise ValueError(f'slot {slot}: {len(edges)} lift edges exceed the scripted scratch')
            if draws or edges:
                views.append((slot, index, draws, edges))
    out = ['// Generated by host/lift.py from the local Windows source and the region report.',
           'use hk_sim::lift::Spec;',
           '/// Every admitted `Lift Control`: its spec and the y the cook drew its art at.',
           'pub static LIFTS: &[(Spec, i32)] = &[']
    for r in lifts:
        q = lambda b: '[' + ', '.join(str(q16(v)) for v in b) + ']'
        out.append('    (Spec { scene: %d, bottom: %d, top: %d, start_split: %d, call_split: %d, step: %d, '
                   'bob_ticks: %d, settle_ticks: %d, collider: %s, head: %s }, %d),' % (
                       r['scene_id'], q16(r['bottom']), q16(r['top']), q16(r['start_split']), q16(r['call_split']),
                       round(r['speed'] * 65536 / TICKS_PER_SECOND), r['bob_ticks'], r['settle_ticks'],
                       q(r['collider']), 'None' if r['head'] is None else f'Some({q(r["head"])})',
                       q16(r['authored_y'])))
    out.append('];')
    out.append('/// Leading draws per lift: pivot x, y and radius signed by up direction.')
    out.append('pub static COGS: &[&[[i32; 3]]] = &[')
    for pivots in cogs:
        out.append(f'    &{pivots},')
    out.append('];')
    out.append('/// (catalogue slot, lift, its moving draws in that view, its cooked collider edges), by slot.')
    out.append('pub static VIEWS: &[(u16, u8, &[u16], &[u16])] = &[')
    for slot, index, draws, edges in views:
        out.append(f'    ({slot}, {index}, &[{", ".join(map(str, draws))}], &[{", ".join(map(str, edges))}]),')
    out.append('];')
    OUTPUT.write_text('\n'.join(out) + '\n')
    dump(REPORT, {'format': 'HKLIFT01', 'lifts': lifts, 'left_out': refusals,
                  'views': [{'slot': s, 'lift': i, 'draws': d, 'edges': e} for s, i, d, e in views],
                  'limitations': ['the chains and counterweight stay still '
                                  '(Chain Move, MoveLiftChain)',
                                  'the moving art is drawn over the scenery of its own pass, not at its depth',
                                  'Bob\'s one-shot and the travel loop are not played']})
    print(f'Lifts: {len(lifts)} ({", ".join(r["scene_name"] + " " + r["name"] for r in lifts)}), '
          f'{len(views)} view bindings, {len(refusals)} left out', flush=True)


if __name__ == '__main__':
    cook()
