"""The Snail Shaman of the Ancestral Mound and the Vengeful Spirit he gives.

Crossroads_ShamanTemple is where the slice's first spell is earned, and every
view of it carries the scene's actor bank (Climber, Gruzzers, Baldurs), with
two of the views the Shaman stands in within 7 KB of the 384 KB staging budget.
So the Shaman cannot ride the NPC bank path host/npc_sources.py uses. His
frames and the spell's orb are packed into the quick map's texture page by
host/game_map.py (`art` below) and stream from the disc with the map, so they
cost VRAM that is already the map's and no main RAM.

What the source does, read out of the scene and asserted below:

* `Shaman Meeting` (`Conversation Control`) stands at the foot of the Mound
  while `fireballLevel` is 0. `Convo Choice` switches on PlayerData `shaman`:
  0 says SHAMAN_MEET, then plays `Summon` for 3 s (`Summon Anim`) and in
  `Spell Appear` shakes the camera, sets `shaman` 1 and switches on the
  `Vengeful Spirit` orb; 1 says SHAMAN_SUMMONED_1; 2 says SHAMAN_SUMMONED_2.
  On a scene entry `Check Summoned` moves 1 to 2 and switches the orb on for
  1 and 2.
* The orb (`Vengeful Spirit` FSM) waits for the hero in its trigger, then hides
  the hero and plays `Knight Get Fireball`: 3 s of charge, 2 s of rumble,
  Collect Magical 3, a fall and landing, then `Check Fall`: black, the hero lying
  `Prostrate` on the ground under (46, 8.2) facing right, `AddMPCharge(100)`,
  a 2 s wait, distinct death and hazard points, `hasSpell` and `fireballLevel` 1,
  the game saved (the port requires manual confirmation), the get-item message
  for the Fireball (GET_ITEM_INTRO2 + INV_NAME_SPELL_FIREBALL1, BUTTON_DESC_TAP
  + GET_FIREBALL_1, GET_FIREBALL_2), a 3.5 s wait including a 3 s fade back,
  and a direction (except down), jump or attack starts `Prostrate Rise`.
  Control returns with `shaman` 2 when the animation finishes.
* `Shaman Trapped` sits behind the gate from then on (`Check Active`: gone
  while `fireballLevel` is 0 or once `shaman` reaches 4). Below 3 he says
  SHAMAN_TRAPPED_1 and sets 3; at 3, SHAMAN_TRAPPED_2.

* An Elder Baldur's death spawns `Corpse Blocker`, whose `corpse` FSM starts in
  `Shaman Update`: `shaman` 3 becomes 4, 2 becomes 5, and it broadcasts
  UPDATE SHAMAN (game/src/blocker_terrain.rs `shaman_update`).
* `Shaman Killed Blocker` stands behind the gate while `shaman` is 4 or 5
  (`Check Active`, run on entry and on UPDATE SHAMAN; off below 4 and from 6).
  Talking to him says SHAMAN_KILLED_BLOCKER_1 at 4 or SHAMAN_KILLED_BLOCKER_2
  at 5; the box going down leads to `Open gate`: FindGameObject("Bone Gate"),
  OPEN to it, a 1 s wait; then `Open Gate Dial` sets `shaman` 6 and says
  SHAMAN_OPEN_GATE. `End` sends itself RESET CONVO (back to `Idle`) and nothing
  runs `Check Active` again this visit, so he stays, and a talk at 6 says
  SHAMAN_OPENED_GATE (`Opened`); from the next entry he is gone.
* The `Bone Gate` is a link (host/world_links.py `scripted_gate_records`): its
  bit is the record's, its wait the gate's own opening, and this cook writes
  both for shaman.rs, after checking the record's sender is the state above.
"""
import hashlib, json, math
from PIL import Image
from source import Source, ROOT, dump
from scene import Scene
from shops import Catalog
from cook import tk_sprite, native_sprite, FOCAL, CAM_Z
from materials import quantize_alpha_coverage
from focus import action_parameters
from npc_dialogue import font_advances, _pages, MAX_PAGES, _quote
import language

SCENE = 'Crossroads_ShamanTemple'
MEETING, TRAPPED, ORB = 'Shaman Meeting', 'Shaman Trapped', 'Vengeful Spirit'
KILLED = 'Shaman Killed Blocker'
CLIPS = ('Idle', 'Summon', 'Sit Idle')
KEYS = {'Meet': 'SHAMAN_MEET', 'Summoned1': 'SHAMAN_SUMMONED_1', 'Summoned2': 'SHAMAN_SUMMONED_2',
        'Trapped1': 'SHAMAN_TRAPPED_1', 'Trapped2': 'SHAMAN_TRAPPED_2',
        'KilledBlocker1': 'SHAMAN_KILLED_BLOCKER_1', 'KilledBlocker2': 'SHAMAN_KILLED_BLOCKER_2',
        'OpenGate': 'SHAMAN_OPEN_GATE', 'OpenedGate': 'SHAMAN_OPENED_GATE'}
STATE_KEYS = {(MEETING, 'Meet'): 'SHAMAN_MEET', (MEETING, 'Summoned 1'): 'SHAMAN_SUMMONED_1',
              (MEETING, 'Summoned 2'): 'SHAMAN_SUMMONED_2', (TRAPPED, 'Trapped 1'): 'SHAMAN_TRAPPED_1',
              (TRAPPED, 'Trapped 2'): 'SHAMAN_TRAPPED_2', (KILLED, 'Killed Blocker 1'): 'SHAMAN_KILLED_BLOCKER_1',
              (KILLED, 'Killed Blocker 2'): 'SHAMAN_KILLED_BLOCKER_2', (KILLED, 'Open Gate Dial'): 'SHAMAN_OPEN_GATE',
              (KILLED, 'Opened'): 'SHAMAN_OPENED_GATE'}
# The gate `Shaman Killed Blocker` opens (host/world_links.py BONE_GATE_FSM) and the state that sends it OPEN.
GATE = 'Bone Gate'
BLOCKER = 'Blocker'
OUTPUT_RS = ROOT / 'data/shaman.rs'
REPORT = ROOT / '.hkpsx/shaman.json'


def _gid(sc, name):
    found = [g for g, go in sc.gos.items() if go['m_Name'] == name]
    if len(found) != 1:
        raise ValueError(f'{SCENE} holds {len(found)} {name}')
    return found[0]


def _fsm(sc, gid, name):
    return next(tree['fsm'] for _cid, (typ, tree) in sc.objects.items()
                if typ == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == name)


def _box(sc, gid):
    """The object's one enabled trigger box, in world units."""
    boxes = [tree for _cid, (typ, tree) in sc.objects.items()
             if typ == 'BoxCollider2D' and tree['m_GameObject']['m_PathID'] == gid and tree['m_Enabled'] and tree['m_IsTrigger']]
    if len(boxes) != 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} has {len(boxes)} trigger boxes')
    off, size = boxes[0]['m_Offset'], boxes[0]['m_Size']
    a = sc.point(gid, off['x'] - size['x'] / 2, off['y'] - size['y'] / 2)
    b = sc.point(gid, off['x'] + size['x'] / 2, off['y'] + size['y'] / 2)
    return [min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])]


def _child(sc, gid, name):
    transform = sc.transforms[sc.go_transform[gid]]
    for ref in transform['m_Children']:
        kid = sc.transforms[ref['m_PathID']]['m_GameObject']['m_PathID']
        if kid in sc.gos and sc.gos[kid]['m_Name'] == name:
            return kid
    raise ValueError(f'{sc.gos[gid]["m_Name"]} has no {name} child')


def _action(state, kind):
    data = state['actionData']
    return [dict((k or str(i), v) for i, (k, v) in enumerate(action_parameters(data, n)))
            for n, name in enumerate(data['actionNames']) if name.endswith(kind) and data['actionEnabled'][n]]


def _check(sc, meeting, trapped, get_fall):
    """The FSM facts this cook and shaman.rs rely on."""
    owners = {MEETING: meeting, TRAPPED: trapped, KILLED: _gid(sc, KILLED)}
    for (owner, state), key in STATE_KEYS.items():
        fsm = _fsm(sc, owners[owner], 'Conversation Control')
        states = {s['name']: s for s in fsm['states']}
        spoken = [a for a in _action(states[state], 'CallMethodProper')
                  if any(isinstance(v, dict) and v.get('stringValue') == key for v in a.values())]
        if not spoken:
            raise ValueError(f'{owner} {state} no longer says {key}')
    choice = {s['name']: s for s in _fsm(sc, meeting, 'Conversation Control')['states']}['Convo Choice']
    switch = choice['actionData']
    index = next(i for i, n in enumerate(switch['actionNames']) if n.endswith('IntSwitch'))
    params = [v for k, v in action_parameters(switch, index) if k is None]
    values = [p['value'] for p in params if isinstance(p, dict)]
    events = [p for p in params if isinstance(p, str)]
    if list(zip(values, events)) != [(0, 'MEET'), (1, 'SUMMONED 1'), (2, 'SUMMONED 2'), (6, 'RETURNED')]:
        raise ValueError(f'Shaman Meeting switches {list(zip(values, events))}')
    fall = {s['name']: s for s in get_fall['states']}
    positions = _action(fall['Black'], 'SetPosition')
    wake = [(p['x']['value'], p['y']['value']) for p in positions
            if isinstance(p.get('x'), dict) and not p['x'].get('useVariable')]
    if wake != [(46.0, 8.199999809265137)]:
        raise ValueError(f'the Knight wakes at {wake}')
    charges = _action(fall['Black'], 'SendMessage')
    def plain(v):
        return v['value'] if isinstance(v, dict) and 'value' in v else v
    mp = [plain(a['functionCall']['IntParameter']) for a in charges if plain(a['functionCall']['FunctionName']) == 'AddMPCharge']
    if mp != [100]:
        raise ValueError(f'waking charges {mp} SOUL')
    writes = {a['intName']['value'] if isinstance(a['intName'], dict) else a['intName']:
              a['value']['value'] if isinstance(a['value'], dict) else a['value']
              for a in _action(fall['Set Respawns'], 'SetPlayerDataInt')}
    if writes.get('fireballLevel') != 1:
        raise ValueError(f'the orb writes {writes}')
    return wake[0], mp[0]


def _plain(v):
    return v['value'] if isinstance(v, dict) and 'value' in v else v


def _spell_checkpoints(sc, level, get_fall):
    """Death uses the named RespawnMarker. Hazard recovery takes a vector and facing directly."""
    from world import entry_ground_y
    fall = {s['name']: s for s in get_fall['states']}
    if [_plain(a['time']) for a in _action(fall['Black'], 'Wait')] != [2.0]:
        raise ValueError('Check Fall black delay changed')
    calls = _action(fall['Set Respawns'], 'CallMethodProper')
    def args(method, types):
        call, = [a for a in calls if _plain(a['methodName']) == method]
        values = [v for key, v in call.items() if key.isdigit()]
        if [v['type'] for v in values] != types:
            raise ValueError(f'{method} argument types changed')
        return values
    name, scene, kind, _ = args('SetBenchRespawn', [4, 4, 1, 2])
    if scene['stringValue'] != SCENE or kind['intValue'] != 0:
        raise ValueError('expected ground respawn in Shaman Temple')
    gid = _gid(sc, name['stringValue'])
    marker, = [obj for tp, obj in sc.objects.values()
               if tp == 'RespawnMarker' and obj['m_GameObject']['m_PathID'] == gid]
    x, y = sc.point(gid)[:2]
    ground = entry_ground_y(level, x, y)
    if ground is None:
        raise ValueError('missing Shaman death marker ground')
    # HeroController.Respawn consults the marker itself even though SetBenchRespawn also stored a facing.
    death = (x, ground, 1 if marker['respawnFacingRight'] else -1)
    vector, facing = args('SetHazardRespawn', [6, 2])
    point = vector['vector4Value']
    return death, (point['x'], point['y'], 1 if facing['boolValue'] else -1)


def _check_killed(sc, killed):
    """`Shaman Killed Blocker`'s talk and gate, as game/src/shaman.rs plays them. Returns the `Open gate` wait (s)."""
    fsm = _fsm(sc, killed, 'Conversation Control')
    states = {s['name']: s for s in fsm['states']}
    def to(state, event):
        return next((t['toState'] for t in states[state]['transitions'] if t['fsmEvent']['name'] == event), None)
    switch = states['Convo Choice']['actionData']
    index = next(i for i, n in enumerate(switch['actionNames']) if n.endswith('IntSwitch'))
    params = [v for k, v in action_parameters(switch, index) if k is None]
    pairs = list(zip([p['value'] for p in params if isinstance(p, dict)], [p for p in params if isinstance(p, str)]))
    if pairs != [(4, 'MEET'), (5, 'SUMMONED 1'), (6, 'SUMMONED 2')]:
        raise ValueError(f'{KILLED} switches {pairs}')
    # 4 and 5 each say their line and close into `Open gate`.
    for event, talk in (('MEET', 'Killed Blocker 1'), ('SUMMONED 1', 'Killed Blocker 2')):
        if to(to(to('Convo Choice', event), 'FINISHED'), 'CONVO_FINISH') != 'Box Down' or to(talk, 'CONVO_FINISH') != 'Box Down':
            raise ValueError(f'{KILLED} {event} does not reach {talk} and Box Down')
    if to('Box Down', 'FINISHED') != 'Open gate' or to('Open gate', 'FINISHED') != 'Open Gate Dial':
        raise ValueError(f'{KILLED} Box Down no longer opens the gate')
    # 6 says `Opened` (shaman.rs keeps him for the rest of the visit): both talks end in `End`, which resets the
    # conversation to `Idle` by RESET CONVO to itself.
    if (to(to('Convo Choice', 'SUMMONED 2'), 'FINISHED') != 'Opened' or to('Opened', 'CONVO_FINISH') != 'Box Down 3'
            or to('Open Gate Dial', 'CONVO_FINISH') != 'Box Down 3' or to('Box Down 3', 'FINISHED') != 'End'):
        raise ValueError(f'{KILLED} no longer ends the gate talk and the Opened talk in End')
    resets = [(_plain(a['sendEvent']), a['eventTarget'].get('target')) for a in _action(states['End'], 'SendEventByName')]
    globals_ = {t['fsmEvent']['name']: t['toState'] for t in fsm['globalTransitions']}
    if ('RESET CONVO', 0) not in resets or globals_.get('RESET CONVO') != 'Idle' or globals_.get('UPDATE SHAMAN') != 'Check Active':
        raise ValueError(f'{KILLED} End sends {resets}, globals {globals_}')
    finds = [_plain(a['objectName']) for a in _action(states['Open gate'], 'FindGameObject')]
    sends = [_plain(a['sendEvent']) for a in _action(states['Open gate'], 'SendEventByName')]
    waits = [_plain(a['time']) for a in _action(states['Open gate'], 'Wait')]
    if finds != [GATE] or sends != ['OPEN'] or len(waits) != 1:
        raise ValueError(f'{KILLED} Open gate finds {finds}, sends {sends}, waits {waits}')
    writes = [(_plain(a['intName']), _plain(a['value'])) for a in _action(states['Open Gate Dial'], 'SetPlayerDataInt')]
    if writes != [('shaman', 6)]:
        raise ValueError(f'{KILLED} Open Gate Dial writes {writes}')
    # shaman.rs uses KILLED_AT.x +/- 3 for repeat talks during this visit.
    # Check both the local change and its world-space extent.
    resize, = _action(states['Open Gate Dial'], 'SetBoxCollider2DSize')
    width = resize['width']
    if (resize['gameObject1']['ownerOption'] != 0 or width['useVariable'] or _plain(width) != 6.0
            or not all(resize[k]['useVariable'] and not resize[k]['name']
                       for k in ('height', 'offsetX', 'offsetY'))):
        raise ValueError(f'{KILLED} unexpected repeat talk resize {resize}')
    x = sc.point(killed)[0]
    left, _, right, _ = _box(sc, killed)
    if (abs((left + right) / 2 - x) > 1e-6
            or abs(abs(sc.point(killed, 3)[0] - x) - 3) > 1e-6
            or abs(sc.point(killed, 3)[1] - sc.point(killed)[1]) > 1e-6):
        raise ValueError(f'{KILLED} repeat talk no longer centered on the Shaman with unit horizontal scale')
    # `Check Active`: off below 4 and from 6 on.
    compares = [(_plain(a['integer2']), _plain(a['equal']), _plain(a['lessThan']), _plain(a['greaterThan']))
                for a in _action(states['Check Active'], 'IntCompare')]
    if compares != [(4, '', 'DEACTIVATE', ''), (6, 'DEACTIVATE', '', 'DEACTIVATE')]:
        raise ValueError(f'{KILLED} Check Active compares {compares}')
    return float(waits[0])


def _check_corpse(source, sc):
    """`Corpse Blocker`'s `Shaman Update`, which game/src/blocker_terrain.rs `shaman_update` plays."""
    from actors import _component_records
    deaths = [d for _, k, d in _component_records(sc, _gid(sc, BLOCKER)) if k == 'EnemyDeathEffects']
    corpse = source.ref(sc.file, deaths[0]['corpsePrefab'])
    fsms = [source.read(source.ref(corpse.assets_file, c['component']))['fsm']
            for c in source.read(corpse)['m_Component']
            if source.typename(source.ref(corpse.assets_file, c['component'])) == 'PlayMakerFSM']
    fsm = next(f for f in fsms if f['name'] == 'corpse')
    states = {s['name']: s for s in fsm['states']}
    compares = [(_plain(a['integer2']), _plain(a['equal'])) for a in _action(states['Shaman Update'], 'IntCompare')]
    writes = {}
    for event, target in ((t['fsmEvent']['name'], t['toState']) for t in states['Shaman Update']['transitions']):
        for a in _action(states[target], 'SetPlayerDataInt'):
            writes[event] = (_plain(a['intName']), _plain(a['value']))
    found = {value: writes.get(event) for value, event in compares}
    if fsm.get('startState') != 'Shaman Update' or found != {3: ('shaman', 4), 2: ('shaman', 5)}:
        raise ValueError(f'Corpse Blocker updates shaman {found}')


def bone_gate(regions, scene_id):
    """(state id, ticks) of the Mound's Bone Gate link: the bit shaman.rs sets and the gate's own opening before it."""
    links = [l for l in regions['links'] if l['scene_id'] == scene_id and l.get('family') == GATE]
    from world_links import check_mound_gate
    if len(links) != 1:
        raise ValueError(f'{SCENE} holds {len(links)} {GATE} links (host/world_links.py scripted_gate_records)')
    link = links[0]
    check_mound_gate(link)
    if link['gates'][0]['scene_id'] != scene_id:
        raise ValueError('the Mound Bone Gate targets another scene')
    return scene_id * 128 + link['state_index'], link['hit_delay_ticks'] + max(g['delay_ticks'] for g in link['gates'])


def check_gate_views(regions, scene_id, source, sc):
    """Refuse a stale region or partial join before generating the Shaman's OPEN target."""
    from cook import Atlas, SCENERY_TEXEL_CAP, cooked_edge, tk2d_wall_draw
    from world_links import admitted_scripted_gates
    gate_id, wait = bone_gate(regions, scene_id)
    record, = admitted_scripted_gates(sc)
    polygon, = record['hit_polygons']
    found = False
    for row in regions['regions']:
        if row['scene_id'] != scene_id:
            continue
        edges = sum(cooked_edge(a, b, row)[0] is not None for a, b in zip(polygon, polygon[1:] + polygon[:1]))
        draw = tk2d_wall_draw(source, sc, {'renderer_source': 'level76:13919'}, Atlas(), {}, {},
                              SCENERY_TEXEL_CAP, (row['camera_x'], row['camera_y']))
        bindings = [b for b in row['remote_art_bindings'] if b['owner_source'] == record['source']]
        expected = [i for i, edge in enumerate(row['edge_sources'])
                    if (edge if isinstance(edge, str) else edge['source']) == 'level76:9288']
        if not (edges or draw or bindings or expected):
            continue
        found |= edges == 4 and draw is not None
        if (len(bindings) != 1 or bindings[0]['state_scene'] != scene_id
                or bindings[0]['state_index'] != gate_id % 128
                or len(bindings[0]['off_draws']) != (5 if draw is not None else 0)
                or len(expected) != edges or bindings[0]['edge_indices'] != expected):
            raise ValueError(f"region {row['chunk_id']} has stale or incomplete Bone Gate bindings")
    if not found:
        raise ValueError('no Mound view carries the Bone Gate with its slab')
    return gate_id, wait


def _frames(source, sc, gid):
    from npc_sources import _component
    animator = _component(sc, gid, 'tk2dSpriteAnimator')
    sprite = _component(sc, gid, 'tk2dSprite')
    library_o = source.ref(sc.file, animator['library'])
    library = source.read(library_o)
    matrix = sc.world(sc.go_transform[gid])
    sx, sy = abs(matrix[0][0] * sprite['_scale']['x']), abs(matrix[1][1] * sprite['_scale']['y'])
    if matrix[0][0] <= 0:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} is mirrored')
    scale = FOCAL / -CAM_Z
    textures, images, boxes, clips = {}, [], [], []
    for name in CLIPS:
        clip = next(c for c in library['clips'] if c['name'] == name)
        start = len(images)
        for frame in clip['frames']:
            col = source.ref(library_o.assets_file, frame['spriteCollection'])
            image, box = tk_sprite(source, col.assets_file, source.read(col), frame['spriteId'], textures)
            box = (box[0] * sx, box[1] * sy, box[2] * sx, box[3] * sy)
            dims = (max(1, math.ceil((box[2] - box[0]) * scale)), max(1, math.ceil((box[3] - box[1]) * scale)))
            images.append(image.resize(dims, Image.Resampling.LANCZOS))
            boxes.append(box)
        clips.append(dict(name=name, start=start, count=len(clip['frames']), fps=int(clip['fps']),
                          wrap=0 if clip['wrapMode'] == 0 else 2, loop=clip.get('loopStart', 0)))
    return images, boxes, clips, source.sid(library_o)


def art(source):
    """The Shaman's frames (Idle, Summon, Sit Idle, in that order) and the
    orb's one frame, scaled to the screen, for host/game_map.py to pack into
    the map page. Returns (images, boxes, clips, orb_image, orb_box, sources)."""
    catalog = Catalog(source)
    sc = Scene(source, catalog.files[SCENE])
    images, boxes, clips, library = _frames(source, sc, _gid(sc, MEETING))
    renderer = next(tree for _cid, (typ, tree) in sc.objects.items()
                    if typ == 'SpriteRenderer' and tree['m_GameObject']['m_PathID'] == _gid(sc, ORB))
    orb_o = source.ref(sc.file, renderer['m_Sprite'])
    orb_image, orb_box = native_sprite(orb_o)
    scale = FOCAL / -CAM_Z
    orb_image = orb_image.resize((max(1, math.ceil((orb_box[2] - orb_box[0]) * scale)),
                                  max(1, math.ceil((orb_box[3] - orb_box[1]) * scale))), Image.Resampling.LANCZOS)
    return images, boxes, clips, orb_image, orb_box, {'library': library, 'orb': source.sid(orb_o)}


def cook():
    source = Source()
    catalog = Catalog(source)
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    scene = next(s for s in regions['scenes'] if s['scene_name'] == SCENE)
    sc = Scene(source, catalog.files[SCENE])
    meeting, trapped, orb = _gid(sc, MEETING), _gid(sc, TRAPPED), _gid(sc, ORB)
    getter = _gid(sc, 'Knight Get Fireball')
    fall_owner = _child(sc, getter, 'Knight Cutscene Animator')
    fall = _fsm(sc, fall_owner, 'Check Fall')
    wake, soul = _check(sc, meeting, trapped, fall)
    from world import entry_ground_y, locate_region
    level = catalog.files[SCENE]
    ground = entry_ground_y(level, *wake)
    if ground is None:
        raise ValueError('missing Shaman wake ground')
    death, hazard = _spell_checkpoints(sc, level, fall)
    killed = _gid(sc, KILLED)
    gate_wait = _check_killed(sc, killed)
    _check_corpse(source, sc)
    gate_id, gate_ticks = check_gate_views(regions, scene['scene_id'], source, sc)
    words = language.sheet(source, 'Shaman')
    prompts = language.sheet(source, 'Prompts')
    advances = font_advances(source)
    pages = {name: _pages(words[key], advances) for name, key in KEYS.items()}
    for name, p in pages.items():
        if not 1 <= len(p) <= MAX_PAGES:
            raise ValueError(f'Shaman {name} needs {len(p)} pages')
    control = {n: next(tree for _cid, (typ, tree) in sc.objects.items() if typ == 'PlayMakerFSM'
                       and tree['m_GameObject']['m_PathID'] == g and tree['fsm']['name'] == 'npc_control')
               for n, g in ((MEETING, meeting), (TRAPPED, trapped), (KILLED, killed))}
    from focus import fsm_variables
    labels = {n: fsm_variables(f['fsm'])['Prompt Name'] for n, f in control.items()}

    def q16(v):
        return round(v * 65536)

    def point(g):
        p = sc.point(g)
        return f'[{q16(p[0])},{q16(p[1])}]'

    def rect(r):
        return '[' + ','.join(str(q16(v)) for v in r) + ']'

    def checkpoint(name, point):
        slot = locate_region(regions['regions'], scene['scene_id'], point[:2])
        if slot is None:
            raise ValueError(f'{name} outside cooked Shaman regions')
        return f'pub const {name}:([i32;2],i32,usize)=({rect(point[:2])},{point[2]},{slot});'

    def rs_pages(name):
        return '&[' + ','.join('&[' + ','.join(_quote(line) for line in page) + ']' for page in pages[name]) + ']'

    # Check Fall spawns sharedassets6:493. Msg Control's Set Fireball raises
    # this prefix above the name. Both fit together on the PS1 title line.
    spell_title = prompts['GET_ITEM_INTRO2'] + ' ' + language.sheet(source, 'UI')['INV_NAME_SPELL_FIREBALL1']
    fire_2 = prompts['GET_FIREBALL_2'].split('<br>')
    lines = ['// Generated by host/shaman.py from the local Windows source; no retail payload is embedded.',
             f'pub const SHAMAN_SCENE:usize={scene["scene_id"]};',
             f'pub const MEETING_AT:[i32;2]={point(meeting)};',
             f'pub const MEETING_TRIGGER:[i32;4]={rect(_box(sc, meeting))};',
             f'pub const MEETING_MARKER:[i32;2]={point(_child(sc, meeting, "Prompt Marker"))};',
             f'pub const TRAPPED_AT:[i32;2]={point(trapped)};',
             f'pub const TRAPPED_TRIGGER:[i32;4]={rect(_box(sc, trapped))};',
             f'pub const TRAPPED_MARKER:[i32;2]={point(_child(sc, trapped, "Prompt Marker"))};',
             f'pub const ORB_AT:[i32;2]={point(orb)};',
             f'pub const ORB_TRIGGER:[i32;4]={rect(_box(sc, orb))};',
             f'pub const WAKE_AT:[i32;2]=[{q16(wake[0])},{q16(ground)}];',
             checkpoint('SPELL_DEATH', death),
             checkpoint('SPELL_HAZARD', hazard),
             f'pub const WAKE_SOUL:u16={soul};',
             f'pub const MEETING_LABEL:&str={_quote(labels[MEETING])};',
             f'pub const TRAPPED_LABEL:&str={_quote(labels[TRAPPED])};',
             f'pub const KILLED_AT:[i32;2]={point(killed)};',
             f'pub const KILLED_TRIGGER:[i32;4]={rect(_box(sc, killed))};',
             f'pub const KILLED_MARKER:[i32;2]={point(_child(sc, killed, "Prompt Marker"))};',
             f'pub const KILLED_LABEL:&str={_quote(labels[KILLED])};',
             '/// `Open gate`: OPEN to the Bone Gate, then this wait before `Open Gate Dial`.',
             f'pub const GATE_TICKS:u16={round(gate_wait * 60)};',
             '/// The Bone Gate\'s bit (`scene * 128 + state`, host/world_links.py) and the gate\'s own opening before it.',
             f'pub const BONE_GATE_ID:usize={gate_id};',
             f'pub const BONE_GATE_WAIT:u16={gate_ticks};',
             ]
    for name in KEYS:
        lines.append(f'pub static {name.upper()}:&[&[&str]]={rs_pages(name)};')
    lines += [f'pub const SPELL_NAME:&str={_quote(spell_title)};',
              f'pub const TAP:&str={_quote(prompts["BUTTON_DESC_TAP"])};',
              f'pub const SPELL_LINE:&str={_quote(prompts["GET_FIREBALL_1"])};',
              'pub const SPELL_NOTE:&[&str]=&[' + ','.join(_quote(t.strip()) for t in fire_2) + '];']
    OUTPUT_RS.write_text('\n'.join(lines) + '\n')
    dump(REPORT, {'format': 'HKSHAMAN03', 'scene_id': scene['scene_id'], 'wake': wake, 'soul': soul,
                  'wake_ground': ground, 'death': death, 'hazard': hazard,
                  'bone_gate': {'id': gate_id, 'wait_ticks': gate_ticks, 'sender_wait_ticks': round(gate_wait * 60)},
                  'art': 'packed into the quick map page by host/game_map.py (data/shaman_art.rs)',
                  'pages': {k: len(v) for k, v in pages.items()},
                  'sha256': hashlib.sha256(OUTPUT_RS.read_bytes()).hexdigest(),
                  'not_reproduced': ['the Talk clips (the Shaman idles while speaking)', 'the summon particles and the orb idle particles',
                                     'Collect Magical sprites (Airborne, Fall and Land stand in), orbs, wave and camera zoom',
                                     'spell pickup, boom and message audio (the Land cue uses the resident mono hard landing)',
                                     'the Bone Gate opening sound',
                                     'Shaman Killed Blocker\'s Talk clips and turn to the Knight (he idles)']})
    print(f'Shaman: wakes at {wake} with {soul} SOUL, {sum(len(v) for v in pages.values())} pages', flush=True)


if __name__ == '__main__':
    cook()
