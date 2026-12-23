"""The Hunter's Journal: its entries, the kills it counts and the Hunter who hands it over.

What the original does, read from the install:

* The list. resources.assets holds the inventory's `Enemy List` GameObject; its `JournalList.list`
  is 170 GameObjects in display order, each with a `JournalEntryStats` (`playerDataName`,
  `convoName`, `sprite`). `JournalEntryStats.Awake` derives every other name from those two:
  `NAME_`/`DESC_`/`NOTE_` + convoName on the `Journal` sheet, and `killed`/`kills`/`newData` +
  playerDataName in PlayerData. Two entries may share a playerDataName: `Journal Hollow Shade`
  carries `Crawler`, so it appears and completes with the Crawlid (`PlayerData.CountJournalEntries`
  counts `killedCrawler` twice for the same reason).
* A kill. `EnemyDeathEffects.RecieveDeathEvent` fires once per object (`didFire`, unless the
  corpse is recyclable) and calls `RecordKillForJournal(playerDataName)`: the first kill sets
  `killed` and `newData`; every kill takes one off `kills` while it is above zero, and the one
  that reaches zero sets `newData` again. The entries and notes counters it bumps are recounted
  by `CountJournalEntries` (total 146) before anything reads them, so the port derives them.
* The page (`Enemy List` `Item List Control`): only killed entries are listed (`UpdateEnemyList`),
  the cursor starts on the first entry with `newData` set, else on `lastJournalItem`; the chosen
  entry shows its name, its portrait (`GetSprite`) and its description, then (`Notes?`) its notes
  once `kills` is zero, else `KILL_COUNT_1 <kills> KILL_COUNT_2`. Selecting an entry clears its
  `newData` (`JournalEntryStats.Update`).
* The Hunter (Fungus1_08 `Hunter Eyes`, `Conversation Control`): `Convo Choice` sends MEET while
  `metHunter` is unset; `Meet` sets it and speaks HUNTER_MEET, then `Spit` activates the `Shiny
  Item` (Journal, `Shiny Control` big item `Journal` sets `hasJournal`). Afterwards it counts the
  entries: notes >= total -> COMPLETED, entries >= total -> ALL ENTRIES, entries < 50 -> CONVO 1,
  < 100 -> CONVO 2, else CONVO 3. `Check Journal Placement` puts the shiny back on a later load
  while `metHunter` holds and `hasJournal` does not.

The port keeps the entries whose playerDataName an admitted, cooked enemy carries (the region
report's actors) or the Greenpath Hornet carries. The portraits are 4bpp, at most PORTRAIT_PX
square, one palette each, linked and streamed through the animation slots one at a time.

`name_index` is the bank's half: tools/world_metadata.py stamps each actor placement with the
index of its playerDataName among the list's distinct names, and this cook maps that index to the
port's own name slot (`Name::original`).
"""
import hashlib, json, os, re
from functools import lru_cache
from pathlib import Path

from source import ROOT, dump

ENEMY_LIST = 'Enemy List'
SHEET = 'Journal'
# The name slots game/src/player_data.rs keeps: two words of `killed` bits, two of `newData` bits and
# one kill count byte a name, four to a word.
MAX_NAMES = 48
# What the page's right-hand column is wrapped to (game/src/journal.rs draws it).
TEXT_WIDTH = 188
# Entry titles the page's list shows at once (a window that follows the cursor).
LIST_ROWS = 9
# The heading and the two pane arrows the page draws besides the list and the chosen entry.
HEADING = "Hunter's Journal"
PORTRAIT_PX = 48
SLOT_BYTES = 2048
HUNTER_SCENE = 'Fungus1_08'
HUNTER_OBJECT = 'Hunter Eyes'
HUNTER_FSM = 'Conversation Control'
NONE = 255
OUTPUT = ROOT / 'data/journal.rs'
REPORT = ROOT / '.hkpsx/journal.json'


def _memo(key_parts, build):
    """A JSON value kept in the cook memo (host/quantize.py memo_root), keyed by its inputs."""
    from quantize import memo_root
    root = memo_root()
    if root is None:
        return build()
    digest = hashlib.sha256(b'HKJOURNAL1')
    for part in key_parts:
        digest.update(hashlib.sha256(part).digest())
    key = digest.hexdigest()
    path = root / 'journal' / key[:2] / key
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        pass
    value = build()
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(f'{key}.{os.getpid()}.tmp')
    temp.write_text(json.dumps(value))
    temp.replace(path)
    return value


def _read_list(source):
    """`Enemy List`'s entries in display order: the JournalEntryStats fields the page reads."""
    file = source.file('resources.assets')
    for o in file.objects.values():
        if o.type.name != 'GameObject' or ENEMY_LIST.encode() not in o.get_raw_data():
            continue
        go = o.read_typetree()
        if go['m_Name'] != ENEMY_LIST:
            continue
        for ref in go['m_Component']:
            component = source.ref(file, ref['component'])
            if component.type.name != 'MonoBehaviour' or source.typename(component) != 'JournalList':
                continue
            listing = source.read(component)
            entries = []
            for item in listing['list']:
                if not item['m_PathID']:
                    continue
                item_go = source.ref(file, item).read_typetree()
                stats = [source.ref(file, r['component']) for r in item_go['m_Component']]
                stats = [s for s in stats if s.type.name == 'MonoBehaviour' and source.typename(s) == 'JournalEntryStats']
                if len(stats) != 1:
                    raise ValueError(f'{item_go["m_Name"]} carries {len(stats)} JournalEntryStats')
                t = source.read(stats[0])
                entries.append({'object': item_go['m_Name'], 'playerDataName': t['playerDataName'],
                                'convoName': t['convoName'], 'warriorGhost': bool(t['warriorGhost']),
                                'grimmEntry': bool(t['grimmEntry']),
                                'sprite': [t['sprite']['m_FileID'], t['sprite']['m_PathID']]})
            return entries
    raise ValueError(f'resources.assets has no {ENEMY_LIST} JournalList')


@lru_cache(maxsize=1)
def enemy_list(source=None):
    if source is None:
        from source import Source
        source = Source()
    resources = source.directory / 'resources.assets'
    stat = resources.stat()
    return _memo([f'{stat.st_size}:{stat.st_mtime_ns}'.encode(), Path(__file__).read_bytes()],
                 lambda: _read_list(source))


def distinct_names(entries):
    """The list's playerDataNames, each once, in the order it first appears."""
    return list(dict.fromkeys(e['playerDataName'] for e in entries if e['playerDataName']))


def name_index(name):
    """The bank's journal byte for an enemy whose EnemyDeathEffects names `name`: its index among the
    list's distinct names, NONE for no name or one the journal does not list."""
    if not name:
        return NONE
    names = distinct_names(enemy_list())
    if name not in names:
        return NONE
    index = names.index(name)
    if index >= NONE - 1:
        raise ValueError('the journal lists more names than a bank byte holds')
    return index


def _count_journal_entries(source):
    """`PlayerData.CountJournalEntries`' total, the literal it stores into journalEntriesTotal."""
    from inspect_il import inspect
    text = inspect(source.directory / 'Managed/Assembly-CSharp.dll', ['PlayerData'])
    body = text.split('PlayerData::CountJournalEntries', 1)[1].split('\nPlayerData::', 1)[0]
    found = re.search(r'ldc\.i4\S*\s+(\d+)\n[0-9a-f]{4} stfld\s+journalEntriesTotal', body)
    if not found:
        raise ValueError('CountJournalEntries no longer stores a literal total')
    return int(found.group(1))


def _hunter_fsm(sc):
    gid = next(g for g, go in sc.gos.items() if go['m_Name'] == HUNTER_OBJECT)
    fsm = next(tree['fsm'] for _cid, (kind, tree) in sc.objects.items()
               if kind == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid and tree['fsm']['name'] == HUNTER_FSM)
    return gid, fsm


def _actions(state, kind):
    from focus import action_fields
    data = state['actionData']
    return [action_fields(data, i) for i, name in enumerate(data['actionNames'])
            if name.rsplit('.', 1)[-1] == kind and data['actionEnabled'][i]]


def _value(field):
    return field.get('value') if isinstance(field, dict) else field


def hunter_choice(source, sc):
    """`Convo Choice` and the states it picks, asserted as the guest follows them; returns the line each
    state speaks ({state: (key, sheet)}) and the two thresholds."""
    from npcs import _lines
    from focus import fsm_variables
    _gid, fsm = _hunter_fsm(sc)
    states = {s['name']: s for s in fsm['states']}
    choice = states['Convo Choice']
    tests = _actions(choice, 'PlayerDataBoolTest')
    if [(_value(t['boolName']), t['isFalse']) for t in tests] != [('metHunter', 'MEET')]:
        raise ValueError('Convo Choice no longer opens on metHunter')
    reads = [_value(r['intName']) for r in _actions(choice, 'GetPlayerDataInt')]
    if reads != ['journalNotesCompleted', 'journalEntriesCompleted', 'journalEntriesTotal']:
        raise ValueError(f'Convo Choice reads {reads}')
    compares = [(_value(c['integer1']), _value(c['integer2']), c['equal'], c['lessThan'], c['greaterThan'])
                for c in _actions(choice, 'IntCompare')]
    var = lambda c: c.get('name') if isinstance(c, dict) else c
    raw = [(var(c['integer1']) if isinstance(c['integer1'], dict) and c['integer1'].get('useVariable') else _value(c['integer1']),
            var(c['integer2']) if isinstance(c['integer2'], dict) and c['integer2'].get('useVariable') else _value(c['integer2']),
            c['equal'], c['lessThan'], c['greaterThan']) for c in _actions(choice, 'IntCompare')]
    if [r[0] for r in raw] != ['Notes Completed', 'Entries Completed', 'Entries Completed', 'Entries Completed'] \
            or raw[0][1] != 'Entries Total' or raw[1][1] != 'Entries Total' \
            or [r[2:] for r in raw[:2]] != [('COMPLETED', '', 'COMPLETED'), ('ALL ENTRIES', '', 'ALL ENTRIES')] \
            or [r[3] for r in raw[2:]] != ['CONVO 1', 'CONVO 2'] or any(r[2] or r[4] for r in raw[2:]):
        raise ValueError(f'Convo Choice compares {compares}')
    thresholds = (int(raw[2][1]), int(raw[3][1]))
    sends = [s['sendEvent'] for s in _actions(choice, 'SendEvent')]
    if sends != ['CONVO 3']:
        raise ValueError('Convo Choice no longer falls through to CONVO 3')
    meet = states['Meet']
    if [(_value(w['boolName']), _value(w['value'])) for w in _actions(meet, 'SetPlayerDataBool')] != [('metHunter', True)]:
        raise ValueError('Meet no longer sets metHunter')
    spit = states['Spit']
    shiny = fsm_variables(fsm).get('Shiny Item')
    if len(_actions(spit, 'ActivateGameObject')) < 1:
        raise ValueError('Spit no longer activates the Shiny Item')
    variables = fsm_variables(fsm)
    lines = {}
    for name in ('Meet', 'Convo 1', 'Convo 2', 'Convo 3', 'All Entries'):
        said = _lines(states[name], variables)
        if len(said) != 1:
            raise ValueError(f'{name} speaks {said}')
        lines[name] = (said[0]['key'], said[0]['sheet']) if isinstance(said[0], dict) else tuple(said[0][:2])
    return lines, thresholds, shiny


def _check_placement(sc):
    """`Check Journal Placement`: the shiny is put out again while metHunter holds and hasJournal does not."""
    gid = next(g for g, go in sc.gos.items() if go['m_Name'] == HUNTER_OBJECT)
    fsm = next(tree['fsm'] for _cid, (kind, tree) in sc.objects.items()
               if kind == 'PlayMakerFSM' and tree['m_GameObject']['m_PathID'] == gid
               and tree['fsm']['name'] == 'Check Journal Placement')
    state = next(s for s in fsm['states'] if s['name'] == 'Check Journal')
    test = _actions(state, 'PlayerDataBoolTrueAndFalse')
    if [(_value(t['trueBool']), _value(t['falseBool']), t['isTrue']) for t in test] != [('metHunter', 'hasJournal', 'PLACE')]:
        raise ValueError('Check Journal Placement no longer tests metHunter and not hasJournal')


def _portrait(source, entry):
    """The entry's sprite as 4bpp texels at most PORTRAIT_PX square, its palette and its size."""
    from PIL import Image
    from cook import native_sprite
    from materials import quantize_alpha_coverage
    file = source.file('resources.assets')
    obj = source.ref(file, {'m_FileID': entry['sprite'][0], 'm_PathID': entry['sprite'][1]})
    image, _box = native_sprite(obj)
    scale = PORTRAIT_PX / max(image.width, image.height)
    size = (max(1, round(image.width * scale)), max(1, round(image.height * scale)))
    image = image.resize(size, Image.Resampling.LANCZOS)
    # A hard edge, as the charm icons have: the resample's soft ring would take half of the fifteen colours.
    image.putalpha(image.getchannel('A').point(lambda a: 255 if a >= 128 else 0))
    width, height, palette, packed = quantize_alpha_coverage(image, 128)
    stride = (width + 3) // 4 * 2
    texels = bytearray(stride * height)
    for y in range(height):
        for x in range(width):
            nibble = (packed[y * ((width + 1) // 2) + x // 2] >> ((x & 1) * 4)) & 15
            texels[y * stride + x // 2] |= nibble << ((x & 1) * 4)
    if len(texels) > SLOT_BYTES:
        raise ValueError(f'{entry["object"]} portrait exceeds one animation slot')
    return bytes(palette), bytes(texels), width, height, source.sid(obj)


def _ascii(text):
    from title_cards import ascii_text
    return ascii_text(text.replace('’', "'").replace('‘', "'"))


def port_names(regions, entries):
    """The playerDataNames the port's enemies carry, in list order, and which scenes place each."""
    from actors import scene_actor_bank
    from lifeblood import COCOONS
    # The ScuttlerControl component owns these kills outside EnemyWorld.
    sites = {name for name, *_ in COCOONS}
    placed = {'HealthScuttler': {r['scene_id'] for r in regions['regions'] if r['scene_name'] in sites}}
    # level37:852 uses the NPC bank for its poses. EnemyDeathEffectsUninfected
    # on that same object records a normal journal kill, including before
    # the Knight has met the Hunter.
    placed['MenderBug'] = {r['scene_id'] for r in regions['regions']
                           if any(n['source'] == 'level37:852' for n in r.get('npcs', []))}
    by_scene = {}
    for row in regions['regions']:
        by_scene.setdefault(row['scene_id'], []).append(row)
    for scene, rows in by_scene.items():
        _specs, placements = scene_actor_bank(rows)
        for row in rows:
            for actor in row.get('actors', []):
                name = actor.get('journal_name')
                # A cooked placement, or Greenpath's Hornet, whose fight is its own module (hornet.rs).
                if name and (actor['source'] in placements or actor['name'] == 'Hornet Boss 1'):
                    placed.setdefault(name, set()).add(scene)
    names = [n for n in distinct_names(entries) if n in placed]
    return names, {n: sorted(placed[n]) for n in names}


def appear_region(source):
    """`Hunter Control`'s `Appear Region`, the one box of that name in the Hunter's scene."""
    from npc_sources import _trigger
    from scene import Scene
    sc = Scene(source, 'level137')
    found = [gid for gid, go in sc.gos.items() if go['m_Name'] == 'Appear Region']
    if len(found) != 1:
        raise ValueError(f'{len(found)} Appear Regions in Fungus1_08')
    return _trigger(sc, found[0])


def cook():
    from source import Source
    from scene import Scene
    from shops import Catalog
    from npcs import playerdata_defaults
    from npc_dialogue import font_advances, _pages, MAX_PAGE_GLYPHS, FOOTER, _quote
    from read_points import wrap_page
    import language
    source = Source()
    entries = enemy_list(source)
    everything = distinct_names(entries)
    regions = json.loads((ROOT / 'data/regions.json').read_text())
    names, scenes_of = port_names(regions, entries)
    if len(names) > MAX_NAMES:
        raise ValueError(f'{len(names)} journal names exceed the {MAX_NAMES} PlayerData keeps')
    defaults = playerdata_defaults(source.directory / 'Managed/Assembly-CSharp.dll')
    targets, killed_at_start = [], []
    for name in names:
        # `SetupNewPlayerData` starts some names killed: killedCrawler true with killsCrawler 0, so the Crawlid's entry
        # (and the Hollow Shade's, which shares it) is listed and complete on a new save. newData starts clear for all.
        if defaults.get(f'newData{name}', False) not in (0, False):
            raise ValueError(f'newData{name} is set on a new save')
        killed = defaults.get(f'killed{name}', False)
        if killed not in (0, 1, False, True):
            raise ValueError(f'killed{name} starts at {killed!r}')
        killed_at_start.append(bool(killed))
        kills = defaults.get(f'kills{name}')
        if not isinstance(kills, int) or not 0 <= kills <= 255:
            raise ValueError(f'kills{name} starts at {kills!r}, outside a byte')
        targets.append(kills)
    kept = [e for e in entries if e['playerDataName'] in names]
    words = language.sheet(source, SHEET)
    advances = font_advances(source)
    rows, art, palettes, report_entries = [], bytearray(), bytearray(), []
    for entry in kept:
        convo = entry['convoName']
        title = _ascii(words[f'NAME_{convo}'])
        desc = wrap_page(words[f'DESC_{convo}'], advances, TEXT_WIDTH, 99)[0]
        notes = wrap_page(words[f'NOTE_{convo}'], advances, TEXT_WIDTH, 99)[0]
        palette, texels, width, height, sprite = _portrait(source, entry)
        rows.append({'name': names.index(entry['playerDataName']), 'title': title, 'desc': desc, 'notes': notes,
                     'portrait': (len(art), width, height)})
        art += texels
        palettes += palette
        report_entries.append({'object': entry['object'], 'playerDataName': entry['playerDataName'],
                               'convoName': convo, 'sprite': sprite, 'portrait': [width, height, len(texels)],
                               'desc_lines': len(desc), 'note_lines': len(notes)})
    kill_count = (_ascii(words['KILL_COUNT_1']), _ascii(words['KILL_COUNT_2']))
    # The most glyph packets the page takes in a frame (game/src/dialogue.rs CAP bounds them): the longest titles
    # the list window can show with a new mark each, the heading and arrows, and the busiest chosen entry (its
    # title, description, then its notes or the kill count, whichever is longer).
    glyphs = lambda lines_: sum(len(line.replace(' ', '')) for line in lines_)
    kill_glyphs = glyphs([kill_count[0], '999', kill_count[1]])
    titles = sorted((glyphs([r['title']]) for r in rows), reverse=True)
    page_glyphs = (sum(titles[:LIST_ROWS]) + min(LIST_ROWS, len(rows)) + glyphs([HEADING, '<', '>']) + 1  # the portrait
                   + max((glyphs([r['title']]) + glyphs(r['desc']) + max(glyphs(r['notes']), kill_glyphs) for r in rows),
                         default=0))
    total = _count_journal_entries(source)
    catalog = Catalog(source)
    sc = Scene(source, catalog.files[HUNTER_SCENE])
    lines, thresholds, _shiny = hunter_choice(source, sc)
    _check_placement(sc)
    scene = next(s for s in regions['scenes'] if s['scene_name'] == HUNTER_SCENE)
    npc = next((n for r in regions['regions'] if r['scene_id'] == scene['scene_id']
                for n in r.get('npcs', []) if n['name'] == HUNTER_OBJECT), None)
    if npc is None:
        raise ValueError(f'{HUNTER_OBJECT} is not a cooked NPC of {HUNTER_SCENE} (host/npc_sources.py)')
    sheets, hunter_pages = {}, []
    for state in ('Meet', 'Convo 1', 'Convo 2', 'Convo 3', 'All Entries'):
        key, sheet = lines[state]
        if sheet not in sheets:
            sheets[sheet] = language.sheet(source, sheet)
        pages = _pages(sheets[sheet][key], advances)
        for page in pages:
            if sum(len(line.replace(' ', '')) for line in page) + len(FOOTER) > MAX_PAGE_GLYPHS:
                raise ValueError(f'{key} exceeds the panel glyph budget')
        hunter_pages.append((state, key, pages))
    hornet = names.index('Hornet') if 'Hornet' in names else NONE

    def q(text):
        return _quote(text)

    def lines_rs(lines_):
        return '&[' + ','.join(q(line) for line in lines_) + ']'
    out = ['// Generated by host/journal.py from the local Windows source; no retail payload is embedded.',
           f'pub const NAME_COUNT:usize={len(names)};',
           '/// Per name slot: its index among the list\'s distinct names (the bank\'s byte), and `kills<Name>` and',
           '/// `killed<Name>` on a new save.',
           'pub static NAMES:[Name;NAME_COUNT]=[' + ','.join(
               f'Name{{original:{everything.index(n)},target:{t},killed:{str(k).lower()}}}'
               for n, t, k in zip(names, targets, killed_at_start)) + '];',
           f'pub const ENTRY_COUNT:usize={len(rows)};',
           'pub static ENTRIES:[Entry;ENTRY_COUNT]=[' + ','.join(
               'Entry{name:%d,title:%s,desc:%s,notes:%s,portrait:(%d,%d,%d)}'
               % (r['name'], q(r['title']), lines_rs(r['desc']), lines_rs(r['notes']), *r['portrait']) for r in rows) + '];',
           f'pub static PORTRAIT_ART:[u8;{len(art)}]=[' + ','.join(map(str, art)) + '];',
           f'pub static PORTRAIT_PALETTES:[u8;{len(palettes)}]=[' + ','.join(map(str, palettes)) + '];',
           f'pub const KILL_COUNT:(&str,&str)=({q(kill_count[0])},{q(kill_count[1])});',
           '/// `Journal Msg`\'s text: NOTIFICATION_HALF (a name\'s first kill) and NOTIFICATION_FULL (its kills done).',
           f'pub const NOTIFICATION:(&str,&str)=({q(_ascii(words["NOTIFICATION_HALF"]))},{q(_ascii(words["NOTIFICATION_FULL"]))});',
           f'pub const LIST_ROWS:usize={LIST_ROWS};',
           f'pub const HEADING:&str={q(HEADING)};',
           f'/// The page\'s worst frame in glyph packets.',
           f'pub const PAGE_GLYPHS:usize={page_glyphs};',
           f'/// `CountJournalEntries`: journalEntriesTotal.',
           f'pub const ENTRIES_TOTAL:i32={total};',
           f'/// `Convo Choice`: fewer entries than these speak CONVO 1, then CONVO 2.',
           f'pub const HUNTER_THRESHOLDS:(i32,i32)=({thresholds[0]},{thresholds[1]});',
           f'/// Greenpath\'s Hornet (`Hornet Boss 1`\'s EnemyDeathEffectsUninfected), recorded by her own fight.',
           f'pub const HORNET:u8={hornet};',
           f'pub const LIFESEED_ORIGINAL:u8={everything.index("HealthScuttler")};',
           f'pub const MENDER_ORIGINAL:u8={everything.index("MenderBug")};',
           f'pub const ROLLER_ORIGINAL:u8={everything.index("Roller")};',
           f'pub const HUNTER_SCENE:usize={scene["scene_id"]};',
           f'pub const HUNTER_SOURCE:u32={npc["game_object"]};',
           f'/// The `Appear Region` his eyes open in.',
           'pub const HUNTER_APPEAR:[i32;4]=[%s];' % ','.join(str(round(v * 65536)) for v in appear_region(source)),
           f'pub const HUNTER_LABEL:&str={q(npc["prompt"])};',
           'pub const HUNTER_MARKER:[i32;2]=[%d,%d];' % (round(npc['marker'][0] * 65536), round(npc['marker'][1] * 65536)),
           '/// `Meet`, `Convo 1`, `Convo 2`, `Convo 3`, `All Entries`, in that order.',
           'pub static HUNTER_CONVOS:[&[&[&str]];5]=[' + ','.join(
               '&[' + ','.join(lines_rs(page) for page in pages) + ']' for _s, _k, pages in hunter_pages) + '];']
    OUTPUT.write_text('\n'.join(out) + '\n')
    dump(REPORT, {
        'names': [{'name': n, 'original': everything.index(n), 'kills': t, 'killed_at_start': k, 'scenes': scenes_of[n]}
                  for n, t, k in zip(names, targets, killed_at_start)],
        'entries': report_entries, 'portrait_bytes': len(art), 'palette_bytes': len(palettes),
        'page_glyphs': page_glyphs,
        'entries_total': total, 'hunter': {'thresholds': thresholds,
                                            'lines': {s: k for s, k, _p in hunter_pages}},
        'output_sha256': hashlib.sha256(OUTPUT.read_bytes()).hexdigest(),
        'limitations': [
            "The Hunter's Mark requires more journal entries than this campaign contains.",
            'Portraits are cut to %d texels square with 15 colours' % PORTRAIT_PX],
    })
    print(f'Journal: {len(names)} names, {len(rows)} entries, {len(art)} portrait bytes, '
          f'{len(palettes)} palette bytes', flush=True)


if __name__ == '__main__':
    cook()
