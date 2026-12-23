"""Cook the conversations one NPC speaks into the guest's panel table.

The guest already renders a bounded dialogue panel for the Tutorial tablets
(host/read_points.py, game/src/dialogue.rs). An NPC conversation is that same
panel with a different page list, so only the list is cooked here: the entries
`Conversation Control` reaches, decrypted and wrapped to the same Perpetua cell
advances the tablet pages use.

Not one list but a chain. `Conversation Control` picks its line from PlayerData
and the state it picks writes the flag that changes the next pick, so the port
cooks every conversation npcs.py can decide in turn and remembers per NPC how
far along the chain a save has got. The last one in the chain is the one the
source repeats forever, so the cursor saturates there.

On top of the chain, `Convo Choice` itself is resolved into rows
(`npcs.choice_rows`): every branch whose answer the port can change in play
(its PlayerData, the spells, the visited areas, the NPC's own chain flags and
its scene-long FSM latches) is tested by the guest when CONVO START comes, in
the FSM's own priority order, and the branches on PlayerData the port never
writes keep their fresh-save answer. That is what gives Elderbug his news (Sly
home, the map shop open) and his hint for where to go next.

Not cooked: the yes/no box.
"""
import hashlib, json, re
from source import ROOT, dump
from language import sheet as language_sheet
from npcs import CONVO_FSM, DEACTIVATORS, _fsms, choice_rows, conversation_chain, playerdata_defaults
from npcs import CONTROL_FSM, _enabled, action_parameters, fsm_variables
from read_points import wrap_page

# Same panel as the tablets, so the same page and glyph bounds hold.
MAX_PAGES = 8
MAX_PAGE_GLYPHS = 384
FOOTER = 'X:NextO:Close'
# The persistent cursor is two bits per NPC in one 32-bit save word, so these
# are the save record's bounds and not the panel's. game/src/npc_state.rs
# declares the same two, and dialogue.rs refuses to link a table past either,
# so a disagreement fails the guest build rather than wrapping one NPC's
# progress into the next one's.
CURSOR_BITS = 2
MAX_SLOTS = 32 // CURSOR_BITS
# Each cooked NPC's cursor slot, by its source object, in slot order. Append only, as player_data ids are: a slot is a
# position in the saved cursor word, so admitting an NPC must not move anyone else's progress (Sly in Room_shop came
# after Iselda and Quirrel had their slots; Quirrel at the Black Egg and Zote in Dirtmouth after that).
SLOTS = ('level7:1001', 'level73:177', 'level12:8', 'level36:92', 'level17:13', 'sharedassets148.assets:35',
         'level19:593', 'level7:301')

# NPCs whose conversations outnumber the two-bit cursor and count on PlayerData the port keeps under its own names
# (game/src/player_data.rs): their choice rows test and write those fields, and only the conversation they repeat at the
# end stays on the chain. Quirrel at the Black Egg: metQuirrel, then quirrelEggTemple 1 to 4.
FIELD_COUNTED = {'level19:593': 5}
# The room code module that carries each scene's conversations (host/code_modules.py MODULES): the text and the tables
# ride in the room, not in resident RAM. Dirtmouth's own; every other NPC room shares the second, except a room whose
# pool cannot also hold it, whose few lines stay resident (`npc_resident`, matched by no module pattern). Greenpath's
# Zote room (Fungus1_20_v02) has 2.5 KB of pool left beside its packs; the shared module is 12 KB. Sly's and
# Iselda's counters carry theirs in the shop module (`npc_shop`), which their rooms load for the window anyway.
TEXT_MODULES = {'Town': 'npc_town', 'Fungus1_20_v02': 'npc_resident', 'Room_shop': 'npc_shop', 'Room_mapper': 'npc_shop'}
TEXT_MODULE_DEFAULT = 'npc_rooms'


# The visited bools a choice may read, and the title card whose area they name (game/src/title_card.rs keeps
# an area's visited state; `title_cards.visited_bools` checks each pair against AreaTitleController's list).
VISITED_AREAS = {'visitedCrossroads': 'CROSSROADS', 'visitedGreenpath': 'GREENPATH',
                 'visitedDirtmouth': 'DIRTMOUTH'}
# Latch bits are one word in the guest's conversation state (npc_state.rs `Convo::latches`).
MAX_LATCHES = 32


def port_fields():
    """The original PlayerData names game/src/player_data.rs keeps (its `NAMES`, without the port's own)."""
    text = (ROOT / 'game/src/player_data.rs').read_text()
    found = re.search(r'pub const NAMES: \[&str; COUNT\] = \[(.*?)\];', text, re.S)
    if not found:
        raise ValueError('cannot read player_data::NAMES')
    return [n for n in re.findall(r'"([^"]+)"', found.group(1)) if not n.startswith('port.')]


def runtime_fields():
    """{PlayerData name: what the guest tests for it} for every field a choice may read at run time."""
    from title_cards import visited_bools
    known = visited_bools()
    for bool_name, area in VISITED_AREAS.items():
        if known.get(bool_name) != area:
            raise ValueError(f'AreaTitleController does not pair {bool_name} with {area}')
    runtime = {name: ('field', name) for name in port_fields()}
    # The port keeps no `hasSpell`: it is set with the first spell's level (the shrine's `Get Fireball`),
    # so any level above zero is the same answer.
    runtime['hasSpell'] = ('spell',)
    runtime.update({name: ('visited', area) for name, area in VISITED_AREAS.items()})
    return runtime


def _merge_adjacent(rows):
    """Drop a row whose next row answers the same and asks less: whatever the first matched, the second does."""
    out = []
    for row in rows:
        if out and (out[-1]['pages'], out[-1]['effects'], out[-1]['advance_page']) == \
                (row['pages'], row['effects'], row['advance_page']) and set(row['tests']) <= set(out[-1]['tests']):
            out.pop()
        out.append(row)
    return out


def choices(source, scene, npc, chain, advances, sheets, defaults, runtime, latches):
    """The NPC's `Convo Choice` as guest rows, and the conversations they add to its chain.

    `chain` is what `conversations` cooked (the cursor's conversations); a row whose pages are one of them plays
    that conversation, and any other gets a conversation of its own after them.
    """
    flags, values = {}, {}
    for index, conversation in enumerate(chain):
        for write in conversation['writes']:
            flags.setdefault(write['field'], index + 1)
            # An int the chain counts up (Quirrel's quirrelSlugShrine: 1, 2, 3): each value is the cursor after the
            # conversation that writes it.
            if write['action'] == 'SetPlayerDataInt':
                values.setdefault(write['field'], {})[write['value']] = index + 1
    rows = []
    for row in choice_rows(source, scene, npc['game_object'], flags, runtime, defaults, values):
        pages, first_page, starts = [], None, {}
        for index, entry in enumerate(row['entries']):
            key, sheet = entry.get('key'), entry.get('sheet')
            if not isinstance(key, str) or not isinstance(sheet, str):
                raise ValueError(f'{npc["name"]} chooses its key or sheet at runtime')
            if sheet not in sheets:
                sheets[sheet] = language_sheet(source, sheet)
            if index == row['effect_entry']:
                first_page = len(pages)
            starts[entry['state']] = len(pages)
            pages.extend(_pages(sheets[sheet][key], advances))
        if not 1 <= len(pages) <= MAX_PAGES:
            raise ValueError(f'{npc["name"]} choice needs {len(pages)} pages')
        tests = []
        for clause in row['tests']:
            tests.extend(clause)
        effects = []
        for made in row['effects']:
            if made[0] in ('latch', 'unlatch'):
                latches.setdefault((npc['game_object'], made[1]), len(latches))
                effects.append((made[0], latches[(npc['game_object'], made[1])]))
            else:
                effects.append(made)
        tests = tuple((('latch', latches.setdefault((npc['game_object'], sym[1]), len(latches)))
                       if sym[0] == 'latch' else sym, expect) for sym, expect in tests)
        rows.append({'pages': pages, 'starts': starts, 'tests': tests, 'effects': tuple(effects),
                     'advance_page': len(pages) if first_page is None else first_page,
                     'keys': [e['key'] for e in row['entries']], 'states': row['states']})
    if len(latches) > MAX_LATCHES:
        raise ValueError(f'{len(latches)} conversation latches exceed the guest\'s {MAX_LATCHES}')
    rows = _merge_adjacent(rows)
    conversations = [c['pages'] for c in chain]
    extra = []
    for row in rows:
        if row['pages'] not in conversations:
            conversations.append(row['pages'])
            extra.append({'pages': row['pages'], 'states': row['states'], 'starts': row['starts']})
        row['conversation'] = conversations.index(row['pages'])
    return rows, extra


# Rows of data/approaches.rs: the x in 1/64 unit, the offset in 1/32.
APPROACH_X, APPROACH_OFFSET = 64, 32
APPROACH_FSMS = ('npc_control', 'inspect_region', 'Shop Region')


def cook_approaches(source, report):
    """data/approaches.rs: where the Knight walks before a prompt answers (`Check Proximity`), for everything that speaks
    outside NPC_LINES: tablets, machines, doors, counters and the NPCs with a module of their own. npc_control and
    inspect_region stop him `Move To Offset` from their object, on `Hero Always` side or the nearer one, facing it; a
    `Shop Region` walks him to `Move To X` unless he is within half a unit of it and faces him `Face Hero Right`."""
    from scene import Scene
    rows = []
    for entry in report['scenes']:
        scene = Scene(source, entry['file'])
        for _cid, (kind, tree) in sorted(scene.objects.items()):
            if kind != 'PlayMakerFSM' or tree['fsm']['name'] not in APPROACH_FSMS:
                continue
            gid = tree['m_GameObject']['m_PathID']
            if not scene.active(gid) or f'{entry["file"]}:{gid}' in SLOTS:
                continue
            variables = fsm_variables(tree['fsm'])
            x, y = scene.point(gid)[:2]
            if tree['fsm']['name'] == 'Shop Region':
                x, offset, side = variables['Move To X'], 0, 0
                flags = 4 | (8 if variables['Face Hero Right'] else 0)
            else:
                offset = variables['Move To Offset']
                left, right = variables['Hero Always Left'], variables['Hero Always Right']
                if left and right:
                    raise ValueError(f'{scene.sid(gid)} requires both sides of it')
                flags = 1 if left else 2 if right else 0
            name = scene.gos[gid]['m_Name']
            rows.append((entry['scene_id'], round(y), round(x * APPROACH_X), round(offset * APPROACH_OFFSET), flags, name))
    if not rows or any(not 0 <= r[1] < 256 or not 0 <= r[2] < 65536 or not 0 <= r[3] < 256 for r in rows):
        raise ValueError('an approach does not fit its row')
    lines = ['// Generated by host/npc_dialogue.py: where the Knight stands before each prompt answers.',
             f'static APPROACHES:[Spot;{len(rows)}]=[']
    lines += [f'// {name}\nSpot{{scene:{scene},y:{y},x:{x},offset:{offset},flags:{flags}}},'
              for scene, y, x, offset, flags, name in rows]
    (ROOT / 'data/approaches.rs').write_text('\n'.join([*lines, '];', '']))


def cook_poses(report):
    """data/npc_poses.rs: per NPC, the slot each of host/npc_sources.py's ROLES took (game/src/npc_pose.rs)."""
    from npc_sources import ROLES, EXTRA
    rows = {}
    # Mender Bug Ctrl is bound to the one NPC in Crossroads_01. The same
    # sign is drawn in several camera views, each with its own draw index.
    mender = None
    signs = []
    for view, region in enumerate(report['regions']):
        if region['scene_name'] == 'Crossroads_01':
            path = ROOT / region.get('base_path', f'data/regions/region-{region["chunk_id"]:03}/room.hk')
            room = json.loads(path.with_name('scene.json').read_text())
            for i, draw in enumerate(room['draws']):
                if draw['source'] in ('level37:3602', 'level37:3842'):
                    signs.append((view, i, int(draw['source'] == 'level37:3842')))
        for npc in region.get('npcs', []):
            if npc['name'] == 'Mender Bug':
                if (mender is not None or region['scene_name'] != 'Crossroads_01' or
                        npc['source'] != 'level37:852' or
                        npc['slots'] != ['Idle', 'Startle', 'Fly', 'Death Air', 'Death Land']):
                    raise ValueError('Mender Bug placement or clip order changed')
                if not any(e['source'] == 'level37:3167' and e['a'] == [63, 10] and e['b'] == [40, 10]
                           for e in room['edges']):
                    raise ValueError('Mender Bug landing edge changed')
                mender = (region['scene_id'], npc['game_object'])
            slots = [0xFF] * len(ROLES)
            for slot, role in enumerate(npc['slots']):
                if role in ROLES:
                    slots[ROLES.index(role)] = slot | (0x80 if role in npc['settles'] else 0)
            if any(s != 0xFF for s in slots):
                key = (region['scene_id'], npc['game_object'])
                row = (npc['name'], round(npc['position'][0] * 65536), slots)
                if rows.setdefault(key, row) != row:
                    raise ValueError(f'{npc["name"]} is cooked with two clip tables')
    if len(rows) != len(EXTRA):
        raise ValueError(f'{len(rows)} NPCs cooked with extra clips, {len(EXTRA)} bound')
    if mender is None or {form for _, _, form in signs} != {0, 1}:
        raise ValueError('Mender Bug or his sign missing from Crossroads_01')
    lines = ['// Generated by host/npc_dialogue.py: the clip slot each pose role took, by NPC.',
             f'pub const MENDER_SCENE:usize={mender[0]};',
             f'pub const MENDER_SOURCE:u32={mender[1]};',
             f'pub const MENDER_SIGNS:&[(u16,u16,u8)]=&{signs};',
             f'pub const ROLES:usize={len(ROLES)};',
             '/// Zote in Dirtmouth, who is there only once he has been rescued.',
             f'pub const ZOTE_TOWN:u32={next(source for (_s, source), row in rows.items() if row[0] == "Zote Town")};', f'pub static POSES:[Poses;{len(rows)}]=[']
    lines += [f'// {name}\nPoses{{scene:{scene},source:{source},x:{x},slots:{slots}}},'
              for (scene, source), (name, x, slots) in sorted(rows.items())]
    (ROOT / 'data/npc_poses.rs').write_text('\n'.join([*lines, '];', '']))


# The Jiji Door and Jiji (game/src/jiji.rs): the line tables' order, as (constant, key, sheet).
JIJI_TALKS = (('MEET1', 'MEET1', 'Jiji'), ('MEET2', 'MEET2', 'Jiji'), ('GREET', 'GREET', 'Jiji'),
              ('NOSHADE', 'NOSHADE', 'Jiji'), ('NOSHADE_REPEAT', 'NOSHADE_REPEAT', 'Jiji'),
              ('NO_EGGS', 'NO_EGGS', 'Jiji'), ('NO_EGGS_REPEAT', 'NO_EGGS_REPEAT', 'Jiji'),
              ('SHADE_OFFER', 'SHADE_OFFER', 'Jiji'), ('SHADE_OFFER_INTRO', 'SHADE_OFFER_INTRO', 'Jiji'),
              ('LOST_SHADE', 'LOST_SHADE', 'Jiji'), ('DECLINE', 'DECLINE', 'Jiji'),
              ('RITUAL_BEGIN', 'RITUAL_BEGIN', 'Jiji'), ('RITUAL_COMPLETED', 'RITUAL_COMPLETED', 'Jiji'),
              ('RITUAL_REPEAT', 'RITUAL_REPEAT', 'Jiji'), ('OFFER_QUESTION', 'JIJI_OFFER', 'Prompts'),
              ('KEY_QUESTION', 'JIJI_DOOR_KEY', 'Prompts'), ('DOOR_NOKEY', 'JIJI_DOOR_NOKEY', 'Prompts'))
# GlobalEnums.MapZone, by number, for the zones this disc's scenes carry.
MAP_ZONES = {2: 'KINGS_PASS', 3: 'CLIFFS', 4: 'TOWN', 5: 'CROSSROADS', 6: 'GREEN_PATH', 7: 'ROYAL_GARDENS',
             15: 'RESTING_GROUNDS', 16: 'CITY', 22: 'SHAMAN_TEMPLE'}


def cook_jiji(source, report):
    """data/jiji.rs for game/src/jiji.rs: the door's and Jiji's places, lines and timings.

    Jiji's `Check Location` sends the Shade's map zone to himself: a zone with a transition of that name says the line
    of the same key, any other falls to LOST_SHADE (`Not Found`). King's Pass has the transition but no state behind
    it, so it falls through too."""
    from language import sheet
    from npc_sources import _child, _component, _trigger
    from npcs import _descendants
    from scene import Scene
    from shops import _reader
    scenes = {s['scene_name']: s for s in report['scenes']}
    q = lambda v: round(v * 65536)
    box = lambda b: '[' + ','.join(str(q(v)) for v in b) + ']'
    point = lambda p: f'[{q(p[0])},{q(p[1])}]'
    town, room = scenes['Town'], scenes['Room_Ouiji']
    outside, inside = Scene(source, town['file']), Scene(source, room['file'])

    def one(scene, name):
        found = [gid for gid, go in scene.gos.items() if go['m_Name'] == name]
        if len(found) != 1:
            raise ValueError(f'{len(found)} objects named {name}')
        return found[0]

    def fsm(scene, gid):
        return next(tree['fsm'] for _cid, (kind, tree) in scene.objects.items() if kind == 'PlayMakerFSM'
                    and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == CONVO_FSM)

    door, jiji = one(outside, 'Jiji Door'), one(inside, 'Jiji NPC')
    # What the guest's states hold in ticks.
    for scene, gid, waits in ((outside, door, {'Yes': 0.5, 'Activate': 0.5, 'Tween Antic': 1.2, 'Slam End': 1.0}),
                              (inside, jiji, {'Return Pause': 2.0})):
        _states, _, scalar, actions, _ = _reader(fsm(scene, gid))
        for state, seconds in waits.items():
            found = [scalar(a['time']) for a in actions(state, 'Wait')]
            if len(found) != 1 or abs(found[0] - seconds) > 1e-3:
                raise ValueError(f'{state} waits {found}, not {seconds}')
    # `iTweenMoveBy` on the slab: `Tween Antic` (0, -1) over 1 s easeOutSine, `Slam` (0, -3.1) over 0.5 s easeInSine.
    drops = (1.0, 3.1)
    # The clips' lengths, from his library.
    animator = _component(inside, jiji, 'tk2dSpriteAnimator')
    clips = {c['name']: c for c in source.read(source.ref(inside.file, animator['library']))['clips']}
    ticks = {name: round(len(clips[name]['frames']) * 60 / clips[name]['fps'])
             for name in ('Approach', 'Summon Start', 'Summon End', 'Retreat')}
    if round(len(clips['Shade Form']['frames']) * 60 / clips['Shade Form']['fps']) != 120:
        raise ValueError('Shade Form no longer takes two seconds')
    control = {gid: fsm_variables(next(tree['fsm'] for _cid, (kind, tree) in scene.objects.items()
                                       if kind == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid
                                       and tree['fsm']['name'] == CONTROL_FSM))
               for scene, gid in ((outside, door), (inside, jiji))}
    # The zones.
    location = next(s for s in fsm(inside, jiji)['states'] if s['name'] == 'Check Location')
    known = {t['fsmEvent']['name'] for t in location['transitions'] if t['toState'] == 'Found shade'}
    places = []
    for entry in sorted(report['scenes'], key=lambda s: s['scene_id']):
        zones = [tree['mapZone'] for _cid, (kind, tree) in Scene(source, entry['file']).objects.items()
                 if kind == 'SceneManager']
        if len(zones) != 1 or zones[0] not in MAP_ZONES or entry['scene_id'] != len(places):
            raise ValueError(f'{entry["scene_name"]} has map zones {zones}')
        places.append(MAP_ZONES[zones[0]] if MAP_ZONES[zones[0]] in known else 'LOST_SHADE')
    talks = list(JIJI_TALKS) + [(zone, zone, 'Jiji') for zone in sorted(set(places) - {'LOST_SHADE'})]
    # The text: one byte string, its lines, its pages and each talk's first page.
    advances = font_advances(source)
    words = {name: sheet(source, name) for name in ('Jiji', 'Prompts')}
    text, line_starts, page_starts, firsts = '', [], [], []
    for _constant, key, name in talks:
        firsts.append(len(page_starts))
        for page in _pages(words[name][key], advances):
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{key} exceeds the panel glyph budget')
            page_starts.append(len(line_starts))
            for line in page:
                _quote(line)
                line_starts.append(len(text))
                text += line
    firsts.append(len(page_starts))
    line_starts.append(len(text))
    page_starts.append(len(line_starts) - 1)
    if len(line_starts) > 256 or len(page_starts) > 255:
        raise ValueError('the Jiji text tables outgrew their index types')
    max_lines = max(b - a for a, b in zip(page_starts, page_starts[1:]))
    blob = text.replace('\\', '\\\\').replace('"', '\\"')
    # The slab's cooked draws, per view.
    sprite = {outside.sid(cid) for cid, (kind, tree) in outside.objects.items() if kind == 'SpriteRenderer'
              and tree['m_GameObject']['m_PathID'] in [_child(outside, door, 'Sprite'),
                                                       *_descendants(outside, _child(outside, door, 'Sprite'))]}
    views = []
    for slot, region in enumerate(report['regions']):
        if region['scene_id'] == town['scene_id']:
            drawn = json.loads((ROOT / f'data/regions/region-{region["chunk_id"]:03}/scene.json').read_text())['draws']
            found = [i for i, d in enumerate(drawn) if d['source'] in sprite]
            if found:
                views.append((slot, found))
    if not views:
        raise ValueError('no view draws the Jiji Door')
    marker = {door: outside.point(_child(outside, door, 'Prompt Marker')),
              jiji: inside.point(_child(inside, jiji, 'Prompt Marker'))}
    lines = ['// Generated by host/npc_dialogue.py `cook_jiji` from the local Windows source; no retail payload is embedded.',
             f'pub const DOOR_SCENE:usize={town["scene_id"]};', f'pub const JIJI_SCENE:usize={room["scene_id"]};',
             f'pub const JIJI_SOURCE:u32={jiji};',
             f'pub const DOOR_AT:[i32;2]={point(outside.point(door))};',
             f'pub const JIJI_AT:[i32;2]={point(inside.point(jiji))};',
             f'pub const DOOR_BOUNDS:[i32;4]={box(_trigger(outside, door))};',
             f'pub const JIJI_BOUNDS:[i32;4]={box(_trigger(inside, jiji, shut=True))};',
             '/// His `Approach Range` box.',
             f'pub const JIJI_RANGE:[i32;4]={box(_trigger(inside, one(inside, "Approach Range")))};',
             f'pub const DOOR_MARKER:[i32;2]={point(marker[door])};', f'pub const JIJI_MARKER:[i32;2]={point(marker[jiji])};',
             f'pub const DOOR_LABEL:&str={_quote(control[door]["Prompt Name"])};',
             f'pub const JIJI_LABEL:&str={_quote(control[jiji]["Prompt Name"])};',
             '/// `Yes` moves the owed Shade here (`shadePosition`), and the Knight walks left to `WATCH_X`.',
             f'pub const SHADE_AT:[i32;2]={point((25.1017, 10.59))};', f'pub const WATCH_X:i32={q(21.64)};',
             '/// Where the `Shade Form` sprite plays.',
             f'pub const FORM_AT:[i32;2]={point(inside.point(one(inside, "Shade Form")))};',
             f'pub const RISE_TICKS:u16={ticks["Approach"]};', f'pub const CAST_START_TICKS:u16={ticks["Summon Start"]};',
             f'pub const CAST_END_TICKS:u16={ticks["Summon End"]};', f'pub const SINK_TICKS:u16={ticks["Retreat"]};',
             f'pub const DROP_ANTIC:i32={q(drops[0])};', f'pub const DROP_SLAM:i32={q(drops[1])};',
             f'pub const MAX_LINES:usize={max_lines};',
             '/// (catalogue slot, the slab\'s cooked draws in that view).',
             f'pub static DOOR_DRAWS:[(u16,&[u16]);{len(views)}]=['
             + ','.join(f'({slot},&{found})' for slot, found in views) + '];']
    lines += [f'pub const {constant}:u8={i};' for i, (constant, _key, _sheet) in enumerate(talks)]
    lines += ['/// The line that names the place, by the scene the Shade stands in.',
              f'pub static SHADE_PLACE:[u8;{len(places)}]=[{",".join(places)}];',
              '/// Each line\'s first page, then the end.',
              f'pub static TALKS:[u8;{len(firsts)}]={firsts};',
              f'pub static JIJI_TEXT:[u8;{len(text)}]=*b"{blob}";',
              f'pub static JIJI_LINES:[u16;{len(line_starts)}]={line_starts};',
              f'pub static JIJI_PAGES:[u8;{len(page_starts)}]={page_starts};']
    (ROOT / 'data/jiji.rs').write_text('\n'.join(lines) + '\n')


def cook_report(source, report):
    """What reads the whole region report rather than the placed talkers."""
    cook_poses(report)
    cook_approaches(source, report)
    cook_jiji(source, report)


# `To Shop` (Iselda's and Salubra's `Conversation Control`) broadcasts this as the meeting ends: the counter's
# `Shop Region` opens its shelf (game/src/shop.rs `request_shelf`).
SHOP_OPEN = 'DO SHOP OPEN'
# The voice actions a conversation state plays, and where their clip parameters live: an FsmObject
# (`AudioPlayerOneShotSingle.audioClip`, type 24) or an element of an object array (`AudioPlayerOneShot.audioClips`,
# type 5).
VOICE_ACTIONS = ('AudioPlayerOneShot', 'AudioPlayerOneShotSingle')


def voice_events():
    """{source clip name: scene_sfx event name} for every clip host/hk-cook/src/scene_sfx.rs cooks."""
    text = (ROOT / 'host/hk-cook/src/scene_sfx.rs').read_text()
    return {clip: name for name, clip in re.findall(r'ev\(\s*"(\w+)",\s*"[^"]+",\s*-?\d+,\s*"([^"]+)"', text)}


def state_extras(source, scene, gid, names):
    """What a conversation's states do beyond speaking: the voice clips they play (source names, in order) and
    whether one of them opens the shop (`SHOP_OPEN`)."""
    from npcs import _fsms, _enabled, _word
    from focus import action_fields
    _cid, convo = _fsms(scene, gid)[CONVO_FSM]
    states = {s['name']: s for s in convo['states']}
    clips, shop = [], False
    for name in names:
        data = states[name]['actionData']
        for index, kind in _enabled(states[name]):
            if kind == 'SendEventByName' and _word(action_fields(data, index).get('sendEvent')) == SHOP_OPEN:
                shop = True
            if kind not in VOICE_ACTIONS:
                continue
            start = data['actionStartIndex'][index]
            end = data['actionStartIndex'][index + 1] if index + 1 < len(data['actionNames']) else len(data['paramName'])
            for i in range(start, end):
                kind_code, pos = data['paramDataType'][i], data['paramDataPos'][i]
                ref = (data['fsmObjectParams'][pos].get('value') if kind_code == 24
                       else data['unityObjectParams'][pos] if kind_code == 5 else None)
                if not ref or not ref.get('m_PathID'):
                    continue
                clip = source.ref(scene.file, ref)
                if source.typename(clip) == 'AudioClip':
                    clips.append(source.read(clip)['m_Name'])
    return list(dict.fromkeys(clips)), shop


def page_cues(source, scene, npc, conversation, events):
    """Map source states onto wrapped pages. Alternatives within one state
    share a draw. A later state starts a new draw when its first page opens."""
    from npcs import _word
    from focus import action_fields
    gid = npc['game_object']
    states = {s['name']: s for s in _fsms(scene, gid)[CONVO_FSM][1]['states']}
    voices, missing, shop = {}, [], False
    # A shared Talk slot (Myla) plays only after the FSM explicitly starts it.
    # Elderbug's directional pair starts in Check Direction before the box opens.
    single = npc.get('clips', [])[1:3] == ['Talk', 'Talk']
    talk = 0 if single else (1 << len(conversation['pages'])) - 1
    for name in conversation['states']:
        page = conversation['starts'].get(name, 0)
        clips, opens = state_extras(source, scene, gid, [name])
        shop |= opens
        missing.extend(c for c in clips if c not in events)
        if available := [events[c] for c in clips if c in events]:
            if page in voices:
                raise ValueError(f'{npc["name"]} has simultaneous voice cues on page {page}')
            voices[page] = available
        if single and name in conversation['starts']:
            for index, kind in _enabled(states[name]):
                if kind == 'Tk2dPlayAnimation':
                    clip = _word(action_fields(states[name]['actionData'], index).get('clipName'))
                    rest = (1 << len(conversation['pages'])) - (1 << page)
                    if clip == 'Talk':
                        talk |= rest
                    elif clip == 'Talk End':
                        talk &= ~rest
    conversation.update(voices=voices, voice_uncooked=missing, shop=shop, talk_pages=talk)


def font_advances(source):
    """The panel's Perpetua cell advances, as hk-cook dialogue-art cooked them.

    The cooker writes the glyph strip and data/font-metrics.json together;
    read_points.py links the same advances into data/read_points.rs. Wrapping
    to a different width here would overflow the same panel, so the table the
    guest links is checked against the cooked one instead of two copies being
    trusted to stay equal.
    """
    advances = json.loads((ROOT / 'data/font-metrics.json').read_text())['advances']
    generated = ROOT / 'data/read_points.rs'
    if generated.is_file():
        found = re.search(r'ADVANCES:\[u8;95\]=\[([^\]]*)\]', generated.read_text())
        if not found or [int(v) for v in found.group(1).split(',')] != advances:
            raise ValueError('the tablet and NPC panels disagree on the font advances')
    return advances


def _pages(text, advances):
    """One localization entry as panel pages; `<page>` is the authored break."""
    return [wrapped for page in text.split('<page>') for wrapped in wrap_page(page, advances)]


def _gate_fields(sc):
    """Every PlayerData bool this scene's load-time gates read.

    activation.py answers those gates once, at cook time, so a conversation that
    writes one of them would move a gate the cooked world has already committed
    to. Refusing is the only honest answer while the port cannot re-evaluate it.
    """
    return {tree['boolName'] for _cid, (typ, tree) in sc.objects.items()
            if typ in DEACTIVATORS and isinstance(tree.get('boolName'), str)}


def conversations(source, scene, npc, advances, sheets, defaults=None):
    """One NPC's conversation chain as panel pages.

    Each conversation carries the page its own PlayerData write happens on,
    because PlayMaker performs a state's `SetPlayerDataBool` as it enters, before
    the DialogueBox call beside it has spoken. That page is where the guest
    advances the cursor, so the port writes the flag exactly where the source
    does rather than when the panel closes.
    """
    counted = FIELD_COUNTED.get(npc.get('source'))
    chain = conversation_chain(source, scene, npc['game_object'], defaults, *([counted] if counted else []))
    if counted:
        kept = set(port_fields())
        unkept = {write['field'] for c in chain for write in c['writes']} - kept
        if unkept:
            raise ValueError(f'{npc["name"]} counts on {sorted(unkept)}, which the port does not keep')
        chain = [dict(chain[-1], writes=[])]
    gated = _gate_fields(scene)
    cooked = []
    for index, conversation in enumerate(chain):
        pages, advance_page, starts = [], None, {}
        for entry in conversation['entries']:
            key, sheet = entry.get('key'), entry.get('sheet')
            if not isinstance(key, str) or not isinstance(sheet, str) or not key or not sheet:
                raise ValueError(f'{npc["name"]} chooses its key or sheet at runtime')
            if sheet not in sheets:
                sheets[sheet] = language_sheet(source, sheet)
            if key not in sheets[sheet]:
                raise ValueError(f'EN_{sheet} has no {key}')
            written = [write['field'] for write in entry['writes']]
            moves_a_gate = sorted(set(written) & gated)
            if moves_a_gate:
                raise ValueError(f'{npc["name"]} writes {moves_a_gate}, which this scene '
                                 'gates an object on at load')
            if written and advance_page is None:
                advance_page = len(pages)
            starts[entry['state']] = len(pages)
            pages.extend(_pages(sheets[sheet][key], advances))
        if not 1 <= len(pages) <= MAX_PAGES:
            raise ValueError(f'{npc["name"]} conversation {index} needs {len(pages)} pages; '
                             f'the panel budget is {MAX_PAGES}')
        for page in pages:
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{npc["name"]} conversation {index} exceeds the panel glyph budget')
        # The terminal conversation never advances the cursor, and neither does
        # one whose only writes the source has already made; both encode as a
        # page the panel cannot reach.
        if conversation['terminal']:
            advance_page = None
        cooked.append(dict(conversation, pages=pages, starts=starts,
                           advance_page=len(pages) if advance_page is None else advance_page))
    return cooked


def _hero_alignment(source, scene, gid):
    """Audit the Knight's movement before Convo Start, including runtime prefabs."""
    component, instance = _fsms(scene, gid)[CONTROL_FSM]
    variables = fsm_variables(instance)
    left, right = variables['Hero Always Left'], variables['Hero Always Right']
    if left and right:
        raise ValueError(f'{scene.sid(gid)} requires both sides of the NPC')
    template = source.ref(scene.file, scene.objects[component][1]['fsmTemplate'])
    states = {s['name']: s for s in source.read(template)['fsm']['states']}

    def literal(state, kind, key):
        step = states[state]
        matches = [i for i, name in _enabled(step) if name == kind]
        if len(matches) != 1:
            raise ValueError(f'{state} needs one enabled {kind}')
        field = dict(action_parameters(step['actionData'], matches[0]))[key]
        if field['useVariable']:
            raise ValueError(f'{state} reads a variable for {kind}.{key}')
        return field['value']

    result = {'template': source.sid(template), 'offset': variables['Move To Offset'],
              'side': 'left' if left else 'right' if right else 'either'}
    for side, facing in [('Left', 'Right'), ('Right', 'Left')]:
        move, turn = 'Move Hero ' + side, 'Turn Hero ' + facing
        result[side.lower()] = {
            'velocity_x': literal(move, 'SetVelocity2d', 'x'),
            'timeout_seconds': literal(move, 'Wait', 'time'),
            'walk_clip': literal(move, 'Tk2dPlayAnimation', 'clipName'),
            'turn_clip': literal(turn, 'Tk2dPlayAnimation', 'clipName'),
            'turn_velocity_x': literal(turn, 'SetVelocity2d', 'x')}
    return result


def _hero_looks(scene, gid):
    """The hero clip the NPC's Conversation Control `Hero Look` state plays: 1 for `LookUp` (Elderbug), -1 for
    `LookDown` (Sly over his counter), 0 with no `Hero Look`."""
    fsm = _fsms(scene, gid).get(CONVO_FSM)
    if fsm is None:
        return 0
    for state in fsm[1]['states']:
        if state['name'] == 'Hero Look':
            clips = {p.get('value') for p in state['actionData'].get('fsmStringParams', [])}
            looks = [look for clip, look in (('LookUp', 1), ('LookDown', -1)) if clip in clips]
            if len(looks) != 1:
                raise ValueError(f'{scene.gos[gid]["m_Name"]}: `Hero Look` no longer plays one of LookUp or LookDown')
            return looks[0]
    return 0


def cook(source, scenes, npcs):
    """Write data/npc_lines.rs for the cooked NPC placements."""
    advances = font_advances(source)
    # Decompiled once: reading SetupNewPlayerData is not cheap and every walk
    # starts from the same fresh save.
    defaults = playerdata_defaults(source.directory / 'Managed/Assembly-CSharp.dll')
    sheets, records, audit = {}, [], []
    # A scripted NPC (npc_sources.SCRIPTED) speaks through its own module; it
    # takes no chain and no cursor slot, so the slots of the others hold.
    ordered = [n for n in npcs if not n.get('scripted')]
    # Zote is created at runtime, outside the static NPC placement bank. His prefab has its own
    # object namespace; use that for dialogue and audio references, keeping the King's scene id.
    zote = None
    for scene_id, sc in scenes.items():
        if sc.sid(1239) == 'level148:1239':  # Giant Buzzer
            from vengefly_king import zote_conversation
            prefab, zote = zote_conversation(source, scene_id)
            ordered.append(zote)
    unslotted = [n['source'] for n in ordered if n['source'] not in SLOTS]
    if unslotted:
        raise ValueError(f'NPCs {unslotted} have no cursor slot: append them to npc_dialogue.SLOTS')
    if len(SLOTS) > MAX_SLOTS:
        raise ValueError(f'{len(SLOTS)} NPC slots exceed the {MAX_SLOTS} save cursor slots')
    ordered.sort(key=lambda n: SLOTS.index(n['source']))
    runtime, latches, events = runtime_fields(), {}, voice_events()
    for npc in ordered:
        slot = SLOTS.index(npc['source'])
        scene = prefab if npc is zote else scenes[npc['scene_id']]
        chain = conversations(source, scene, npc, advances, sheets, defaults)
        rows, extra = choices(source, scene, npc, chain, advances, sheets, defaults,
                              runtime, latches)
        # Each conversation's voice (the clips its states play that scene_sfx cooks) and whether it ends at the
        # counter's shelf (`To Shop`).
        for conversation in chain + extra:
            page_cues(source, scene, npc, conversation, events)
        if len(chain) + len(extra) > 255:
            raise ValueError(f'{npc["name"]} has too many conversations')
        alignment = _hero_alignment(source, scene, npc['game_object'])
        # Self X is the FSM owner's position, which can differ from the drawn child.
        origin = 0 if npc is zote else scene.point(npc['game_object'])[0]
        records.append({'scene': npc['scene_id'], 'source_id': npc['game_object'],
                        'approach': (round(origin * 65536), round(alignment['offset'] * 65536),
                                     {'left': -1, 'right': 1, 'either': 0}[alignment['side']]),
                        'label': npc['prompt'], 'marker': npc['marker'],
                        'slot': slot, 'chain': chain, 'name': npc['name'],
                        'rows': rows, 'extra': extra,
                        # Conversation Control's `Hero Look` plays the hero's LookUp (Elderbug's) or LookDown (Sly's)
                        # before `Box Up`.
                        'look': _hero_looks(scene, npc['game_object']),
                        # metElderbug is the one source field an existing route
                        # asserts by name, so its slot stays addressable.
                        'writes_met_elderbug': any(write['field'] == 'metElderbug'
                                                   for write in chain[0]['writes'])})
        audit.append({'npc': npc['name'], 'source': npc['source'], 'scene': npc['scene_id'],
                      'hero_alignment': alignment,
                      'slot': slot, 'limitations': npc.get('limitations', []),
                      'conversations': [
                          {'terminal': c['terminal'], 'pages': len(c['pages']),
                           'advance_page': c['advance_page'], 'states': c['states'],
                           'voice': [e for group in c['voices'].values() for e in group],
                           'voice_pages': c['voices'], 'talk_pages': c['talk_pages'],
                           'voice_uncooked': c['voice_uncooked'], 'shop': c['shop'],
                           'stops_in': c['stops_in'], 'not_decoded': c['not_decoded'],
                           'entries': [{'key': e['key'], 'sheet': e['sheet'], 'state': e['state'],
                                        'writes': e['writes']} for e in c['entries']]}
                          for c in chain],
                      'choice': [{'tests': [[list(sym), expect] for sym, expect in r['tests']],
                                  'keys': r['keys'], 'conversation': r['conversation'],
                                  'advance_page': r['advance_page'],
                                  'effects': [list(e) for e in r['effects']]} for r in rows]})
    out = ['// Generated from the local Windows source; no retail payload is embedded.',
           '// Each module below is a room code module (host/code_modules.py): its text and tables are named statics,',
           '// so nothing of them is resident. `// <module> scene N` lines name the rooms that carry it.']
    from quality import SCENE_TABLE
    names = {scene['scene_id']: scene['scene_name'] for scene in SCENE_TABLE}
    groups = {}
    for record in records:
        module = TEXT_MODULES.get(names.get(record['scene']), TEXT_MODULE_DEFAULT)
        groups.setdefault(module, []).append(record)
    for module in sorted({TEXT_MODULE_DEFAULT, *TEXT_MODULES.values()}):
        out.extend(_text_module(module, groups.get(module, [])))
    out.append(f"const ZOTE_TRIGGER:[i32;4]={zote['bounds'] if zote else [0]*4};")
    out.append(f"const ZOTE_SOURCE:u32={zote['game_object'] if zote else 0};")
    witness = [r['slot'] for r in records if r['writes_met_elderbug']]
    # The town-elderbug route asserts the source field by name; this is the slot
    # its cursor lives in, so HK_MET_ELDERBUG stays a real answer.
    out.append('pub static MET_ELDERBUG_SLOT:Option<u8>=%s;'
               % ('None' if not witness else f'Some({witness[0]})'))
    path = ROOT / 'data/npc_lines.rs'
    path.write_text('\n'.join(out) + '\n')
    dump(ROOT / '.hkpsx/npc-lines.json', {
        'npcs': audit, 'sheets': sorted(sheets),
        'cursor_bits': CURSOR_BITS, 'max_slots': MAX_SLOTS,
        'output_sha256': hashlib.sha256(path.read_bytes()).hexdigest(),
        'adaptations': [
            'The entries of one conversation run as one page list in the tablet panel; '
            'the source closes and reopens the box between them',
            'Each NPC keeps a two-bit cursor in the bench save record instead of the '
            'source PlayerData bools its conversations write; nothing else in the port '
            'reads those fields',
            'A conversation the walk could not decide ends the chain, so an NPC repeats '
            'its last decided conversation where the source would move on',
            'Convo Choice is cooked as rows the guest tests on CONVO START; a branch on '
            'PlayerData the port never writes keeps its fresh-save answer forever',
            'An FSM latch (Elderbug\'s Given Hint) clears when the scene changes; the '
            'source also clears it when the same scene reloads (a death, a bench)'],
    })
    cook_hornet(source)
    print(f'Cooked {len(records)} NPCs, '
          f'{sum(len(r["chain"]) for r in records)} conversations, '
          f'{sum(len(c["pages"]) for r in records for c in r["chain"])} pages', flush=True)
    return records


def _text_module(module, records):
    """One room module's conversations as named statics: its text in one byte array, every slice a static of its own
    (a slice literal would be an unnamed constant, which the linker keeps resident)."""
    text, at, statics = bytearray(), {}, []
    def s(line):
        if any(not 32 <= ord(c) <= 126 for c in line):
            raise ValueError(f'panel text outside the cooked font: {line!r}')
        if line not in at:
            at[line] = len(text)
            text.extend(line.encode('ascii'))
        return f't(&T,{at[line]},{len(line)})'
    def named(kind, ty, items):
        if not items:
            return '&[]'
        name = f'{kind}{len(statics)}'
        statics.append(f'static {name}:[{ty};{len(items)}]=[{",".join(items)}];')
        return '&' + name
    def conversation(c, advance_page):
        pages = named('P', "&[&str]", [named('S', '&str', [s(line) for line in page]) for page in c['pages']])
        voices = named('W', '(u8,&[crate::scene_sfx::Sfx])',
                       [f'({page},{named("V", "crate::scene_sfx::Sfx", [f"crate::scene_sfx::{n.upper()}" for n in names])})'
                        for page, names in c['voices'].items()])
        return ('NpcConversation{pages:%s,advance_page:%d,voices:%s,talk_pages:%d,shop:%s}'
                % (pages, advance_page, voices, c['talk_pages'], 'true' if c['shop'] else 'false'))
    lines = []
    for record in records:
        chain = [conversation(c, c['advance_page']) for c in record['chain']]
        # A conversation only a choice row plays never moves the cursor by itself.
        chain += [conversation(c, len(c['pages'])) for c in record['extra']]
        rows = [('NpcChoice{tests:%s,conversation:%d,advance_page:%d,effects:%s}'
                 % (named('K', 'Test', ['Test{pred:%s,expect:%s}' % (_pred(sym), 'true' if expect else 'false')
                                        for sym, expect in r['tests']]),
                    r['conversation'], r['advance_page'], named('E', 'Effect', [_effect(e) for e in r['effects']])))
                for r in record['rows']]
        lines.append('NpcLines{scene:%d,source_id:%d,label:%s,marker:[%d,%d],slot:%d,look:%d,approach:(%d,%d,%d),'
                     'conversations:%s,choices:%s}'
                     % (record['scene'], record['source_id'], s(record['label']),
                        round(record['marker'][0] * 65536), round(record['marker'][1] * 65536),
                        record['slot'], record['look'], *record['approach'],
                        named('C', 'NpcConversation', chain), named('R', 'NpcChoice', rows)))
    out = [f'// {module} scene {scene}' for scene in sorted({r['scene'] for r in records})]
    out.append(f'pub mod {module} {{')
    out.append('use super::*;')
    out.append(f'static T:[u8;{len(text)}]=*b{_quote(text.decode("ascii"))};')
    out.extend(statics)
    out.append(f'pub static LINES:[NpcLines;{len(lines)}]=[{",".join(lines)}];')
    out.append('}')
    return out


def cook_hornet(source):
    """Write data/hornet_convo.rs: Greenpath's Hornet greets the Knight before the fight (her Encounter FSM calls
    `DialogueBox.StartConversation` with `HORNET_GREENPATH` of the Hornet sheet). The pages are the panel's, wrapped as the
    tablets' are; the fight's module shows them (game/src/enemies/hornet.rs)."""
    key = 'HORNET_GREENPATH'
    sheet = language_sheet(source, 'Hornet')
    pages = _pages(sheet[key], font_advances(source))
    for page in pages:
        if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
            raise ValueError(f'{key} exceeds the panel glyph budget')
    # Keep the card in Hornet's module, with the same Msg Control order as the Journal.
    from menus_text import item_message
    ui, prompts = language_sheet(source, 'UI'), language_sheet(source, 'Prompts')
    item = item_message(ui, prompts, 'DASH', font_advances(source))
    out = ['// Generated from the local Windows source; no retail payload is embedded.',
           'pub static HORNET_CONVO:&[&[&str]]=&[' +
           ','.join('&[' + ','.join(_quote(line) for line in page) + ']' for page in pages) + '];',
           'pub static HORNET_ITEM:&[&str]=&[' + ','.join(_quote(line, icons=True) for line in item) + '];']
    (ROOT / 'data/hornet_convo.rs').write_text('\n'.join(out) + '\n')
    print(f'Hornet greeting: {len(pages)} pages', flush=True)


def _pred(sym):
    """The guest's `npc_state::Pred` for one cooked test."""
    kind = sym[0]
    if kind == 'cursor':
        return f'Pred::Cursor({sym[1]})'
    if kind == 'latch':
        return f'Pred::Latch({sym[1]})'
    if kind == 'field':
        return f'Pred::Field(field({_quote(sym[1])}))'
    if kind == 'is':
        return f'Pred::FieldIs(field({_quote(sym[1])}),{int(sym[2])})'
    if kind == 'spell':
        return 'Pred::Spell'
    if kind == 'visited':
        return f'Pred::Visited(crate::title_card::{sym[1]})'
    raise ValueError(f'no guest test for {sym}')


def _effect(made):
    kind = made[0]
    if kind == 'cursor':
        return f'Effect::Cursor({made[1]})'
    if kind == 'latch':
        return f'Effect::Latch({made[1]})'
    if kind == 'add':
        return f'Effect::Add(field({_quote(made[1])}),{int(made[2])})'
    if kind == 'unlatch':
        return f'Effect::Unlatch({made[1]})'
    if kind == 'field':
        return f'Effect::Field(field({_quote(made[1])}),{int(made[2])})'
    raise ValueError(f'no guest effect for {made}')


def _quote(text, icons=False):
    """A Rust string literal for ASCII panel text. `icons`: it may hold controller icon tokens (characters 14 to 31,
    menus_text.pad_token), written as \\xNN escapes."""
    if any(not 32 <= ord(c) <= 126 and not (icons and 14 <= ord(c) < 32) for c in text):
        raise ValueError(f'panel text outside the cooked font: {text!r}')
    quoted = text.replace('\\', '\\\\').replace('"', '\\"')
    return '"' + ''.join(c if ord(c) >= 32 else f'\\x{ord(c):02x}' for c in quoted) + '"'
