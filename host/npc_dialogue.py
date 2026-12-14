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
# after Iselda and Quirrel had their slots).
SLOTS = ('level7:1001', 'level73:177', 'level12:8', 'level36:92', 'level17:13', 'sharedassets148.assets:35')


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
    chain = conversation_chain(source, scene, npc['game_object'], defaults)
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
           'pub static NPC_LINES:&[NpcLines]=&[']
    def pages_rs(pages):
        return ','.join('&[' + ','.join(_quote(line) for line in page) + ']' for page in pages)

    def conversation_rs(c, advance_page):
        voices = []
        for page, names in c['voices'].items():
            ids = ','.join(f'crate::scene_sfx::{name.upper()}' for name in names)
            voices.append(f'({page},&[{ids}])')
        return ('NpcConversation{pages:&[%s],advance_page:%d,voices:&[%s],talk_pages:%d,shop:%s}'
                % (pages_rs(c['pages']), advance_page, ','.join(voices), c['talk_pages'],
                   'true' if c['shop'] else 'false'))
    for record in records:
        chain = ','.join(conversation_rs(c, c['advance_page']) for c in record['chain'])
        # A conversation only a choice row plays never moves the cursor by itself.
        chain += ''.join(',' + conversation_rs(c, len(c['pages'])) for c in record['extra'])
        rows = ','.join('NpcChoice{tests:&[%s],conversation:%d,advance_page:%d,effects:&[%s]}'
                        % (','.join('Test{pred:%s,expect:%s}' % (_pred(sym), 'true' if expect else 'false')
                                    for sym, expect in r['tests']),
                           r['conversation'], r['advance_page'],
                           ','.join(_effect(e) for e in r['effects']))
                        for r in record['rows'])
        out.append('NpcLines{scene:%d,source_id:%d,label:%s,marker:[%d,%d],slot:%d,look:%d,conversations:&[%s],'
                   'choices:&[%s]},'
                   % (record['scene'], record['source_id'], _quote(record['label']),
                      round(record['marker'][0] * 65536), round(record['marker'][1] * 65536),
                      record['slot'], record['look'], chain, rows))
    out.append('];')
    out.append('static NPC_APPROACH:&[(i32,i32,i8)]=&[' +
               ','.join(str(record['approach']) for record in records) + '];')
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
    # The Mothwing Cloak's item get: its name, the get-item text and the button line (`GET_DASH_1` ends the sentence the
    # button's glyph starts; the port names its button, R2).
    ui, prompts = language_sheet(source, 'UI'), language_sheet(source, 'Prompts')
    item = [ui['INV_NAME_DASH']] + [line for page in _pages(prompts['GET_DASH_2'], font_advances(source)) for line in page]
    item.append('Press R2 ' + prompts['GET_DASH_1'])
    out = ['// Generated from the local Windows source; no retail payload is embedded.',
           'pub static HORNET_CONVO:&[&[&str]]=&[' +
           ','.join('&[' + ','.join(_quote(line) for line in page) + ']' for page in pages) + '];',
           'pub static HORNET_ITEM:&[&str]=&[' + ','.join(_quote(line) for line in item) + '];']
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


def _quote(text):
    """A Rust string literal for ASCII panel text."""
    if any(not 32 <= ord(c) <= 126 for c in text):
        raise ValueError(f'panel text outside the cooked font: {text!r}')
    return '"' + text.replace('\\', '\\\\').replace('"', '\\"') + '"'
