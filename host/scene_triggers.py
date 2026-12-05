"""Scripted trigger boxes and one-shot HUD overlays, as one guest table.

Each row is a trigger box in a scene the guest tests against the Knight's body
(game/src/scene_triggers.rs). The kinds, each read from the source and refused
when its shape is not the one written down here:

* `Remind` FSMs (Tutorial_01 `Attack Reminder`, `Jump Reminder`, `Interact
  Reminder`; Town `Interact Reminder`). `Idle` waits for `Trigger2dEvent ENTER`
  and the state that sends `REMINDER <X>` to the HUD's `Control Reminder Display`
  (resources.assets) is reached either at once (with the send's own delay: the
  attack reminder's 4 s) or through a `Check` state that waits inside the box and
  goes back to `Idle` on `EXIT` (the jump reminder's 4 s). The interact reminders
  carry a `PersistentBoolItem` with an `Activated` variable the send sets, and a
  `Pause` start state that sets `Activated` when a PlayerData bool is already set
  (`visitedDirtmouth`, `metElderbug`). Town's also goes `Inert` while an area title
  is up (`BIG TITLE START`) and back to `Idle` 3.5 s after it ends.
* `RespawnTrigger` components (Town `Death Respawn Trigger`, `... 1`):
  `OnTriggerEnter2D` from the hero calls `PlayerData.SetBenchRespawn(marker,
  scene, respawnType)` unless `singleUse` and its FSM's `Activated` is set, then
  sets `Activated` (a PersistentBoolItem). Type 0 wakes on the ground at the marker,
  type 1 asleep on the bench there.
* Elderbug's two `Detect Hero` ranges (Town `Elderbug/Ranges`): `Turn Range`
  turns him to the Knight (`In` plays `Turn Left`, `Out` `Turn Right`, the clips
  host/npc_sources.py cooks into his turn slots) and calls out once
  (`elderbugFirstCall`), `Call Range`
  sets PlayerData `elderbug` to 1 and reaches out when the Knight walks past him
  before they have met.

Beside the rows: every RestBench's `Prompt Marker` point (its `Bench Control`
`In Range` raises `ShowPromptMarker` with the label `Rest` there), and the opening
gameplay credits over Tutorial_01 (`Credits` / `tutorial_credits`, an Animator
that fades seven TextMeshPro lines in and out once, keyed on PlayerData
`openingCreditsPlayed`), as cards with their fade times.

Writes data/scene_triggers.rs and .hkpsx/scene-triggers.json.
"""
import json
import re
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

ONE = 65536
TICKS = 60

# The HUD reminders the display knows (`Control Reminder Display` `Idle` transitions), numbered as
# game/src/reminder.rs numbers them.
REMINDERS = {'REMINDER ATTACK': 1, 'REMINDER JUMP': 2, 'REMINDER INTERACT': 3, 'REMINDER FOCUS': 4,
             'REMINDER LOOK DOWN': 5}
KIND_REMIND, KIND_RESPAWN, KIND_TURN, KIND_CALL = 1, 2, 3, 4
# Remind flags.
DWELL, PERSIST, HOLD_AFTER_TITLE = 1, 2, 4
# Respawn flags.
SINGLE_USE, FACING_RIGHT = 1, 2
# Gate kinds (game/src/scene_triggers.rs `Gate`).
GATE_NONE, GATE_FIELD, GATE_VISITED, GATE_MET_ELDERBUG = 0, 1, 2, 3
CREDITS_SCENE = 'Tutorial_01'


def _q(v):
    return round(v * ONE)


def _plain(v):
    return v['value'] if isinstance(v, dict) and 'value' in v and not v.get('useVariable') else v


def _actions(state):
    from focus import action_fields
    d = state['actionData']
    return [(n.rsplit('.', 1)[-1], action_fields(d, i)) for i, n in enumerate(d['actionNames']) if d['actionEnabled'][i]]


def _trigger_box(sc, gid):
    from breakables import _components, collider_polygons
    boxes = [(t, c) for _i, t, c in _components(sc, gid) if t.endswith('Collider2D') and c['m_Enabled'] and c['m_IsTrigger']]
    if len(boxes) != 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]}: {len(boxes)} trigger colliders, not one')
    points = [p for poly in collider_polygons(sc, gid, *boxes[0]) for p in poly]
    return [min(p[0] for p in points), min(p[1] for p in points), max(p[0] for p in points), max(p[1] for p in points)]


def _gate(name):
    """A PlayerData bool as the guest can test it."""
    from npc_dialogue import port_fields, VISITED_AREAS
    if name == 'metElderbug':
        return (GATE_MET_ELDERBUG, 0)
    if name in VISITED_AREAS:
        return (GATE_VISITED, VISITED_AREAS[name])
    text = (ROOT / 'game/src/player_data.rs').read_text()
    names = re.findall(r'"([^"]+)"', re.search(r'pub const NAMES: \[&str; COUNT\] = \[(.*?)\];', text, re.S).group(1))
    if name in port_fields():
        return (GATE_FIELD, names.index(name))
    raise ValueError(f'reminder gate {name!r} is no field the port keeps')


def remind(sc, gid, fsm, variables):
    """One `Remind` FSM as a row, or ValueError."""
    states = {s['name']: s for s in fsm['states']}
    idle = states.get('Idle')
    enter = [t['toState'] for t in idle['transitions'] if t['fsmEvent']['name'] == 'ENTER'] if idle else []
    if len(enter) != 1:
        raise ValueError('no Idle ENTER transition')
    sends = [(name, a) for name, st in states.items() for kind, a in _actions(st)
             if kind == 'SendEventByName' and str(_plain(a['sendEvent'])).startswith('REMINDER ')]
    if len(sends) != 1:
        raise ValueError(f'{len(sends)} REMINDER sends')
    send_state, send = sends[0]
    event = _plain(send['sendEvent'])
    if event not in REMINDERS:
        raise ValueError(f'unknown reminder {event}')
    flags, delay, dwell = 0, round(float(_plain(send['delay'])) * TICKS), 0
    if enter[0] != send_state:
        check = states[enter[0]]
        waits = [a for k, a in _actions(check) if k == 'Wait']
        exits = [t['toState'] for t in check['transitions'] if t['fsmEvent']['name'] == 'EXIT']
        to_send = [t['toState'] for t in check['transitions'] if t['toState'] == send_state]
        if len(waits) != 1 or exits != ['Idle'] or not to_send:
            raise ValueError(f'{enter[0]} is not a dwell check')
        flags |= DWELL
        dwell = round(float(_plain(waits[0]['time'])) * TICKS)
    if [t for t in states[send_state]['transitions']]:
        raise ValueError('the send state is not terminal')
    persistent = any(t == 'PersistentBoolItem' for _i, t, _c in __import__('breakables')._components(sc, gid))
    gate = (GATE_NONE, 0)
    title_wait = 0
    if 'Activated' in variables:
        if not persistent:
            raise ValueError('Activated without a PersistentBoolItem')
        sets = [a for k, a in _actions(states[send_state]) if k == 'SetBoolValue']
        if not sets:
            raise ValueError('the send does not set Activated')
        flags |= PERSIST
        if fsm['startState'] != 'Pause':
            raise ValueError(f'persistent reminder starts in {fsm["startState"]!r}')
        reads = [a for k, a in _actions(states['Pause']) if k == 'GetPlayerDataBool']
        if len(reads) != 1:
            raise ValueError('Pause reads no single PlayerData bool')
        gate = _gate(_plain(reads[0]['boolName']))
        if 'Inert' in states:
            wait_state = [t['toState'] for t in states['Inert']['transitions'] if t['fsmEvent']['name'] == 'BIG TITLE END']
            if len(wait_state) != 1:
                raise ValueError('Inert does not wait for BIG TITLE END')
            waits = [a for k, a in _actions(states[wait_state[0]]) if k == 'Wait']
            flags |= HOLD_AFTER_TITLE
            title_wait = round(float(_plain(waits[0]['time'])) * TICKS)
    elif fsm['startState'] != 'Idle':
        raise ValueError(f'reminder starts in {fsm["startState"]!r}')
    return {'kind': KIND_REMIND, 'bounds': _trigger_box(sc, gid), 'a': REMINDERS[event],
            'b': delay if not flags & DWELL else dwell, 'c': flags | (title_wait << 8),
            'gate': gate, 'event': event, 'persistent': bool(flags & PERSIST)}


def respawn(sc, gid, tree, scene_id, scene_file, regions):
    from breakables import _local_id
    from world import entry_ground_y, locate_region
    marker_type, marker = sc.objects[_local_id(tree['respawnMarker'])]
    if marker_type != 'RespawnMarker':
        raise ValueError('respawnMarker is not a RespawnMarker')
    mgid = _local_id(marker['m_GameObject'])
    x, y = sc.point(mgid)[:2]
    # `HeroController.Respawn` stands him on the ground under the marker as a gate arrival does.
    ground = entry_ground_y(scene_file, x, y)
    if ground is None:
        raise ValueError('no ground under the respawn marker')
    region = locate_region(regions, scene_id, (x, y))
    if region is None:
        raise ValueError('no region holds the respawn marker')
    kind = tree['respawnType']
    if kind not in (0, 1):
        raise ValueError(f'respawnType {kind}')
    flags = (SINGLE_USE if tree['singleUse'] else 0) | (FACING_RIGHT if marker['respawnFacingRight'] else 0)
    return {'kind': KIND_RESPAWN, 'bounds': _trigger_box(sc, gid), 'a': _q(x), 'b': _q(ground),
            'c': kind | flags << 1 | region << 8, 'gate': (GATE_NONE, 0), 'marker': [x, ground],
            'type': kind, 'region': region, 'persistent': bool(tree['singleUse'])}


def elderbug_ranges(sc, npc_gid):
    """Elderbug's Turn Range and Call Range rows, checked against the FSMs they run."""
    import npcs
    rows = []
    kids = {sc.gos[g]['m_Name']: g for g in npcs._descendants(sc, npc_gid)}
    for name, kind, clips in (('Turn Range', KIND_TURN, ('Turn Right', 'Turn Left')),
                              ('Call Range', KIND_CALL, ('Reach To Idle', 'Reach'))):
        gid = kids.get(name)
        if gid is None or not sc.active(gid):
            raise ValueError(f'Elderbug has no active {name}')
        fsm = npcs._fsms(sc, gid)['Detect Hero'][1]
        states = {s['name']: s for s in fsm['states']}
        played = tuple(next(_plain(a['clipName']) for k, a in _actions(states[s]) if k == 'Tk2dPlayAnimation')
                       for s in ('Out', 'In'))
        if played != clips:
            raise ValueError(f'{name} plays {played}, not {clips}')
        text = json.dumps(fsm['states'])
        need = ('elderbugFirstCall', 'visitedCrossroads') if kind == KIND_TURN else ('elderbug', 'metElderbug', 'visitedCrossroads')
        if any(n not in text for n in need):
            raise ValueError(f'{name} no longer reads {need}')
        # The Turn Range row carries the NPC it turns (`a`, the object id world::Npc keys him by, so the guest draws
        # the pose on that NPC only) and his x (`b`), which Conversation Control's `Check Direction 2` measures the
        # Knight against as the talk ends.
        a, b = (npc_gid, _q(sc.point(npc_gid)[0])) if kind == KIND_TURN else (0, 0)
        rows.append({'kind': kind, 'bounds': _trigger_box(sc, gid), 'a': a, 'b': b, 'c': 0, 'gate': (GATE_NONE, 0),
                     'name': name, 'persistent': False})
    # As a talk ends `Check Direction 2` faces him to the Knight: `Face Right` plays `Idle`, `Face Left` plays `Turn Left`
    # from frame 4, its loop section's start (game/src/scene_triggers.rs `turn_pose`).
    states = {s['name']: s for s in npcs._fsms(sc, npc_gid)['Conversation Control'][1]['states']}
    face = {s: [(k, _plain(a.get('clipName', a.get('frame')))) for k, a in _actions(states[s])
                if k in ('Tk2dPlayAnimation', 'Tk2dPlayFrame')] for s in ('Face Right', 'Face Left')}
    if face != {'Face Right': [('Tk2dPlayAnimation', 'Idle')],
                'Face Left': [('Tk2dPlayAnimation', 'Turn Left'), ('Tk2dPlayFrame', 4)]}:
        raise ValueError(f'Elderbug faces the Knight with {face}')
    return rows


def bench_markers(sc, scene_id):
    import npcs
    out = []
    for _sid, (typ, tree) in sorted(sc.objects.items()):
        if typ != 'RestBench':
            continue
        gid = tree['m_GameObject']['m_PathID']
        if not sc.active(gid):
            continue
        kids = [g for g in npcs._descendants(sc, gid) if sc.gos[g]['m_Name'] == 'Prompt Marker']
        if len(kids) != 1:
            raise ValueError(f'bench {sc.gos[gid]["m_Name"]} has {len(kids)} Prompt Markers')
        x, y = sc.point(gid)[:2]
        mx, my = sc.point(kids[0])[:2]
        out.append({'scene': scene_id, 'seat': [x, y], 'marker': [mx, my]})
    return out


# ------------------------------------------------------------ opening credits

def _clip_alpha(clip):
    """{binding index: [(t, a, b, c, d)]} Hermite segments of a streamed clip."""
    m = clip['m_MuscleClip']['m_Clip']
    m = m.get('data', m)
    words = m['m_StreamedClip']['data']
    raw = struct.pack('<%dI' % len(words), *words)
    seg, i = {}, 0
    while i < len(raw):
        t, n = struct.unpack_from('<fI', raw, i)
        i += 8
        for _ in range(n):
            idx, a, b, c, d = struct.unpack_from('<I4f', raw, i)
            i += 20
            seg.setdefault(idx, []).append((t, a, b, c, d))
    if m['m_DenseClip']['m_CurveCount'] or m['m_ConstantClip']['data']:
        raise ValueError('credits clip has dense or constant curves')
    return seg


def _sample(segments, t):
    best = None
    for s in segments:
        if s[0] <= t:
            best = s
    if best is None:
        return 0.0
    k, a, b, c, d = best
    x = t - k
    return a * x ** 3 + b * x ** 2 + c * x + d


def opening_credits(source, sc):
    """The credit cards: each card's lines (top first) and its fade ticks from the scene's start."""
    from breakables import _components
    from language import sheet
    roots = [g for g, go in sc.gos.items() if go['m_Name'] == 'tutorial_credits']
    if len(roots) != 1:
        raise ValueError('Tutorial_01 has no single tutorial_credits')
    root = roots[0]
    comps = {t: c for _i, t, c in _components(sc, root)}
    animator = comps.get('Animator')
    if animator is None:
        raise ValueError('tutorial_credits has no Animator')
    controller_o = source.ref(sc.file, animator['m_Controller'])
    controller = controller_o.read_typetree()
    clips = []
    for ref in controller['m_AnimationClips']:
        obj = source.ref(controller_o.assets_file, ref)
        clips.append(obj.read_typetree())
    clip = max(clips, key=lambda c: c['m_MuscleClip']['m_StopTime'])
    stop = clip['m_MuscleClip']['m_StopTime']
    seg = _clip_alpha(clip)
    binds = clip['m_ClipBindingConstant']['genericBindings']
    # Paths below the Animator, as the clip hashes them. The texts sit on RectTransforms, which the
    # scene reader's transform table leaves out.
    xforms = {i: t for i, (k, t) in sc.objects.items() if k in ('Transform', 'RectTransform')}
    owner = {t['m_GameObject']['m_PathID']: i for i, t in xforms.items()}
    paths, stack = {}, [(root, '')]
    while stack:
        gid, path = stack.pop()
        for child in xforms[owner[gid]]['m_Children']:
            kid = xforms[child['m_PathID']]['m_GameObject']['m_PathID']
            sub = f'{path}/{sc.gos[kid]["m_Name"]}' if path else sc.gos[kid]['m_Name']
            paths[zlib.crc32(sub.encode())] = kid
            stack.append((kid, sub))
    world_y = {}
    for gid in paths.values():
        y, scale, cur = 0.0, 1.0, gid
        chain = []
        while cur in owner:
            chain.append(xforms[owner[cur]])
            father = xforms[owner[cur]]['m_Father']['m_PathID']
            if father not in xforms:
                break
            cur = xforms[father]['m_GameObject']['m_PathID']
        for t in reversed(chain):
            y += t['m_LocalPosition']['y'] * scale
            scale *= t['m_LocalScale']['y']
        world_y[gid] = y
    attribute = zlib.crc32(b'm_fontColor.a')
    texts = {}
    for idx, b in enumerate(binds):
        if b['attribute'] != attribute or b['path'] not in paths:
            raise ValueError(f'credits clip binding {idx} animates something other than a text alpha')
        gid = paths[b['path']]
        keyed = None
        for _i, t, c in _components(sc, gid):
            if t == 'SetTextMeshProGameText':
                keyed = (c['sheetName'], c['convName'])
        if keyed is None:
            raise ValueError(f'credit {sc.gos[gid]["m_Name"]} has no language key')
        ticks = [min(1.0, max(0.0, _sample(seg[idx], f / TICKS))) for f in range(int(stop * TICKS) + 1)]
        lit = [f for f, a in enumerate(ticks) if a > 0.002]
        full = [f for f, a in enumerate(ticks) if a > 0.998]
        if not lit or not full:
            raise ValueError(f'credit {sc.gos[gid]["m_Name"]} never shows')
        times = (lit[0], full[0], full[-1], lit[-1] + 1)
        y = world_y[gid]
        texts.setdefault(times, []).append((y, keyed))
    sheets, cards = {}, []
    for times in sorted(texts):
        lines = []
        for _y, (sheet_name, key) in sorted(texts[times], key=lambda e: -e[0]):
            if sheet_name not in sheets:
                sheets[sheet_name] = sheet(source, sheet_name)
            text = sheets[sheet_name][key].strip()
            if any(ord(ch) > 126 or ord(ch) < 32 for ch in text):
                raise ValueError(f'credit line {key} outside the panel font')
            lines.append(text)
        if not 1 <= len(lines) <= 2:
            raise ValueError(f'credit card of {len(lines)} lines')
        cards.append({'ticks': list(times), 'lines': lines})
    return cards


def survey(source, report):
    from scene import Scene
    import activation
    rows, refused, benches, credits = [], [], [], None
    for entry in report['scenes']:
        sc = Scene(source, entry['file'])
        scene_id = entry['scene_id']
        local = 0
        found = []
        for sid, (typ, tree) in sorted(sc.objects.items()):
            gid = tree.get('m_GameObject', {}).get('m_PathID') if isinstance(tree, dict) else None
            if gid is None or gid not in sc.gos or not sc.active(gid):
                continue
            name = sc.gos[gid]['m_Name']
            try:
                if typ == 'PlayMakerFSM' and tree['fsm']['name'] == 'Remind':
                    fsm, variables, _template = activation.instantiate(source, sc.file, tree)
                    found.append(dict(remind(sc, gid, fsm, variables), object=name))
                elif typ == 'RespawnTrigger' and tree['m_Enabled']:
                    found.append(dict(respawn(sc, gid, tree, scene_id, entry['file'], report['regions']), object=name))
                elif typ == 'PlayMakerFSM' and tree['fsm']['name'] == 'Conversation Control' and name == 'Elderbug' \
                        and entry['scene_name'] == 'Town':
                    for row in elderbug_ranges(sc, gid):
                        found.append(dict(row, object=f'Elderbug/{row["name"]}', npc=gid))
            except (ValueError, KeyError) as error:
                refused.append({'scene': entry['scene_name'], 'object': name, 'error': str(error)})
        for row in found:
            row['scene'] = scene_id
            row['scene_name'] = entry['scene_name']
            row['local'] = local if row['persistent'] else 0xFF
            local += 1 if row['persistent'] else 0
            rows.append(row)
        benches.extend(bench_markers(sc, scene_id))
        if entry['scene_name'] == CREDITS_SCENE:
            credits = {'scene': scene_id, 'cards': opening_credits(source, sc)}
    if credits is None:
        raise ValueError('Tutorial_01 is not admitted: no opening credits')
    return rows, refused, benches, credits


def rust(rows, benches, credits):
    gate_name = {GATE_NONE: 'Gate::None', GATE_FIELD: 'Gate::Field({})', GATE_VISITED: 'Gate::Visited(crate::title_card::{})',
                 GATE_MET_ELDERBUG: 'Gate::MetElderbug'}
    out = ['// Generated by host/scene_triggers.py from the source scenes.',
           f'pub static TRIGGERS:[Trigger;{len(rows)}]=[']
    for r in rows:
        b = ','.join(str(_q(v)) for v in r['bounds'])
        gate = gate_name[r['gate'][0]].format(r['gate'][1])
        out.append(f'Trigger{{scene:{r["scene"]},kind:{r["kind"]},local:{r["local"]},bounds:[{b}],'
                   f'a:{r["a"]},b:{r["b"]},c:{r["c"]},gate:{gate}}},')
    out.append('];')
    out.append(f'pub static BENCH_MARKERS:[BenchMarker;{len(benches)}]=[')
    for m in benches:
        out.append(f'BenchMarker{{scene:{m["scene"]},seat_x:{_q(m["seat"][0])},marker:[{_q(m["marker"][0])},{_q(m["marker"][1])}]}},')
    out.append('];')
    out.append(f'pub const CREDITS_SCENE:usize={credits["scene"]};')
    out.append(f'pub static CREDIT_CARDS:[CreditCard;{len(credits["cards"])}]=[')
    for c in credits['cards']:
        lines = c['lines'] + [''] * (2 - len(c['lines']))
        out.append(f'CreditCard{{ticks:[{",".join(str(t) for t in c["ticks"])}],lines:[{json.dumps(lines[0])},{json.dumps(lines[1])}],'
                   f'count:{len(c["lines"])}}},')
    out.append('];')
    return '\n'.join(out) + '\n'


def main():
    from source import Source
    report = json.loads((ROOT / 'data/regions.json').read_text())
    rows, refused, benches, credits = survey(Source(), report)
    for want in ('REMINDER ATTACK', 'REMINDER JUMP', 'REMINDER INTERACT'):
        if not any(r.get('event') == want for r in rows):
            raise ValueError(f'no {want} trigger cooked: {refused}')
    if sum(1 for r in rows if r['kind'] == KIND_RESPAWN) < 2 or sum(1 for r in rows if r['kind'] in (KIND_TURN, KIND_CALL)) != 2:
        raise ValueError(f'Town respawn triggers or Elderbug ranges missing: {refused}')
    if any(r['local'] != 0xFF and r['local'] >= 1024 for r in rows):
        raise ValueError('persistent trigger local id past the store layout')
    (ROOT / 'data/scene_triggers.rs').write_text(rust(rows, benches, credits))
    (ROOT / '.hkpsx/scene-triggers.json').write_text(json.dumps({
        'rows': rows, 'refused': refused, 'bench_markers': benches, 'credits': credits,
        'limitations': [
            'Reminder boxes test the hero body against the trigger box only (Trigger2dEvent on any collider of the hero)',
            'Elderbug: the first-call and walked-past voices and their PlayerData play, and Turn Range turns him '
            '(Turn Left / Turn Right, and Conversation Control\'s Face Left / Face Right as a talk ends); Call Range\'s '
            'Reach and Reach To Idle clips are not cooked, so he does not reach out',
            'The interact reminders listen for an entry (Trigger2dEvent ENTER): a Knight already inside when Town\'s '
            'title wait ends gets no reminder until he leaves and comes back, as in the source',
            'Crossroads_ShamanTemple Death Respawn Trigger 1 is refused: its collider is off until shaman > 5 (Trigger Activate), which the first part never reaches',
            'Opening credits: drawn in the panel font at one size; the original sets the small line smaller',
        ]}, indent=1, default=str) + '\n')
    print(f'{len(rows)} scene triggers, {len(refused)} refused, {len(benches)} bench markers, '
          f'{len(credits["cards"])} credit cards', flush=True)


if __name__ == '__main__':
    main()
