"""The stag stations of the admitted scenes, for game/src/stag.rs (data/stag.rs) and host/tolls.py.

A station is three objects of one scene, read here and asserted against the install:

* `Station Bell` (FSM `Stag Bell`): the toll box. UP inside its trigger opens the `Text YN` box on Prompts
  TOLLBOOTH_STAG with the toll (the Prices sheet row its `Price String Name` names, `Get Price`); `Yes` sets its
  `PlayerData Bool` (the station's opened field), increments `stationsOpened`, and the box gives way to the bell
  (`Box Disappear Anim`, `Open Grate`, `Bell Up`). The box is cooked as a toll machine (host/tolls.py
  `station_machines`), so the one Yes/No box of game/src/toll.rs takes the Geo.
* Its child `Bell` (FSM `Bell Control`, active once the station is open): a nail hit (`damages_enemy` with damage
  above 0) rings it and sends STAG BELL RUNG.
* `Stag` (FSM `Stag Control`): at load it reads the opened field (`Check if Station Opened`) and `stagPosition`
  against its `Station Position Number` (`Check Position`): equal, he stands there (`Activate`); else he is away
  and STAG BELL RUNG brings him (`Opened?`, `Arrive Pause` 1.0 s, his `Arrive` clip, `Shaking`, `Shake`,
  `Activate`), setting `stagPosition`. His child `Travel Range` is where UP talks to him: `Meeting` (STAG_MEET,
  sets `metStag`) the first time, then `Open map`, the stag menu. `Check Result` maps the menu's choice to a
  position and a scene, `Current Location Check` cancels the station he is at, and `Fade` / `Go To Stag Cutscene`
  set `stagPosition` and load Cinematic_Stag_travel, whose `CinematicPlayer.FinishVideo` (videoType 1, read from
  Assembly-CSharp IL) calls `ChangeToScene(nextScene, "door_stagExit", 0)`: the Knight arrives at the
  destination's door_stagExit.
* The Stag's own `npc_control` (prompt `Listen`, his body's trigger) starts his `Conversation Control`: `Remember
  Convo` meets him (`Meet`, STAG_MEET, metStag) if he is unmet; the Remember and Hope lines need more than two
  stations opened or the Stag Nest's egg, beyond the first part; then `Convo Choice` says the line of the station
  he is at (an IntSwitch on `stagPosition`, which sets the FSM's `Location Convo`) once per visit, and
  STAG_END_SPEAK (`Exhausted`) after it.
* The menu (`UI List Stag` in resources.assets) hides each row until its field is set (host/shops.py
  `stag_menu_gates`); Dirtmouth has no gate. Row labels are the menu prefab's StagMenu sheet keys.

Only destinations whose scene is admitted and whose gate field the port keeps become rows; the rest are reported.

    .venv/bin/python host/stag.py
"""
import hashlib, json
from source import Source, ROOT, dump
from scene import Scene
from shops import Catalog, _reader, _word, _int_switch, resources, stag_menu_gates
from npcs import _lines
from npc_dialogue import font_advances, _pages, MAX_PAGES, MAX_PAGE_GLYPHS, FOOTER, _quote
from world import entry_ground_y, locate_region
import language

OUTPUT = ROOT / 'data/stag.rs'
REPORT = ROOT / '.hkpsx/stag.json'
ARRIVAL_GATE = 'door_stagExit'
MEET_KEY = 'STAG_MEET'
# `Arrive Pause` waits 1.0 s, then the `Arrive` clip (42 frames at 15 fps) runs to its trigger frame (`Shaking`) and
# to its end (`Shake`), then `Activate` waits 0.75 s before the Travel Range is on (`Activate 2`).
TICKS_PER_SECOND = 60


def q16(value):
    return round(value * 65536)


def _box(sc, gid, collider):
    off, size = collider['m_Offset'], collider['m_Size']
    corners = [sc.point(gid, off['x'] + dx, off['y'] + dy)[:2]
               for dx, dy in ((-size['x'] / 2, -size['y'] / 2), (size['x'] / 2, size['y'] / 2))]
    return [min(corners[0][0], corners[1][0]), min(corners[0][1], corners[1][1]),
            max(corners[0][0], corners[1][0]), max(corners[0][1], corners[1][1])]


def _trigger(sc, gid):
    boxes = [t for _cid, (k, t) in sc.objects.items()
             if k == 'BoxCollider2D' and t['m_GameObject']['m_PathID'] == gid and t['m_Enabled'] and t['m_IsTrigger']]
    if len(boxes) != 1:
        raise ValueError(f'{sc.gos[gid]["m_Name"]} has {len(boxes)} trigger boxes')
    return _box(sc, gid, boxes[0])


def _child(sc, gid, name):
    for ref in sc.transforms[sc.go_transform[gid]]['m_Children']:
        kid = sc.transforms[ref['m_PathID']]['m_GameObject']['m_PathID']
        if sc.gos[kid]['m_Name'] == name:
            return kid
    raise LookupError(f'{sc.gos[gid]["m_Name"]} has no {name} child')


def _clip_frames(source, sc, gid, clip_name):
    animator = next(t for _cid, (k, t) in sc.objects.items()
                    if k == 'tk2dSpriteAnimator' and t['m_GameObject']['m_PathID'] == gid)
    library = source.read(source.ref(sc.file, animator['library']))
    clip = next(c for c in library['clips'] if c['name'] == clip_name)
    return len(clip['frames']), clip['fps']


def station(source, catalog, prices, scene_name):
    """One admitted station scene: the bell box, the bell, the Stag and the arrival point."""
    sc = catalog.scene(scene_name)
    stag = catalog.object(sc, 'Stag')
    bell_box = catalog.object(sc, 'Station Bell')
    states, variables, scalar, actions, _ = _reader(catalog.fsm(sc, stag, 'Stag Control'))
    opened = variables['Station Opened Bool']
    position = variables['Station Position Number']
    # Check Position: present when stagPosition equals the station's number.
    reads = actions('Check Position', 'GetPlayerDataInt')
    if len(reads) != 1 or _word(reads[0]['intName']) != 'stagPosition':
        raise ValueError(f'{scene_name} Stag no longer checks stagPosition')
    if _word(actions('Opened?', 'SetPlayerDataInt')[0]['intName']) != 'stagPosition':
        raise ValueError(f'{scene_name} Stag no longer takes stagPosition as he arrives')
    meets = actions('Meeting', 'SetPlayerDataBool')
    if [_word(m['boolName']) for m in meets] != ['metStag']:
        raise ValueError(f'{scene_name} Stag Meeting no longer sets metStag')
    wait_arrive = scalar(actions('Arrive Pause', 'Wait')[0]['time'])
    wait_active = scalar(actions('Activate', 'Wait')[0]['time'])
    frames, fps = _clip_frames(source, sc, _child(sc, stag, 'Arrival Anim'), 'Arrive')
    arrive_ticks = round((wait_arrive + frames / fps + wait_active) * TICKS_PER_SECOND)
    # Stag Bell: the box's field must be the Stag's, and its toll the Prices row it names.
    b_states, b_vars, b_scalar, b_actions, _ = _reader(catalog.fsm(sc, bell_box, 'Stag Bell'))
    if b_vars['PlayerData Bool'] != opened:
        raise ValueError(f'{scene_name}: the bell opens {b_vars["PlayerData Bool"]}, the Stag reads {opened}')
    writes = [(_word(a.get('boolName')) or _word(a.get('intName'))) for a in
              b_actions('Yes', 'SetPlayerDataBool') + b_actions('Yes', 'IncrementPlayerDataInt')]
    if writes != ['$PlayerData Bool', 'stationsOpened']:
        raise ValueError(f'{scene_name} bell Yes writes {writes}')
    price_key = b_vars['Price String Name']
    bell = _child(sc, bell_box, 'Bell')
    b2_states, _, b2_scalar, b2_actions, _ = _reader(catalog.fsm(sc, bell, 'Bell Control'))
    if not any(_word(a['sendEvent']) == 'STAG BELL RUNG' for a in b2_actions('Ring R', 'SendEventByName')):
        raise ValueError(f'{scene_name} Bell no longer rings the Stag')
    travel = _child(sc, stag, 'Travel Range')
    marker = sc.point(_child(sc, stag, 'Prompt Marker Trv'))
    listen = sc.point(_child(sc, stag, 'Prompt Marker'))
    box_marker = sc.point(_child(sc, bell_box, 'Prompt Marker'))
    return {
        'scene_name': scene_name, 'file': catalog.files[scene_name], 'stag': stag,
        'position': position, 'opened': opened, 'price_key': price_key, 'toll': prices[price_key],
        'serialized_toll': b_vars['Toll Cost'],
        'box': _trigger(sc, bell_box), 'box_marker': [box_marker[0], box_marker[1]],
        'bell': _trigger(sc, bell), 'travel_range': _trigger(sc, travel),
        'marker': [marker[0], marker[1]], 'arrive_ticks': arrive_ticks,
        'listen_box': _trigger(sc, stag), 'listen_marker': [listen[0], listen[1]],
        'location_key': location_key(catalog, sc, stag, position),
        'mirrored': sc.world(sc.go_transform[stag])[0][0] < 0,
    }


def location_key(catalog, sc, stag, position):
    """The line `Convo Choice` says at this station: its IntSwitch on `stagPosition`, the state, its key."""
    states, _, _, actions, transition = _reader(catalog.fsm(sc, stag, 'Conversation Control'))
    reads = actions('Convo Choice', 'GetPlayerDataInt')
    if len(reads) != 1 or _word(reads[0]['intName']) != 'stagPosition':
        raise ValueError('the Stag\'s Convo Choice no longer reads stagPosition')
    switch = dict(_int_switch(actions('Convo Choice', 'IntSwitch')[0]))
    state = transition('Convo Choice', switch[position])
    lines = [e for e in _lines(states[state], {}) if e['action'] == 'CallMethodProper']
    if len(lines) != 1 or lines[0]['sheet'] != 'Stag':
        raise ValueError(f'the Stag\'s {state} speaks {lines}')
    if not any(_word(a['boolVariable']) == '$Location Convo' for a in actions(state, 'SetBoolValue')):
        raise ValueError(f'the Stag\'s {state} no longer marks the location line said')
    return lines[0]['key']


def station_scenes(catalog):
    """Every admitted scene that holds a station (a `Stag` with `Stag Control`), in catalogue order."""
    from quality import SCENE_TABLE
    from shops import _contains
    # A byte scan first, so only the scenes that name the FSM are parsed.
    return [row for row in SCENE_TABLE if _contains(catalog.source.directory / row['file'], b'Stag Control')
            and any(k == 'PlayMakerFSM' and t['fsm']['name'] == 'Stag Control'
                    for k, t in catalog.scene(row['scene_name']).objects.values())]


def station_bells(source=None):
    """The bell boxes as toll machines for host/tolls.py: scene id, box, marker, toll, opened field, question."""
    source = source or Source()
    catalog = Catalog(source)
    prices, _menu = resources(source)
    prompts = language.sheet(source, 'Prompts')
    rows = []
    for row in station_scenes(catalog):
        s = station(source, catalog, prices, row['scene_name'])
        rows.append({'scene_id': row['scene_id'], 'scene_name': row['scene_name'], 'box': s['box'],
                     'marker': s['box_marker'], 'price': s['toll'], 'field': s['opened'],
                     'question': prompts['TOLLBOOTH_STAG'], 'question_key': 'TOLLBOOTH_STAG',
                     'source': f'{s["file"]}:Station Bell'})
    return rows


def menu_labels(source):
    """The stag menu's row labels: its prefab's SetTextMeshProGameText rows (StagMenu sheet), by row name."""
    f = source.file('resources.assets')
    labels = {}
    for o in f.objects.values():
        if o.type.name != 'MonoBehaviour' or source.typename(o) != 'SetTextMeshProGameText':
            continue
        t = source.read(o)
        if t.get('sheetName') != 'StagMenu':
            continue
        name = f.objects[t['m_GameObject']['m_PathID']].read().m_Name
        labels.setdefault(name, t['convName'])
    return labels


def cook(regions=None):
    """`regions` is the region report (data/regions.json when None)."""
    from cornifer import player_fields
    source = Source()
    catalog = Catalog(source)
    prices, menu = resources(source)
    fields = player_fields()
    if regions is None:
        regions = json.loads((ROOT / 'data/regions.json').read_text())
    by_name = {s['scene_name']: s for s in regions['scenes']}
    stations, left_out = [], []
    for row in station_scenes(catalog):
        # Dirtmouth's Stag stands mirrored: his boxes and markers are world points either way, and his art is cooked
        # mirrored (host/npc_sources.py `append_npc_art`).
        s = station(source, catalog, prices, row['scene_name'])
        gates = [g for g in by_name[row['scene_name']]['gates'] if g['name'] == ARRIVAL_GATE]
        if len(gates) != 1:
            raise ValueError(f'{row["scene_name"]} has {len(gates)} {ARRIVAL_GATE} gates')
        x, y = gates[0]['position'][:2]
        ground = entry_ground_y(row['file'], x, y)
        if ground is None:
            raise ValueError(f'{row["scene_name"]} {ARRIVAL_GATE}: no ground under the arrival')
        region = locate_region(regions['regions'], row['scene_id'], [x, ground])
        if region is None:
            raise ValueError(f'{row["scene_name"]} {ARRIVAL_GATE}: no view holds the arrival')
        if not regions['regions'][region].get('doors'):
            # The arrival is a door entry: the guest plays `Exit Door To Idle` from the view's door clips.
            raise ValueError(f'{row["scene_name"]} {ARRIVAL_GATE}: view {region + 1} was cooked without the door clips')
        for name in (s['opened'],):
            if name not in fields:
                raise ValueError(f'game/src/player_data.rs keeps no {name}')
        npc = [n for r in regions['regions'] if r['scene_id'] == row['scene_id']
               for n in r.get('npcs', []) if n['name'] == 'Stag']
        s.update(scene_id=row['scene_id'], spawn=[x, ground], region=region,
                 source_id=npc[0]['game_object'] if npc else s['stag'])
        stations.append(s)
    # The destinations, from the Crossroads station's own Stag Control (every station carries the same table).
    control = catalog.fsm(catalog.scene('Crossroads_47'), catalog.object(catalog.scene('Crossroads_47'), 'Stag'),
                          'Stag Control')
    states, _, scalar, actions, _ = _reader(control)
    rows_named, gates = stag_menu_gates(menu)
    labels = menu_labels(source)
    words = language.sheet(source, 'StagMenu')
    by_position = {s['position']: i for i, s in enumerate(stations)}
    menu_rows = []
    for t in states['Check Result']['transitions']:
        choice, state = t['fsmEvent']['name'], t['toState']
        if not state:
            continue
        position = scalar(actions(state, 'SetIntValue')[0]['intValue'])
        scene = scalar(actions(state, 'SetStringValue')[0]['stringValue'])
        gate = gates.get(choice)
        if position not in by_position or (gate and gate not in fields):
            left_out.append({'row': choice, 'scene': scene, 'gate': gate,
                             'reason': 'its station is not in the admitted scenes' if position not in by_position
                             else 'the port keeps no field of its gate'})
            continue
        if stations[by_position[position]]['scene_name'] != scene:
            raise ValueError(f'{choice} names {scene}, but position {position} is another station')
        label = words[labels[choice]]
        menu_rows.append({'choice': choice, 'label': label, 'station': by_position[position],
                          'gate': gate})
    if not menu_rows:
        raise ValueError('no stag menu row is reachable')
    stag_sheet = language.sheet(source, 'Stag')
    advances = font_advances(source)

    # One byte string with line and page tables, as Sly's and Salubra's: the whole text rides the `toll` module.
    text, line_starts, page_starts = [''], [], []

    def pages_of(key):
        pages = _pages(stag_sheet[key], advances)
        if not 1 <= len(pages) <= MAX_PAGES:
            raise ValueError(f'{key} needs {len(pages)} pages')
        first = len(page_starts)
        for page in pages:
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{key} exceeds the panel glyph budget')
            page_starts.append(len(line_starts))
            for line in page:
                _quote(line)  # printable ASCII only: the guest reads the bytes as a str
                line_starts.append(len(text[0]))
                text[0] += line
        return f'[{first}, {len(page_starts)}]'
    pages = pages_of(MEET_KEY)
    # `Exhausted`: what he says once this visit's location line is said.
    control = catalog.fsm(catalog.scene('Crossroads_47'), catalog.object(catalog.scene('Crossroads_47'), 'Stag'),
                          'Conversation Control')
    end = [e for e in _lines({s['name']: s for s in control['states']}['Exhausted'], {})
           if e['action'] == 'CallMethodProper']
    if len(end) != 1:
        raise ValueError('the Stag\'s Exhausted changed')
    end_key = end[0]['key']
    box = lambda b: '[' + ','.join(str(q16(v)) for v in b) + ']'
    out = ['// Generated by host/stag.py from the local Windows source; no retail payload is embedded.',
           'pub struct Station {',
           '    pub scene: usize,',
           '    /// `Station Position Number`, which `stagPosition` holds while the Stag is here.',
           '    pub position: i32,',
           '    /// `Station Opened Bool`: the player_data field the bell box\'s `Yes` sets.',
           '    pub opened: usize,',
           '    /// The `Bell` child\'s trigger, which a nail hit rings (Q16 world units).',
           '    pub bell: [i32; 4],',
           '    /// The Stag\'s `Travel Range` and its `Prompt Marker Trv`.',
           '    pub travel: [i32; 4],',
           '    pub marker: [i32; 2],',
           '    /// The cooked Stag NPC (npc_sources DRAWN), which is drawn only while he is here.',
           '    pub source: u32,',
           '    /// door_stagExit\'s grounded point and the region holding it: where a ride ends.',
           '    pub spawn: [i32; 2],',
           '    pub region: usize,',
           '    /// STAG BELL RUNG to `Activate 2`: `Arrive Pause`, the `Arrive` clip, `Activate`\'s wait.',
           '    pub arrive_ticks: u16,',
           '    /// His own `npc_control` box (`Listen`) and its `Prompt Marker`.',
           '    pub listen: [i32; 4],',
           '    pub listen_marker: [i32; 2],',
           '    /// `Convo Choice`\'s line for this station: its first page and the page after its last.',
           '    pub location: [u8; 2],',
           '}',
           'pub struct Row {',
           '    pub label: &\'static str,',
           '    /// Index into `STATIONS`.',
           '    pub station: u8,',
           '    /// `UI List Stag` hides the row until this field is set; None for Dirtmouth.',
           '    pub listed_when: Option<usize>,',
           '}',
           'pub static STATIONS: &[Station] = &[']
    for s in stations:
        out.append('    Station { scene: %d, position: %d, opened: %d, bell: %s, travel: %s, marker: [%d, %d], '
                   'source: %d, spawn: [%d, %d], region: %d, arrive_ticks: %d, listen: %s, listen_marker: [%d, %d], '
                   'location: %s },' % (
                       s['scene_id'], s['position'], fields[s['opened']], box(s['bell']), box(s['travel_range']),
                       q16(s['marker'][0]), q16(s['marker'][1]), s['source_id'], q16(s['spawn'][0]),
                       q16(s['spawn'][1]), s['region'], s['arrive_ticks'], box(s['listen_box']),
                       q16(s['listen_marker'][0]), q16(s['listen_marker'][1]), pages_of(s['location_key'])))
    out.append('];')
    out.append('/// The stag menu, in `Check Result`\'s order.')
    out.append('pub static MENU: &[Row] = &[')
    for r in menu_rows:
        listed = f'Some({fields[r["gate"]]})' if r['gate'] else 'None'
        out.append(f'    Row {{ label: {_quote(r["label"])}, station: {r["station"]}, listed_when: {listed} }},')
    out.append('];')
    out.append(f'pub static TITLE: &str = {_quote(words["STATIONS"])};')
    end_pages = pages_of(end_key)
    out.append('/// STAG_MEET, the `Meeting` conversation (and `Conversation Control`\'s `Meet`): first page, page after.')
    out.append('pub const MEET: [u8; 2] = ' + pages + ';')
    out.append(f'/// {end_key}, `Exhausted`.')
    out.append('pub const END_SPEAK: [u8; 2] = ' + end_pages + ';')
    line_starts.append(len(text[0]))
    page_starts.append(len(line_starts) - 1)
    if len(text[0]) >= 1 << 16 or len(page_starts) >= 255:
        raise ValueError('the stag text tables outgrew their index types')
    blob = text[0].replace('\\', '\\\\').replace('"', '\\"')
    out.append('pub const MAX_LINES: usize = %d;' % max(page_starts[i + 1] - page_starts[i]
                                                        for i in range(len(page_starts) - 1)))
    out.append(f'pub static STAG_TEXT: [u8; {len(text[0])}] = *b"{blob}";')
    out.append(f'pub static STAG_LINES: [u16; {len(line_starts)}] = [{", ".join(map(str, line_starts))}];')
    out.append(f'pub static STAG_PAGES: [u8; {len(page_starts)}] = [{", ".join(map(str, page_starts))}];')
    OUTPUT.write_text('\n'.join(out) + '\n')
    dump(REPORT, {'format': 'HKSTAG01', 'stations': stations, 'menu': menu_rows, 'left_out': left_out,
                  'sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
                  'limitations': ['The bell box\'s Box_disappear, the grate and Bell_stand_appear clips are not played',
                                  'The Stag\'s Arrive clip and Arrival Dust are not drawn: he appears when it ends',
                                  'Cinematic_Stag_travel is a fade, not the cinematic',
                                  'Of his own conversation only Meet, the station line and Exhausted are cooked: '
                                  'Remember, Hope, Tiso, Tram and Flower need what the first part cannot reach']})
    print(f'Stag: {len(stations)} stations, {len(menu_rows)} menu rows, {len(left_out)} left out', flush=True)


if __name__ == '__main__':
    cook()
