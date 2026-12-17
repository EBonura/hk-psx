"""Switches, the gates they open, and the PlayerData observers that follow them.

One pass over the source scenes that turns every lever-and-gate pair into data the
engine already knows how to run: a scene state bit, the terrain edges that bit
lifts, and the draws it hides. Nothing here is keyed on a scene or object name.

The original
------------
A `Switch Control` FSM sits on an object with a nail-hit trigger. A hit plays its
`Hit` state (a wait), enters `Open`, and sends `ACTIVATE` to the GameObject its
`Target` variable points at; a switch that was hit before (its own
`PersistentBoolItem`, or the PlayerData bool named by its `Player Data` variable
when `SetPlayerData` is set) starts in `Activated` and sends `ACTIVATE AGAIN`
instead, so the gate is open on load. The target carries a gate FSM (`Pillar
Control`, `Gate`, `Gate Control`, `Mantis Gate`, `Toll Gate`) whose `ACTIVATE`
path ends in `SetCollider` false or `DestroySelf`. Separately, a collider object
may carry `DeactivateIfPlayerdataTrue(bool)`, which removes it on load once the
bool is set; Crossroads_33's `sliding_wall` is open for the Knight exactly when
Crossroads_06's switch has set `shamanPillar`.

The port
--------
`world::State` already keeps one persistent bit per scene state (`scene * 128 +
index`), lifts the terrain edges and hides the draws bound to a set bit
(`KIND_REMOTE_ART` carriers), and saves the bit as a `Kind::Breakable` item. So:

  * a switch is a bank breakable with flag 16 (`LEVER`): the nail sets its bit and
    nothing flies off it. Its index is taken from the top of the scene's range
    below the secrets (`LEVER_TOP`);
  * every gate collider and renderer it opens is a remote-art binding on that bit,
    in every view that holds an edge or a draw of it;
  * every `DeactivateIfPlayerdataTrue` collider object whose bool exactly one
    cooked switch sets is bound to that switch's bit, in whatever scene it is
    (the carrier's state base is the switch's scene).

A `VinePlatform` is the same pair folded into one object: a nail cut on its `Vine` child
(`VinePlatformCut`) sets a persistent bit; the hanging platform's collider and art go, and
the `Activated Plat` the platform falls onto, an inactive object the cook skips otherwise,
becomes solid and visible (`bit_enabled` tells the cook which inactive objects to bake). Its
edges are bound with `inverted`: present while the bit is SET.

A `toll switch` (Crossroads_03's `Toll Gate Switch`) is the same lever written another way:
its `Initiate` finds its gates by name (`FindGameObject`, into variables) rather than holding
them in a `Target` variable, `Open` sends them `OPEN`, and on a reload its `Activate` state
destroys them (`DestroyObject` on the same variables) instead of sending an event. The
variables are resolved to the one active object of that name, and the destroy is the reload
proof.

A gate no switch opens, a `Bone Gate` (Crossroads_ShamanTemple), keeps its own
`PersistentBoolItem` and opens on an `OPEN` another FSM sends it after finding it by name
(`Shaman Killed Blocker`'s `Open gate`). It is a link record like a toll's: a bit the nail
leaves alone, set by the guest module that plays the sender (`scripted_gate_records`).

A gate target whose FSM is not one of the gate families (slide floors, doors,
lifts, bells, stompers) is not opened: it is counted in the report by family so
what is left for later areas is known. The cook never guesses: a target is bound
only after its `ACTIVATE` path is walked and found to remove its own collider.

The region cook reads gate art and soft terrain here. The postpass in
`host/regions.py` assigns state indices and binds views to those same gates.
"""
import heapq
from collections import Counter
from pathlib import Path

import language

from breakables import _components, _state_actions as _authored_actions, collider_polygons, TERRAIN_LAYER

SWITCH_FSM = 'Switch Control'
# Every lever FSM this pass reads as a switch: `Switch Control` and Crossroads_03's `toll switch`.
SWITCH_FSMS = (SWITCH_FSM, 'toll switch')
TOLL_MACHINE_FSM = 'Toll Machine'
TOLL_GATE_FSM = 'Toll Gate'
BONE_GATE_FSM = 'Bone Gate'
# No family-wide admission. Only the Mound route has an earned receiver test
# and controller traversal past the planks, east climb and Elder Baldur.
SCRIPTED_GATES_ADMITTED = False
GATE_FAMILIES = ('Pillar Control', 'Gate', 'Gate Control', 'Mantis Gate', 'Toll Gate', BONE_GATE_FSM)
# A switch whose reload state destroys its gates sends them no event: this stands in the reload
# events for that destroy, which is proof enough that the gate is gone on load.
DESTROYED_ON_RELOAD = '(DestroyObject)'
# The event a scripted gate opens on, and the reload transition a switch's `Initiate` takes.
OPEN_EVENT = 'OPEN'
ACTIVATED_EVENT = 'ACTIVATED'
OBSERVER_COMPONENT = 'DeactivateIfPlayerdataTrue'
HIT_EVENT = 'NAIL HIT'
LEVER_FLAG = 16
# Secrets number their states from 127 down and hold at most 8 (game/src/secret_breaks.rs).
LEVER_TOP = 119
STATES_PER_SCENE = 128
TICKS_PER_SECOND = 60
# A tk2dSprite is drawn by the cook as one scenery draw whose source is the sprite component
# (`tk2d_art`); a MeshRenderer or SpriteRenderer is its own draw source.
RENDERER_TYPES = ('MeshRenderer', 'SpriteRenderer', 'tk2dSprite')


class Refused(Exception):
    """A switch, target or observer this pass does not run, with the reason."""


def _file(sc):
    return Path(sc.file.name).name


def _state_actions(fsm, name):
    """A state's enabled actions, or none for a name the FSM does not hold exactly once."""
    try:
        return _authored_actions(fsm, name)
    except ValueError:
        return []


def _transitions(fsm):
    """(state name or None for global, event, target state) for every transition."""
    for transition in fsm.get('globalTransitions', []):
        yield None, transition['fsmEvent']['name'], transition['toState']
    for state in fsm['states']:
        for transition in state.get('transitions', []):
            yield state['name'], transition['fsmEvent']['name'], transition['toState']


def _state_wait(fsm, name):
    """Seconds the longest literal `Wait` in one state holds it."""
    longest = 0.0
    for action, fields in _state_actions(fsm, name):
        if action == 'Wait':
            time = fields.get('time')
            if isinstance(time, dict) and not time.get('useVariable'):
                longest = max(longest, float(time.get('value', 0.0)))
    return longest


def _removes_collider(fsm, name):
    """Whether a state turns its own collider off or destroys its own object."""
    for action, fields in _state_actions(fsm, name):
        if action == 'DestroySelf':
            return True
        if action == 'SetCollider':
            target = fields.get('gameObject')
            active = fields.get('active')
            if (isinstance(target, dict) and target.get('ownerOption') == 0
                    and isinstance(active, dict) and not active.get('useVariable')
                    and not active.get('value')):
                return True
    return False


def delay_to(fsm, events, reached, extra=None):
    """Seconds of `Wait` between receiving one of `events` and a state `reached` accepts.

    Each transition on an event is an entry point (a gate FSM takes `ACTIVATE` from its
    resting state to play the opening and again from `Init` to open at once on a reload);
    the answer is the longest entry's, which is the live one, and None when no entry
    reaches such a state. The walk follows every authored transition (an FSM's whole
    control flow once globals are included) and charges a state the longest wait it
    holds before it leaves, plus `extra(name)` seconds when given (a clip it waits out).
    """
    names = {state['name'] for state in fsm['states']}
    edges = {}
    entries = []
    for origin, event, target in _transitions(fsm):
        if target in names:
            edges.setdefault(origin, []).append(target)
            if event in events:
                entries.append(target)
    answers = []
    for entry in entries:
        queue = [(0.0, entry)]
        seen = set()
        while queue:
            cost, name = heapq.heappop(queue)
            if name in seen:
                continue
            seen.add(name)
            if reached(name):
                answers.append(cost)
                break
            cost += _state_wait(fsm, name) + (extra(name) if extra else 0.0)
            for target in edges.get(name, []):
                heapq.heappush(queue, (cost, target))
    return max(answers) if answers else None


def _fsm_object_variables(fsm):
    """FSM GameObject variables that point at an object of the same scene file."""
    variables = {}
    for variable in fsm['variables'].get('gameObjectVariables', []):
        pointer = variable.get('value')
        if isinstance(pointer, dict) and pointer.get('m_PathID') and not pointer.get('m_FileID'):
            variables[variable['name']] = pointer['m_PathID']
    return variables


def _fsm_scalars(fsm):
    values = {}
    for group in fsm['variables'].values():
        if isinstance(group, list):
            for variable in group:
                if isinstance(variable, dict) and 'name' in variable and 'value' in variable \
                        and not isinstance(variable['value'], dict):
                    values[variable['name']] = variable['value']
    return values


def _fsms(sc, gid):
    return [(index, tree['fsm']) for index, kind, tree in _components(sc, gid)
            if kind == 'PlayMakerFSM']


def _persistence(sc, gid):
    return [{'dont_save': bool(tree['dontSave']), 'semi_persistent': bool(tree['semiPersistent'])}
            for _, kind, tree in _components(sc, gid) if kind == 'PersistentBoolItem']


def _colliders(sc, gid, solid):
    """(source id, type, tree) of the enabled colliders, solid ones or triggers."""
    return [(sc.sid(index), kind, tree) for index, kind, tree in _components(sc, gid)
            if kind.endswith('Collider2D') and tree['m_Enabled'] and bool(tree['m_IsTrigger']) != solid]


def _box(polygons):
    points = [p for polygon in polygons for p in polygon]
    return [min(p[0] for p in points), min(p[1] for p in points),
            max(p[0] for p in points), max(p[1] for p in points)]


def _object_actions(fsm, name):
    """(action, fields) of one state's enabled actions, FsmGameObject fields decoded (FindChild's storeResult)."""
    from focus import action_fields
    states = [state for state in fsm['states'] if state['name'] == name]
    if len(states) != 1:
        return []
    data = states[0]['actionData']
    return [(raw.rsplit('.', 1)[-1], action_fields(data, index, True))
            for index, raw in enumerate(data['actionNames']) if data['actionEnabled'][index]]


def _scalar(field):
    return field.get('value') if isinstance(field, dict) and not field.get('useVariable') else None


def child_collider_gate(sc, gid, fsm, live_events, sets_playerdata):
    """A target whose own FSM opens it by deactivating a child that holds its solid collider, or None.

    Room_Town_Stag_Station's `Station Door` (FSM `Control`): `Init` binds its `Roof Collider` child with FindChild and
    tests PlayerData openedTownBuilding, going to `Opened` (which turns that child off) when it is set; `Idle` answers
    ACTIVATE with `Activate Pause` (a wait) and `Activate`, which turns it off. It is such a gate exactly when the bool
    its `Init` reads is the one its switch sets (`SetPlayerData`), so a reload opens it the way the switch's bit does.
    """
    children = {}
    for action, fields in _object_actions(fsm, 'Init'):
        if action == 'FindChild':
            stored = fields.get('storeResult')
            if isinstance(stored, dict) and stored.get('useVariable'):
                children[stored['name']] = _scalar(fields.get('childName'))
    kids = {}
    for ref in sc.transforms[sc.go_transform[gid]]['m_Children']:
        kid = sc.transforms[ref['m_PathID']]['m_GameObject']['m_PathID']
        kids.setdefault(sc.gos[kid]['m_Name'], kid)

    def turned_off(name):
        """The solid colliders of the bound child a state deactivates, or []."""
        found = []
        for action, fields in _object_actions(fsm, name):
            owner = fields.get('gameObject', {}).get('gameObject', {}) if action == 'ActivateGameObject' else {}
            if isinstance(owner, dict) and owner.get('useVariable') and _scalar(fields.get('activate')) is False:
                child = kids.get(children.get(owner['name']))
                if child is not None:
                    found.extend(source for source, _, _ in _colliders(sc, child, solid=True))
        return found
    seconds = delay_to(fsm, live_events, lambda name: bool(turned_off(name)))
    if seconds is None or not sets_playerdata:
        return None
    tests = [(fields, turned_off(fields.get('isTrue') and _transition(fsm, 'Init', fields['isTrue'])))
             for action, fields in _object_actions(fsm, 'Init') if action == 'PlayerDataBoolTest']
    reload = [colliders for fields, colliders in tests
              if _scalar(fields.get('boolName')) == sets_playerdata and colliders]
    live = sorted({c for name in {s['name'] for s in fsm['states']} for c in turned_off(name)})
    if len(reload) != 1 or sorted(set(reload[0])) != live:
        return None
    return {'game_object': f'{_file(sc)}:{gid}', 'name': sc.gos[gid]['m_Name'],
            'family': f'{fsm["name"]} (child collider)', 'collider_sources': live,
            'renderer_sources': [], 'delay_ticks': round(seconds * TICKS_PER_SECOND)}


def _transition(fsm, state, event):
    if isinstance(event, dict):
        event = _scalar(event)
    for s in fsm['states']:
        if s['name'] == state:
            for t in s['transitions']:
                if t['fsmEvent']['name'] == event:
                    return t['toState']
    return None


def gate_target(sc, gid, live_events, reload_events, sets_playerdata):
    """One switch target as a gate: its solid colliders, renderers and opening delay.

    Raises Refused with the family name when the object is not a collider gate.
    """
    gate_fsms = [(index, fsm) for index, fsm in _fsms(sc, gid) if fsm['name'] in GATE_FAMILIES]
    if not gate_fsms:
        found = [g for g in (child_collider_gate(sc, gid, fsm, live_events, sets_playerdata)
                             for _, fsm in _fsms(sc, gid)) if g]
        if len(found) == 1:
            return found[0]
    if len(gate_fsms) != 1:
        names = sorted({fsm['name'] for _, fsm in _fsms(sc, gid)}) or ['(no FSM)']
        raise Refused('family:' + '+'.join(names))
    _, fsm = gate_fsms[0]
    seconds = delay_to(fsm, live_events, lambda name: _removes_collider(fsm, name))
    # On a reload the switch re-sends `ACTIVATE AGAIN`, which the gate answers by opening at once
    # or, for a gate that keeps its own PersistentBoolItem (`Pillar Control`), ignores because it
    # reads its own bool in `Init`; either way it ends open.
    # (or by `DeactivateIfPlayerdataTrue` on the switch's own PlayerData bool). A `toll switch`
    # destroys its gates on a reload (DESTROYED_ON_RELOAD), which ends them open as surely.
    kept = DESTROYED_ON_RELOAD in reload_events or any(kind == 'PersistentBoolItem' or (
        kind == OBSERVER_COMPONENT and sets_playerdata and tree['boolName'] == sets_playerdata)
        for _, kind, tree in _components(sc, gid))
    if seconds is None or not (kept or delay_to(
            fsm, reload_events, lambda name: _removes_collider(fsm, name)) is not None):
        raise Refused(f'family:{fsm["name"]} (its {sorted(live_events)} / {sorted(reload_events)} '
                      'do not remove its collider)')
    colliders = [source for source, _, _ in _colliders(sc, gid, solid=True)]
    renderers = [sc.sid(index) for index, kind, tree in _components(sc, gid)
                 if kind in RENDERER_TYPES and tree['m_Enabled']]
    if not colliders:
        raise Refused(f'family:{fsm["name"]} (no solid collider)')
    return {'game_object': f'{_file(sc)}:{gid}', 'name': sc.gos[gid]['m_Name'],
            'family': fsm['name'], 'collider_sources': colliders,
            'renderer_sources': renderers, 'delay_ticks': round(seconds * TICKS_PER_SECOND)}


def _named_object(sc, name):
    """The one active GameObject called `name` (what `GameObject.Find` returns), or None when there is not exactly one."""
    found = [gid for gid, go in sc.gos.items() if go['m_Name'] == name and sc.active(gid)]
    return found[0] if len(found) == 1 else None


def found_by_name(sc, fsm, state):
    """{variable: GameObject} that one state's `FindGameObject` actions store, by a literal name.

    PlayMaker's FindGameObject with the tag `Untagged` is `GameObject.Find(objectName)`: the
    active object of that name. A name that is not exactly one active object of the scene is left
    out, so nothing is bound to a guess. A search by tag (the camera's) is not an object of the scene.
    """
    found = {}
    if sc is None:
        return found
    for action, fields in _object_actions(fsm, state):
        if action != 'FindGameObject':
            continue
        name, tag, store = _scalar(fields.get('objectName')), _scalar(fields.get('withTag')), fields.get('store')
        if not name or tag != 'Untagged' or not (isinstance(store, dict) and store.get('useVariable')):
            continue
        gid = _named_object(sc, name)
        if gid is not None:
            found[store['name']] = gid
    return found


def open_targets(fsm, sc=None):
    """{object pointer: (events `Open` sends it on a hit, events the reload state sends it)}.

    The pointers are the FSM's GameObject variables that hold an object of the scene, and (given
    the scene) the ones `Initiate` fills by `FindGameObject`. The reload state is `Activated`, and
    whatever `Initiate` goes to on `ACTIVATED` (a `toll switch`'s `Activate`); a `DestroyObject`
    there on a target's variable counts as its reload event (DESTROYED_ON_RELOAD).
    """
    variables = _fsm_object_variables(fsm)
    variables.update(found_by_name(sc, fsm, 'Initiate'))
    targets = {}
    reload_states = ['Activated']
    on_load = _transition(fsm, 'Initiate', ACTIVATED_EVENT)
    if on_load and on_load not in reload_states:
        reload_states.append(on_load)
    for state, slot in [('Open', 0)] + [(name, 1) for name in reload_states]:
        for action, fields in _state_actions(fsm, state):
            if action != 'SendEventByName':
                continue
            event = fields.get('sendEvent')
            owner = fields.get('eventTarget', {}).get('gameObject', {}).get('gameObject', {})
            pointer = variables.get(owner.get('name')) if isinstance(owner, dict) else None
            if pointer is not None and isinstance(event, dict) and event.get('value'):
                targets.setdefault(pointer, (set(), set()))[slot].add(event['value'])
    for state in reload_states[1:]:
        for action, fields in _object_actions(fsm, state):
            owner = fields.get('gameObject') if action == 'DestroyObject' else None
            if isinstance(owner, dict) and owner.get('useVariable') and owner.get('name') in variables:
                targets.setdefault(variables[owner['name']], (set(), set()))[1].add(DESTROYED_ON_RELOAD)
    return {p: events for p, events in targets.items() if events[0] and events[1]}


def tk2d_art(sc):
    """Draw sources (tk2dSprite ids) of the idle art of every switch and gate the scene binds.

    The cook draws each as one scenery draw (host/cook.py `tk2d_wall_draw`). A gate's draw is
    bound off by its switch's bit; the switch's own stays. Neither plays its animation: the
    pillar's shake and sink and the switch's activated frame are not drawn.
    """
    found = []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != 'PlayMakerFSM' or tree['fsm']['name'] not in SWITCH_FSMS:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        scalars = _fsm_scalars(tree['fsm'])
        sets = scalars.get('Player Data') if scalars.get('SetPlayerData') else None
        gates = []
        for pointer, (live, reload) in open_targets(tree['fsm'], sc).items():
            if pointer in sc.gos and sc.active(pointer):
                try:
                    gate_target(sc, pointer, live, reload, sets)
                except Refused:
                    continue
                gates.append(pointer)
        for under in [gid, *gates]:
            found.extend(sc.sid(i) for i, k, t in _components(sc, under) if k == 'tk2dSprite')
    found.extend(toll_art(sc))
    for record in admitted_scripted_gates(sc):
        gid = int(record['game_object'].split(':')[1])
        found.extend(sc.sid(i) for i, k, t in _components(sc, gid) if k == 'tk2dSprite')
    return sorted(set(found))


def switch_record(sc, index, fsm, refusals):
    """The record of one `Switch Control` or `toll switch`, or a Refused."""
    gid = _components_gid(sc, index)
    states = {state['name'] for state in fsm['states']}
    if not {'Initiate', 'Idle', 'Hit', 'Open'} <= states:
        raise Refused('switch states are not Initiate, Idle, Hit, Open')
    targets = open_targets(fsm, sc)
    if not targets:
        raise Refused('switch sends no event to an object of its scene')
    scalars = _fsm_scalars(fsm)
    sets = scalars.get('Player Data') if scalars.get('SetPlayerData') else None
    # The targets are judged first so a switch this pass cannot run still counts its
    # gates' families in the report.
    gates = []
    for pointer, (live, reload) in sorted(targets.items()):
        if pointer not in sc.gos or not sc.active(pointer):
            refusals.append({'switch': f'{_file(sc)}:{index}', 'reason': 'target is not an active object'})
            continue
        try:
            gates.append(gate_target(sc, pointer, live, reload, sets))
        except Refused as error:
            refusals.append({'switch': f'{_file(sc)}:{index}', 'reason': str(error),
                             'target': sc.gos[pointer]['m_Name']})
    tags = [fields.get('collideTag') for action, fields in _state_actions(fsm, 'Idle')
            if action == 'Trigger2dEvent']
    if not any(isinstance(t, dict) and t.get('value') == 'Nail Attack' for t in tags):
        raise Refused('switch variant: no Nail Attack trigger (ReceivedDamage lever)')
    triggers = _colliders(sc, gid, solid=False)
    if not triggers:
        raise Refused('switch has no trigger collider')
    polygons = [polygon for _, kind, tree in triggers
                for polygon in collider_polygons(sc, gid, kind, tree)]
    hit_seconds = delay_to(fsm, (HIT_EVENT,), lambda name: name == 'Open')
    return {'source': f'{_file(sc)}:{index}', 'game_object': f'{_file(sc)}:{gid}',
            'name': sc.gos[gid]['m_Name'], 'box': _box(polygons),
            'hit_polygons': polygons, 'persistence': _persistence(sc, gid) or [
                {'dont_save': True, 'semi_persistent': False}],
            'sets_playerdata': sets, 'hit_delay_ticks': round((hit_seconds or 0.0) * TICKS_PER_SECOND),
            'gates': gates}


TOLL_OPEN_EVENT = 'TOLL GATE OPEN'
TOLL_REOPEN_EVENT = 'TOLL GATE OPENED'
# Yes: `Pause Before Box Drop` waits 0.5 s, `Box Disappear Anim` 3.0 s, then `Open Gates` broadcasts.
TOLL_WAIT_STATES = ('Pause Before Box Drop', 'Box Disappear Anim')


def _literal_wait(fsm, name):
    """Seconds of the one enabled literal `Wait` of state `name` (0 when it has none), or None.

    The source's `Box Disappear Anim` holds a 3 s `Wait` that is disabled in the placed instances: that state
    lasts the hero's `Box_disappear` clip, which is not modelled (the gates open 0.5 s after Yes).
    """
    from focus import action_parameters
    state = next((s for s in fsm['states'] if s['name'] == name), None)
    if state is None:
        return None
    data = state['actionData']
    waits = [dict(action_parameters(data, i)).get('time') for i, n in enumerate(data['actionNames'])
             if n.endswith('Wait') and data['actionEnabled'][i]]
    if not waits:
        return 0.0
    if len(waits) != 1 or not isinstance(waits[0], dict) or waits[0].get('useVariable'):
        return None
    return float(waits[0]['value'])


def _fsm_strings(fsm):
    return {v['name']: v['value'] for v in fsm['variables']['stringVariables']}


def _toll_objects(sc):
    """([(component index, GameObject, FSM)] of the active Toll Machines, [GameObject] of the active Toll Gates)."""
    machines = []
    gates = []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != 'PlayMakerFSM':
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        if tree['fsm']['name'] == TOLL_MACHINE_FSM:
            machines.append((index, gid, tree['fsm']))
        elif tree['fsm']['name'] == TOLL_GATE_FSM:
            gates.append(gid)
    return machines, gates


def toll_art(sc):
    """Draw sources (tk2dSprite ids) of the idle art of a scene's Toll Machines and Toll Gates.

    A machine is its own sprite and the `Front` strip of its base (not the `Prompt Marker`'s, which the guest
    draws itself); a gate is its one sprite, bound off by the toll bit like any gate's art. None of them plays
    its clip: the machine's glow and the gate's opening are not drawn. A scene with machines and no gates
    (Crossroads_49b's lift) has no toll record and no art here.
    """
    machines, gates = _toll_objects(sc)
    if not machines or not gates:
        return []
    found = []
    for _, gid, _ in machines:
        for under in [gid, *_descendants(sc, gid)]:
            if sc.gos[under]['m_Name'] != 'Prompt Marker':
                found.extend(sc.sid(i) for i, k, t in _components(sc, under) if k == 'tk2dSprite')
    for gid in gates:
        found.extend(sc.sid(i) for i, k, t in _components(sc, gid) if k == 'tk2dSprite')
    return found


def toll_record(sc, source, info):
    """The toll machines of one scene and the gates they open, as one link record, or None.

    A `Toll Machine` takes Geo at a Yes/No box and then broadcasts `TOLL GATE OPEN` to every FSM of
    the scene (`Open Gates`, event target 4); every `Toll Gate` answers by playing its open clip and
    destroying itself, and answers `TOLL GATE OPENED` (sent on load by a machine whose own persistent
    bool is set) by destroying itself at once. So all the machines of a scene share the one bit that
    removes all of its gates, and the port keeps one persistent bit for the group. The record is
    shaped like a switch's, with `toll` holding what the guest's module needs (host/tolls.py): per
    machine its range box (the trigger collider UP is answered in), its prompt marker, its price and its
    question. A scene with machines but no gate (the Toll Machine Lift of Crossroads_49b) has none.
    """
    machines, gates = _toll_objects(sc)
    if not machines or not gates:
        return None
    states = {s['name'] for _, _, fsm in machines for s in fsm['states']}
    if not {'Send Text', 'Yes', 'No', 'Open Gates', 'Activated?', *TOLL_WAIT_STATES} <= states:
        raise Refused('toll machine states are not the ones this pass walks')
    refusals = []
    bound = []
    for gid in sorted(gates):
        try:
            bound.append(gate_target(sc, gid, {TOLL_OPEN_EVENT}, {TOLL_REOPEN_EVENT}, None))
        except Refused as error:
            refusals.append({'switch': f'{_file(sc)}:{gid}', 'scene': info['scene_name'], 'reason': str(error),
                             'target': sc.gos[gid]['m_Name']})
    if refusals or not bound:
        raise Refused('toll gate this pass cannot open: ' + '; '.join(r['reason'] for r in refusals))
    prices = language.sheet(source, 'Prices')
    prompts = language.sheet(source, 'Prompts')
    waits = set()
    described = []
    for index, gid, fsm in machines:
        strings = _fsm_strings(fsm)
        triggers = _colliders(sc, gid, solid=False)
        if not triggers:
            raise Refused('toll machine has no range trigger')
        polygons = [polygon for _, k, tree in triggers for polygon in collider_polygons(sc, gid, k, tree)]
        marker = [m for m in _descendants(sc, gid) if sc.gos[m]['m_Name'] == 'Prompt Marker']
        if len(marker) != 1:
            raise Refused('toll machine without one Prompt Marker')
        x, y, _ = sc.point(marker[0])
        name = strings['Price String Name']
        wait = 0.0
        for state in TOLL_WAIT_STATES:
            seconds = _literal_wait(fsm, state)
            if seconds is None:
                raise Refused(f'toll machine {state} is not a plain wait')
            wait += seconds
        waits.add(round(wait, 3))
        described.append({
            'source': f'{_file(sc)}:{index}', 'game_object': f'{_file(sc)}:{gid}',
            'box': _box(polygons), 'polygons': polygons, 'marker': [x, y],
            'price': int(prices[name]), 'price_name': name,
            'question': prompts[strings['Prompt Convo']], 'question_key': strings['Prompt Convo'],
            'persistence': _persistence(sc, gid)})
    if len(waits) != 1:
        raise Refused('toll machines wait differently')
    first = described[0]
    polygons = [p for d in described for p in d['polygons']]
    return {'source': first['source'], 'game_object': first['game_object'], 'name': 'Toll Machine',
            'box': _box(polygons), 'hit_polygons': polygons,
            'persistence': first['persistence'] or [{'dont_save': True, 'semi_persistent': False}],
            'sets_playerdata': None, 'hit_delay_ticks': round(next(iter(waits)) * TICKS_PER_SECOND),
            'family': TOLL_MACHINE_FSM, 'toll': {'machines': described}, 'gates': bound}


def _components_gid(sc, index):
    return sc.objects[index][1]['m_GameObject']['m_PathID']


VINE_PLATFORM = 'VinePlatform'
VINE_CUT = 'VinePlatformCut'


def _descendants(sc, root):
    """Every GameObject under `root`, itself included."""
    children = {}
    for tid, tree in sc.transforms.items():
        children.setdefault(tree['m_Father']['m_PathID'], []).append(tid)
    stack = [sc.go_transform[root]]
    found = []
    while stack:
        tid = stack.pop()
        found.append(sc.transforms[tid]['m_GameObject']['m_PathID'])
        stack.extend(children.get(tid, []))
    return found


def _renderer_sources(sc, gids):
    return [sc.sid(index) for gid in gids for index, kind, tree in _components(sc, gid)
            if kind in RENDERER_TYPES and tree['m_Enabled']]


def vine_records(sc):
    """One record per `VinePlatform` of the scene, shaped like a switch with one gate.

    The cut is the `Vine` child's trigger (`VinePlatformCut`). While the bit is clear the
    hanging platform stands (its collider, its `Plat Sprite` and the vine sprites); once set
    it is gone, and the `Activated Plat` collider and sprite are there instead.
    """
    records = []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != VINE_PLATFORM:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        activated = tree['activatedSprite']['m_PathID']
        below = _descendants(sc, gid)
        cuts = [cut for under in below for _, cut_kind, cut in _components(sc, under) if cut_kind == VINE_CUT]
        if activated not in sc.gos or len(cuts) != 1:
            raise Refused('vine platform without exactly one cut and an Activated Plat')
        cut = cuts[0]
        cut_gid = cut['m_GameObject']['m_PathID']
        triggers = _colliders(sc, cut_gid, solid=False)
        if not triggers:
            raise Refused('vine cut has no trigger collider')
        polygons = [polygon for _, k, t in triggers for polygon in collider_polygons(sc, cut_gid, k, t)]
        sprites = cut['sprites']['m_PathID']
        vine_art = _descendants(sc, sprites) if sprites in sc.gos else []
        plat_art = [under for under in below if sc.gos[under]['m_Name'] == 'Plat Sprite']
        records.append({
            'source': f'{_file(sc)}:{index}', 'game_object': f'{_file(sc)}:{gid}',
            'name': sc.gos[gid]['m_Name'], 'box': _box(polygons), 'hit_polygons': polygons,
            'persistence': _persistence(sc, gid) or [{'dont_save': True, 'semi_persistent': False}],
            'sets_playerdata': None, 'hit_delay_ticks': 0, 'family': VINE_PLATFORM,
            'gates': [{
                'game_object': f'{_file(sc)}:{gid}', 'name': sc.gos[gid]['m_Name'], 'family': VINE_PLATFORM,
                'collider_sources': [source for source, _, _ in _colliders(sc, gid, solid=True)],
                # The hanging platform's art and the cut vine (not the stub the vine leaves).
                'renderer_sources': _renderer_sources(sc, plat_art + vine_art),
                'on_collider_sources': [source for source, _, _ in _colliders(sc, activated, solid=True)],
                'on_renderer_sources': _renderer_sources(sc, [activated]),
                'delay_ticks': 0}]})
    return records


def _clip_wait(sc, gid, fsm):
    """`extra` for delay_to: seconds a state waits out its own animation (`Tk2dWatchAnimationEvents` on the clip its
    `Tk2dPlayAnimation` plays, from the object's own tk2dSpriteAnimator library, played once)."""
    animators = [t for _, k, t in _components(sc, gid) if k == 'tk2dSpriteAnimator']

    def seconds(name):
        actions = _object_actions(fsm, name)
        if not any(action == 'Tk2dWatchAnimationEvents' for action, _ in actions):
            return 0.0
        clips = [_scalar(fields.get('clipName')) for action, fields in actions if action == 'Tk2dPlayAnimation']
        if len(clips) != 1 or len(animators) != 1:
            raise Refused(f'gate state {name} waits on an animation this pass cannot time')
        library = sc.source.read(sc.source.ref(sc.file, animators[0]['library']))
        clip = [c for c in library['clips'] if c['name'] == clips[0]]
        if len(clip) != 1 or clip[0]['wrapMode'] != 2 or clip[0]['fps'] <= 0:
            raise Refused(f'gate clip {clips[0]} is not one clip played once')
        return len(clip[0]['frames']) / clip[0]['fps']
    return seconds


def openers(sc, name, event):
    """(GameObject, FSM name, state) of every active FSM state that finds the object `name` by
    `FindGameObject` and sends it `event` (SendEventByName to the stored variable)."""
    found = []
    for _, (kind, tree) in sorted(sc.objects.items()):
        if kind != 'PlayMakerFSM':
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        fsm = tree['fsm']
        for state in fsm['states']:
            stored = {var for var, target in found_by_name(sc, fsm, state['name']).items()
                      if sc.gos[target]['m_Name'] == name}
            for action, fields in _object_actions(fsm, state['name']):
                owner = fields.get('eventTarget', {}).get('gameObject', {}) if action == 'SendEventByName' else {}
                owner = owner.get('gameObject', {}) if isinstance(owner, dict) else {}
                if (isinstance(owner, dict) and owner.get('useVariable') and owner.get('name') in stored
                        and _scalar(fields.get('sendEvent')) == event):
                    found.append((gid, fsm['name'], state['name']))
    return sorted(set(found))


def scripted_gate_records(sc):
    """One record per `Bone Gate` of the scene: a gate no switch opens, shaped like a toll's.

    Crossroads_ShamanTemple's `Bone Gate` starts shut; its `Idle` answers `OPEN` with `Open Audio` (a 0.7 s
    wait), `Open Anim` (its `Bone Gate Open` clip, waited out) and `Deactivate` (collider and mesh off); its own
    `PersistentBoolItem` keeps `Activated`, which sends it straight to `Deactivate` on a reload. The `OPEN` comes
    from the one FSM state that finds the gate by name (`openers`): `Shaman Killed Blocker`'s `Open gate`. So the
    record is a bit the nail leaves alone (a toll's flag), set after the gate's own opening by the guest module that
    plays that sender (game/src/shaman.rs); `opener` names it so that module's cook can check it is the one it plays.
    A gate with no single sender is refused.
    """
    records = []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != 'PlayMakerFSM' or tree['fsm']['name'] != BONE_GATE_FSM:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid):
            continue
        name = sc.gos[gid]['m_Name']
        if _named_object(sc, name) != gid:
            raise Refused(f'scripted gate {name} is not the one active object of its name')
        senders = openers(sc, name, OPEN_EVENT)
        if len(senders) != 1:
            raise Refused(f'scripted gate {name} has {len(senders)} senders of {OPEN_EVENT}')
        if not _persistence(sc, gid):
            raise Refused(f'scripted gate {name} keeps no PersistentBoolItem')
        gate = gate_target(sc, gid, {OPEN_EVENT}, set(), None)
        fsm = tree['fsm']
        seconds = delay_to(fsm, {OPEN_EVENT}, lambda state: _removes_collider(fsm, state), _clip_wait(sc, gid, fsm))
        gate['delay_ticks'] = round(seconds * TICKS_PER_SECOND)
        solid = _colliders(sc, gid, solid=True)
        polygons = [polygon for _, k, t in solid for polygon in collider_polygons(sc, gid, k, t)]
        sender, sender_fsm, sender_state = senders[0]
        records.append({
            'source': f'{_file(sc)}:{index}', 'game_object': f'{_file(sc)}:{gid}', 'name': name,
            'box': _box(polygons), 'hit_polygons': polygons, 'persistence': _persistence(sc, gid),
            'sets_playerdata': None, 'hit_delay_ticks': 0, 'family': BONE_GATE_FSM,
            'opener': {'game_object': f'{_file(sc)}:{sender}', 'name': sc.gos[sender]['m_Name'],
                       'fsm': sender_fsm, 'state': sender_state},
            'gates': [gate]})
    return records


def check_mound_gate(record):
    """A different sender, slab or reset policy needs its own traversal proof."""
    gate, = record['gates']
    if (record['source'] != 'level76:14163' or record['game_object'] != 'level76:2144'
            or gate['game_object'] != record['game_object'] or gate['name'] != BONE_GATE_FSM
            or record['opener'] != {'game_object': 'level76:2861', 'name': 'Shaman Killed Blocker',
                                    'fsm': 'Conversation Control', 'state': 'Open gate'}
            or record['persistence'] != [{'dont_save': False, 'semi_persistent': False}]
            or record['hit_delay_ticks'] != 0 or gate['delay_ticks'] != 62
            or gate['collider_sources'] != ['level76:9288']
            or gate['renderer_sources'] != ['level76:8707', 'level76:13919']
            or [round(x, 4) for x in record['box']] != [41.9693, 6.8598, 42.8042, 10.9878]):
        raise ValueError('the Mound Bone Gate no longer matches its checked sender, slab or opening')


def admitted_scripted_gates(sc):
    """Use the identical source decision for the idle art, soft terrain and persistent link."""
    if _file(sc) != 'level76':
        return []
    record, = scripted_gate_records(sc)
    check_mound_gate(record)
    return [record]


def scripted_gate_gids(sc):
    """GameObjects of the scene's scripted gates. A `Bone Gate` is on the Soft Terrain layer (25), which the cook
    bakes only for the gates it is told about (host/cook.py `soft_gates`); its edges are then bound to its bit."""
    return {int(record['game_object'].split(':')[1]) for record in admitted_scripted_gates(sc)}


def bit_enabled(sc):
    """(GameObject ids, renderer ids) the scene leaves inactive that a persistent bit turns on.

    The cook bakes these colliders as terrain and draws these renderers although the object
    is inactive on load: the `Activated Plat` of a vine platform. Their edges are bound as
    `inverted`, so they are blank until the bit is set.
    """
    gids = set()
    renderers = set()
    for kind, tree in sc.objects.values():
        if kind == VINE_PLATFORM and tree['activatedSprite']['m_PathID'] in sc.gos:
            gid = tree['activatedSprite']['m_PathID']
            gids.add(gid)
            renderers.update(i for i, k, t in _components(sc, gid) if k in RENDERER_TYPES)
    return gids, renderers


def observers(sc):
    """Solid collider objects that a PlayerData bool removes: (bool, record)."""
    found = []
    for index, (kind, tree) in sorted(sc.objects.items()):
        if kind != OBSERVER_COMPONENT:
            continue
        gid = tree['m_GameObject']['m_PathID']
        if gid not in sc.gos or not sc.active(gid) or sc.gos[gid]['m_Layer'] != TERRAIN_LAYER:
            continue
        colliders = [source for source, _, _ in _colliders(sc, gid, solid=True)]
        if colliders:
            found.append((tree['boolName'], {
                'game_object': f'{_file(sc)}:{gid}', 'name': sc.gos[gid]['m_Name'],
                'collider_sources': colliders,
                'renderer_sources': [sc.sid(i) for i, k, t in _components(sc, gid)
                                     if k in RENDERER_TYPES and t['m_Enabled']]}))
    return found


def _free_states(report, scene_id):
    used = set()
    for row in report['regions']:
        if row['scene_id'] == scene_id:
            used.update(b['state_index'] for b in row.get('breakables', []))
            used.update(b['state_index'] for b in row.get('secrets', []))
    return [i for i in range(LEVER_TOP, -1, -1) if i not in used]


def postpack_links(report, source, scenes=None):
    """Find every switch, gate and PlayerData observer of the cooked scenes into `report['links']`."""
    from scene import Scene
    scenes = scenes if scenes is not None else {}
    links = []
    refusals = []
    pending = []
    for info in report['scenes']:
        sid = info['scene_id']
        if sid not in scenes:
            scenes[sid] = Scene(source, info['file'])
        sc = scenes[sid]
        for index, (kind, tree) in sorted(sc.objects.items()):
            if kind != 'PlayMakerFSM' or tree['fsm']['name'] not in SWITCH_FSMS:
                continue
            gid = tree['m_GameObject']['m_PathID']
            if gid not in sc.gos or not sc.active(gid):
                continue
            try:
                record = switch_record(sc, index, tree['fsm'], refusals)
            except Refused as error:
                refusals.append({'switch': f'{_file(sc)}:{index}', 'scene': info['scene_name'],
                                 'reason': str(error)})
                continue
            if not record['gates']:
                continue
            record.update(scene_id=sid, scene_name=info['scene_name'])
            for gate in record['gates']:
                gate['scene_id'] = sid
            pending.append(record)
        try:
            toll = toll_record(sc, source, info)
        except Refused as error:
            toll = None
            refusals.append({'switch': f'{_file(sc)}:toll', 'scene': info['scene_name'], 'reason': str(error)})
        if toll is not None:
            toll.update(scene_id=sid, scene_name=info['scene_name'])
            for gate in toll['gates']:
                gate['scene_id'] = sid
            pending.append(toll)
        try:
            vines = vine_records(sc)
        except Refused as error:
            vines = []
            refusals.append({'switch': f'{_file(sc)}:vine', 'scene': info['scene_name'], 'reason': str(error)})
        for record in vines:
            record.update(scene_id=sid, scene_name=info['scene_name'])
            record['gates'][0]['scene_id'] = sid
            pending.append(record)
        for record in admitted_scripted_gates(sc):
            record.update(scene_id=sid, scene_name=info['scene_name'])
            record['gates'][0]['scene_id'] = sid
            pending.append(record)
    by_scene = Counter()
    for record in pending:
        free = _free_states(report, record['scene_id'])
        taken = by_scene[record['scene_id']]
        if taken >= len(free):
            raise ValueError(f'scene {record["scene_name"]} has no free state for a switch')
        record['state_index'] = free[taken]
        by_scene[record['scene_id']] += 1
        links.append(record)
    setters = {}
    for record in links:
        if record['sets_playerdata']:
            setters.setdefault(record['sets_playerdata'], []).append(record)
    observed = []
    unbound = Counter()
    for info in report['scenes']:
        for name, observer in observers(scenes[info['scene_id']]):
            owners = setters.get(name, [])
            if len(owners) == 1:
                observer.update(scene_id=info['scene_id'], bool=name,
                                state_scene=owners[0]['scene_id'],
                                state_index=owners[0]['state_index'], owner=owners[0]['source'])
                observed.append(observer)
            else:
                unbound[name] += 1
    report['links'] = links
    report['link_observers'] = observed
    others = (VINE_PLATFORM, TOLL_MACHINE_FSM, BONE_GATE_FSM)
    report['link_policy'] = {
        'switches': sum(1 for r in links if r.get('family') not in others),
        'toll_machines': sum(len(r['toll']['machines']) for r in links if r.get('family') == TOLL_MACHINE_FSM),
        'vine_platforms': sum(1 for r in links if r.get('family') == VINE_PLATFORM),
        'gates': sum(len(r['gates']) for r in links if r.get('family') not in others),
        'toll_gates': sum(len(r['gates']) for r in links if r.get('family') == TOLL_MACHINE_FSM),
        'scripted_gates': sum(1 for r in links if r.get('family') == BONE_GATE_FSM),
        'observers': len(observed),
        'refused_targets_by_family': dict(sorted(Counter(
            r['reason'] for r in refusals if 'target' in r).items())),
        'refused_switches': [r for r in refusals if 'target' not in r],
        'observers_without_a_cooked_setter': dict(sorted(unbound.items())),
        'scope': 'Switch Control and toll switch + collider gates (Pillar Control, Gate, Gate Control, Mantis Gate, '
                 'Toll Gate), the Mound Bone Gate opened by the Shaman, and DeactivateIfPlayerdataTrue colliders whose '
                 'bool one switch sets',
    }


def bindings_for(report, region, draw_sources, edge_sources):
    """(lever objects, remote-art bindings) one view carries for the report's links."""
    scene = region['scene_id']
    x0, y0, x1, y1 = region['activation_bounds']
    levers = []
    bindings = []

    def bind(owner, state_scene, state_index, target):
        def draws(key):
            return [i for i, source in enumerate(draw_sources) if source in target.get(key, [])]

        def edges(key):
            return [i for i, source in enumerate(edge_sources) if source in target.get(key, [])]
        off, on, gone, back = (draws('renderer_sources'), draws('on_renderer_sources'),
                               edges('collider_sources'), edges('on_collider_sources'))
        base = {'kind': 'breakable', 'owner_source': owner, 'state_index': state_index,
                'state_scene': state_scene}
        if off or on or gone:
            bindings.append(dict(base, off_draws=off, on_draws=on, edge_indices=gone))
        if back:
            # Present while the bit is SET: the carrier of these entries is inverted.
            bindings.append(dict(base, off_draws=[], on_draws=[], edge_indices=back, inverted=True))

    for link in report.get('links', []):
        if link['scene_id'] == scene:
            box = link['box']
            if not (box[2] < x0 - 2 or box[0] > x1 + 2 or box[3] < y0 - 2 or box[1] > y1 + 2):
                levers.append(dict({key: link[key] for key in (
                    'source', 'name', 'box', 'hit_polygons', 'persistence', 'state_index')},
                    # The source's `Hit` wait, then the longest of its gates' own opening.
                    open_ticks=link['hit_delay_ticks'] + max(g['delay_ticks'] for g in link['gates']),
                    # A bit the nail leaves alone (flag 32): a toll's, paid at its machine, and a scripted
                    # gate's, set by the guest module that plays its sender.
                    toll=link.get('family') in (TOLL_MACHINE_FSM, BONE_GATE_FSM)))
        for gate in link['gates']:
            if gate['scene_id'] == scene:
                bind(link['source'], link['scene_id'], link['state_index'], gate)
    for observer in report.get('link_observers', []):
        if observer['scene_id'] == scene:
            bind(observer['owner'], observer['state_scene'], observer['state_index'], observer)
    return levers, bindings
