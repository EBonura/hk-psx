"""The conversation chain an NPC speaks, and what stops it being cooked.

`Conversation Control` answers from PlayerData and then writes the flag that
changes its own next answer, so what a player hears is a chain. These build the
serialized shape PlayMaker actually ships, rather than the decoded dicts, so the
walker's own readers stay in the test.
"""
import struct
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'host'))
import npcs
from npcs import conversation_chain, MAX_CONVERSATIONS
from npc_dialogue import conversations

FSM_STRING, FSM_VAR, COMPACT_INT, COMPACT_BOOL = 18, 39, 16, 17


def actions(*specs):
    """Serialized actionData for `(kind, [(param, type, value), ...])` actions.

    A compact scalar's value is either a literal or `(literal, variable)`, which
    is how PlayMaker serializes a field that reads an FSM variable instead.
    """
    names, starts = [], []
    param_name, param_type, param_pos, param_size = [], [], [], []
    blob, strings, variables = bytearray(), [], []
    for kind, params in specs:
        starts.append(len(param_name))
        names.append(kind)
        for name, datatype, value in params:
            param_name.append(name)
            param_type.append(datatype)
            if datatype in (FSM_STRING, FSM_VAR):
                pool = strings if datatype == FSM_STRING else variables
                param_pos.append(len(pool))
                param_size.append(0)
                pool.append(value)
                continue
            literal, reads = value if isinstance(value, tuple) else (value, '')
            raw = (struct.pack('<i' if datatype == COMPACT_INT else '<?', literal)
                   + bytes([1 if reads else 0]) + reads.encode('utf8'))
            param_pos.append(len(blob))
            param_size.append(len(raw))
            blob += raw
    return {'actionNames': names, 'actionEnabled': [1] * len(names), 'actionStartIndex': starts,
            'paramName': param_name, 'paramDataType': param_type, 'paramDataPos': param_pos,
            'paramByteDataSize': param_size, 'byteData': list(blob),
            'fsmStringParams': strings, 'fsmVarParams': variables,
            'fsmOwnerDefaultParams': [], 'functionCallParams': [], 'fsmEventTargetParams': []}


def speaks(key, sheet='Minor NPC'):
    return ('CallMethodProper', [('behaviour', FSM_STRING, 'DialogueBox'),
                                 ('methodName', FSM_STRING, 'StartConversation'),
                                 ('', FSM_VAR, {'stringValue': key, 'useVariable': False}),
                                 ('', FSM_VAR, {'stringValue': sheet, 'useVariable': False})])


def writes(field, value=True):
    return ('SetPlayerDataBool', [('boolName', FSM_STRING, field),
                                  ('value', COMPACT_BOOL, value)])


def tests(field, is_true='', is_false=''):
    return ('PlayerDataBoolTest', [('boolName', FSM_STRING, field),
                                   ('isTrue', FSM_STRING, is_true),
                                   ('isFalse', FSM_STRING, is_false)])


def state(name, transitions=(), *specs):
    return {'name': name, 'actionData': actions(*specs),
            'transitions': [{'fsmEvent': {'name': event}, 'toState': target}
                            for event, target in transitions]}


def fsm(*states):
    return {'name': 'Conversation Control', 'startState': 'Idle', 'states': list(states),
            'globalTransitions': [], 'variables': {'boolVariables': []}}


def scene(convo, name='Fixture', gate=None):
    """The lookups the chain walk and the page cook make on their scene."""
    objects = {1: ('PlayMakerFSM', {'m_GameObject': {'m_PathID': 7}, 'fsm': convo})}
    if gate:
        objects[2] = ('DeactivateIfPlayerdataTrue', {'m_GameObject': {'m_PathID': 8},
                                                     'boolName': gate})
    return SimpleNamespace(
        gos={7: {'m_Name': name, 'm_Component': [{'component': {'m_PathID': 1}}]}},
        objects=objects)


def chain(convo, defaults, **kwargs):
    return conversation_chain(None, scene(convo), 7, defaults, **kwargs)


# Elderbug's shape: a choice on the met bool, an intro whose second state writes
# it, a follow-up that writes its own once-only flag, and a generic line that
# writes nothing and so repeats.
ELDERBUG = fsm(
    state('Idle', [('CONVO START', 'Convo Choice')]),
    state('Convo Choice', [('MEET', 'Intro'), ('HIST', 'History'), ('FINISHED', 'Generic')],
          tests('metFixture', is_false='MEET'), tests('historyFixture', is_false='HIST')),
    state('Intro', [('FINISHED', 'Intro Main')], speaks('INTRO')),
    state('Intro Main', [('FINISHED', 'Idle')], speaks('INTRO_MAIN'), writes('metFixture')),
    state('History', [('FINISHED', 'Idle')], speaks('HISTORY'), writes('historyFixture')),
    state('Generic', [('FINISHED', 'Idle')], speaks('GENERIC')))
DEFAULTS = {'metFixture': False, 'historyFixture': False}


@unittest.skipUnless((Path(__file__).resolve().parents[1] / '.hkpsx/doctor.json').is_file(),
                     'needs the installed game')
class HeroAlignmentTests(unittest.TestCase):
    def test_continue_uses_the_same_button_listener_for_paging_and_closing(self):
        from npc_dialogue import _enabled, action_parameters
        from source import Source

        source = Source()
        control = source.read(source.file('resources.assets').objects[20640])['fsm']
        self.assertEqual(control['name'], 'Dialogue Page Control')
        states = {s['name']: s for s in control['states']}
        for name, event, destination in [('Idle', 'SPEEDUP', 'Text Speedup'),
                                         ('Page End', 'NEXT', 'Show Next Page'),
                                         ('Conversation End', 'NEXT', 'SFX')]:
            state = states[name]
            listeners = [(action, dict(action_parameters(state['actionData'], i))['ContinuePressed'])
                         for i, action in _enabled(state) if action.startswith('ListenFor')]
            self.assertEqual(listeners, [('ListenForPromptContinue', event)])
            self.assertIn((event, destination),
                          [(e['fsmEvent']['name'], e['toState']) for e in state['transitions']])

    def test_rescued_zote_has_separate_look_range_and_listen_pauses(self):
        from npc_dialogue import _enabled, action_parameters
        from npc_sources import _child, _trigger
        from source import Source
        from vengefly_king import zote_conversation

        def action(fsm, state, name):
            step = next(s for s in fsm['states'] if s['name'] == state)
            i, = [i for i, n in _enabled(step) if n == name]
            return dict(action_parameters(step['actionData'], i))

        source = Source()
        scene, zote = zote_conversation(source, 65)
        self.assertEqual(zote['bounds'], [-125700, -87022, 125700, -71241])
        look = _child(scene, _child(scene, zote['game_object'], 'Ranges'), 'Look Range')
        self.assertEqual([round(v * 65536) for v in _trigger(scene, look)],
                         [-266863, -104071, 266863, 364969])
        detect = scene.objects[200][1]
        self.assertEqual(detect['m_GameObject']['m_PathID'], look)
        for direction in ('Left', 'Right', 'Out'):
            clip = action(detect['fsm'], direction, 'Tk2dPlayAnimation')['clipName']['value']
            self.assertEqual(clip, 'Idle' if direction == 'Out' else 'Look ' + direction)
            if direction != 'Out':
                self.assertTrue(action(detect['fsm'], direction, 'CheckTargetDirection')['everyFrame'])

        control = scene.objects[188][1]
        self.assertEqual(control['m_GameObject']['m_PathID'], zote['game_object'])
        ref = source.ref(scene.file, control['fsmTemplate'])
        self.assertEqual(source.sid(ref), 'sharedassets6.assets:1071')
        template = source.read(ref)['fsm']
        self.assertEqual(template['startState'], 'Start Pause')
        self.assertEqual(action(template, 'Start Pause', 'NextFrameEvent')['sendEvent'], 'FINISHED')
        self.assertEqual(action(template, 'Init', 'Wait')['time']['value'], 1.0)
        self.assertEqual(action(template, 'Pause', 'Wait')['time']['value'], 0.5)
        for state, active in [('Take Control', False), ('Convo End', True)]:
            toggle = action(template, state, 'ActivateGameObject')
            self.assertEqual(toggle['gameObject']['gameObject']['name'], 'Ranges Folder')
            self.assertEqual(toggle['activate']['value'], active)

    def test_damaged_and_completed_pages_both_restore_control_before_the_pause(self):
        from npc_dialogue import _enabled, action_parameters
        from source import Source

        source = Source()
        template = source.read(source.file('sharedassets6.assets').objects[1071])['fsm']
        states = {st['name']: st for st in template['states']}
        for state, event, target in [
                ('Convo Start', 'HERO DAMAGED', 'Reset Convo'),
                ('Reset Convo', 'FINISHED', 'Convo End'),
                ('Convo Start', 'CONVO END', 'Convo End'),
                ('Convo End', 'FINISHED', 'Regain Control'),
                ('Regain Control', 'FINISHED', 'Pause'),
                ('Turn Back', 'FINISHED', 'Pause'),
                ('Pause', 'FINISHED', 'Idle')]:
            self.assertIn((event, target), [(e['fsmEvent']['name'], e['toState'])
                                            for e in states[state]['transitions']], state)
        regain = states['Regain Control']
        calls = [dict(action_parameters(regain['actionData'], i))['methodName']['value']
                 for i, name in _enabled(regain) if name == 'CallMethodProper']
        self.assertIn('PreventCastByDialogueEnd', calls)

    def test_shared_npc_control_listens_for_both_directions_on_press(self):
        from npc_dialogue import _enabled, action_parameters
        from source import Source

        source = Source()
        template = source.read(source.file('sharedassets6.assets').objects[1071])['fsm']
        states = {st['name']: st for st in template['states']}
        for state in ('In Range', 'In Range Turns'):
            step = states[state]
            listeners = [(name, dict(action_parameters(step['actionData'], i)))
                         for i, name in _enabled(step) if name.startswith('ListenFor')]
            self.assertCountEqual([name for name, _ in listeners], ['ListenForUp', 'ListenForDown'])
            for _, params in listeners:
                self.assertEqual(params['wasPressed'], 'UP PRESSED')
                self.assertFalse(params['isPressed'])
                self.assertFalse(params['stateEntryOnly'])
            self.assertIn(('UP PRESSED', 'Can Talk?'),
                          [(e['fsmEvent']['name'], e['toState']) for e in step['transitions']])

    def test_voice_choices_follow_wrapped_conversation_pages(self):
        import npc_dialogue as dialogue
        from npc_sources import ADMITTED
        from scene import Scene
        from source import Source

        source = Source()
        defaults = dialogue.playerdata_defaults(source.directory / 'Managed/Assembly-CSharp.dll')
        advances = dialogue.font_advances(source)
        events = dialogue.voice_events()
        sheets = {}
        for room, file, gid, sizes in [
                ('Crossroads_45', 'level73', 177, [[1, 1], [1], [5], [1, 5], [1]]),
                ('Room_Slug_Shrine', 'level36', 92, [[4], [4], [4], [1]]),
                ('Room_shop', 'level17', 13, [[5], [5], [5], [5]])]:
            sc = Scene(source, file)
            name = sc.gos[gid]['m_Name']
            npc = {'game_object': gid, 'name': name, 'clips': list(ADMITTED[room, name])}
            chain = conversations(source, sc, npc, advances, sheets, defaults)
            _, extra = dialogue.choices(source, sc, npc, chain, advances, sheets, defaults,
                                        dialogue.runtime_fields(), {})
            with self.subTest(npc=name):
                for c in chain + extra:
                    dialogue.page_cues(source, sc, npc, c, events)
                    self.assertEqual(c['voice_uncooked'], [])
                self.assertEqual([[len(v) for v in c['voices'].values()] for c in chain + extra], sizes)
                if name == 'Miner':
                    self.assertEqual(chain[0]['voices'], {0: ['miner_01_sing'], 1: ['miner_05']})
                    self.assertEqual([c['talk_pages'] for c in chain + extra], [6, 0, 3, 2, 3])

    def test_control_template_and_per_character_overrides(self):
        from ability_art import knight_animation
        from npc_dialogue import _hero_alignment, SLOTS
        from scene import Scene
        from source import Source
        from vengefly_king import zote_conversation

        source = Source()
        clips = {c['name']: c for c in knight_animation(source)[1]['clips']}
        self.assertEqual((len(clips['Turn']['frames']), clips['Turn']['fps']), (2, 20))
        self.assertEqual((len(clips['Walk']['frames']), clips['Walk']['fps']), (7, 10))
        prefab, zote = zote_conversation(source, 65)
        expected = {'level7:1001': (2, 'either'), 'level73:177': (2, 'left'),
                    'level12:8': (1, 'right'), 'level36:92': (1.5, 'left'),
                    'level17:13': (1.5, 'either'), zote['source']: (2, 'either'),
                    # Quirrel at the Black Egg and Zote sitting in Dirtmouth (their npc_control `Move To Offset`).
                    'level19:593': (2, 'either'), 'level7:301': (1.5, 'either')}
        self.assertCountEqual(SLOTS, expected)
        for key in SLOTS:
            with self.subTest(npc=key):
                file, gid = key.split(':')
                scene = prefab if key == zote['source'] else Scene(source, file, merge_additive=False)
                motion = _hero_alignment(source, scene, int(gid))
                self.assertEqual((motion['offset'], motion['side']), expected[key])
                self.assertEqual(motion['template'], 'sharedassets6.assets:1071')
                for side, speed in [('left', -6), ('right', 6)]:
                    self.assertEqual(motion[side], dict(velocity_x=speed, timeout_seconds=3,
                                                       walk_clip='Walk', turn_clip='Turn',
                                                       turn_velocity_x=0))


class ConversationChainTests(unittest.TestCase):
    def keys(self, chained):
        return [[entry['key'] for entry in conversation['entries']] for conversation in chained]

    def test_each_conversation_is_the_one_its_own_writes_lead_to(self):
        chained = chain(ELDERBUG, DEFAULTS)
        self.assertEqual(self.keys(chained), [['INTRO', 'INTRO_MAIN'], ['HISTORY'], ['GENERIC']])
        self.assertEqual([c['terminal'] for c in chained], [False, False, True])
        # The write rides with the entry whose own state performs it, because
        # PlayMaker runs it on enter, before the line beside it has spoken.
        intro = chained[0]['entries']
        self.assertEqual([w['field'] for w in intro[0]['writes']], [])
        self.assertEqual([w['field'] for w in intro[1]['writes']], ['metFixture'])

    def test_a_conversation_that_changes_nothing_ends_the_chain(self):
        # Myla's repeat line rewrites metMiner, which is already set. The source
        # cannot move on from there, so neither does the cursor.
        repeat = fsm(
            state('Idle', [('CONVO START', 'Convo Choice')]),
            state('Convo Choice', [('MEET', 'Meet'), ('FINISHED', 'Repeat')],
                  tests('metFixture', is_false='MEET')),
            state('Meet', [('FINISHED', 'Idle')], speaks('MEET'), writes('metFixture')),
            state('Repeat', [('FINISHED', 'Idle')], speaks('REPEAT'), writes('metFixture')))
        chained = chain(repeat, {'metFixture': False})
        self.assertEqual(self.keys(chained), [['MEET'], ['REPEAT']])
        self.assertEqual([c['terminal'] for c in chained], [False, True])

    def test_a_chain_longer_than_the_saved_cursor_is_refused(self):
        with self.assertRaisesRegex(LookupError, 'more than 1 conversation'):
            chain(ELDERBUG, DEFAULTS, limit=1)
        self.assertEqual(len(chain(ELDERBUG, DEFAULTS, limit=MAX_CONVERSATIONS)), 3)

    def test_a_conversation_that_speaks_nothing_is_refused(self):
        # The Stag settles in its own choice state on a fresh save: every branch
        # needs a station the port cannot have opened yet.
        silent = fsm(
            state('Idle', [('CONVO START', 'Convo Choice')]),
            state('Convo Choice', [('OPEN', 'Line')], tests('openedStation', is_true='OPEN')),
            state('Line', [('FINISHED', 'Idle')], speaks('LINE')))
        with self.assertRaisesRegex(LookupError, 'speaks nothing on conversation 0'):
            chain(silent, {'openedStation': False})

    def test_a_cycle_is_refused_rather_than_cooked_as_a_chain(self):
        # Two conversations that hand the choice back and forth: a cursor that
        # only ever saturates cannot express one.
        flip = fsm(
            state('Idle', [('CONVO START', 'Convo Choice')]),
            state('Convo Choice', [('A', 'A'), ('FINISHED', 'B')],
                  tests('flag', is_false='A')),
            state('A', [('FINISHED', 'Idle')], speaks('A'), writes('flag', True)),
            state('B', [('FINISHED', 'Idle')], speaks('B'), writes('flag', False)))
        with self.assertRaisesRegex(LookupError, 'returns to conversation 0'):
            chain(flip, {'flag': False})

    def test_int_compare_to_bool_feeds_the_test_that_reads_it(self):
        # Elderbug's Convo Choice derives `Is Steel Soul Mode` from permadeathMode
        # this way and a later BoolTest reads it; leaving it undecoded stopped
        # every walk that reached him after metElderbug was set.
        mode, steel = ('Permadeath Mode', 'Is Steel Soul Mode')
        derived = fsm(
            state('Idle', [('CONVO START', 'Convo Choice')]),
            state('Convo Choice', [('STEEL', 'Steel'), ('FINISHED', 'Normal')],
                  ('GetPlayerDataInt', [('intName', FSM_STRING, 'permadeathMode'),
                                        ('storeValue', COMPACT_INT, (0, mode))]),
                  ('IntCompareToBool', [('integer1', COMPACT_INT, (0, mode)),
                                        ('integer2', COMPACT_INT, 0),
                                        ('greaterThanBool', COMPACT_BOOL, (False, steel))]),
                  ('BoolTest', [('boolVariable', COMPACT_BOOL, (False, steel)),
                                ('isTrue', FSM_STRING, 'STEEL'),
                                ('isFalse', FSM_STRING, '')])),
            state('Steel', [('FINISHED', 'Idle')], speaks('STEEL')),
            state('Normal', [('FINISHED', 'Idle')], speaks('NORMAL')))
        self.assertEqual(self.keys(chain(derived, {'permadeathMode': 0})), [['NORMAL']])
        self.assertEqual(self.keys(chain(derived, {'permadeathMode': 1})), [['STEEL']])
        self.assertIn('IntCompareToBool', npcs.INERT)


class CookedPageTests(unittest.TestCase):
    """The panel pages, and the page each conversation's own write lands on."""
    SHEET = {'INTRO': 'one', 'INTRO_MAIN': 'two<page>three',
             'HISTORY': 'four', 'GENERIC': 'five'}

    def cook(self, gate=None):
        # One unit per glyph: every fixture line is far inside the panel width,
        # so the page count is the authored `<page>` count and nothing else.
        return conversations(None, scene(ELDERBUG, gate=gate),
                             {'game_object': 7, 'name': 'Fixture'},
                             [1] * 95, {'Minor NPC': dict(self.SHEET)}, DEFAULTS)

    def test_the_write_lands_on_the_page_its_own_entry_starts(self):
        cooked = self.cook()
        self.assertEqual([len(c['pages']) for c in cooked], [3, 1, 1])
        # Intro 1 speaks one page and writes nothing; Intro Main opens on page 1.
        self.assertEqual([c['advance_page'] for c in cooked], [1, 0, 1])
        # The terminal conversation's advance page is one the panel cannot
        # reach, which is how "this one repeats" reaches the guest.
        self.assertEqual(cooked[2]['advance_page'], len(cooked[2]['pages']))

    def test_a_write_the_same_scene_gates_an_object_on_is_refused(self):
        # activation.py answered that gate once, at cook time, so a conversation
        # that moves it would contradict the world already packed.
        with self.assertRaisesRegex(ValueError, r"writes \['metFixture'\]"):
            self.cook(gate='metFixture')


if __name__ == '__main__':
    unittest.main()


def choice(convo, defaults, chain_flags, runtime):
    return npcs.choice_rows(None, scene(convo), 7, chain_flags, runtime, defaults)


# Elderbug's `Convo Choice` shape on top of the chain: news that needs a field the
# port keeps and is said once, then History, then the generic line.
NEWS = fsm(
    state('Idle', [('CONVO START', 'Convo Choice')]),
    state('Convo Choice', [('MEET', 'Intro'), ('NEWS', 'News'), ('HIST', 'History'),
                           ('FINISHED', 'Generic')],
          tests('metFixture', is_false='MEET'), tests('newsFixture', is_true='NEWS'),
          tests('historyFixture', is_false='HIST'), tests('cityFixture', is_true='NEWS')),
    state('Intro', [('FINISHED', 'Idle')], speaks('INTRO'), writes('metFixture')),
    state('News', [('FINISHED', 'Idle')], speaks('NEWS'), writes('newsFixture', False)),
    state('History', [('FINISHED', 'Idle')], speaks('HISTORY'), writes('historyFixture')),
    state('Generic', [('FINISHED', 'Idle')], speaks('GENERIC')))
NEWS_DEFAULTS = {'metFixture': False, 'historyFixture': False, 'newsFixture': False,
                 'cityFixture': False}


class ChoiceRowTests(unittest.TestCase):
    FLAGS = {'metFixture': 1, 'historyFixture': 2}

    def rows(self, runtime):
        return [(r['tests'], [e['key'] for e in r['entries']], r['effects'])
                for r in choice(NEWS, NEWS_DEFAULTS, self.FLAGS, runtime)]

    def test_rows_come_in_priority_order_with_only_their_own_tests(self):
        rows = self.rows({'newsFixture': ('field', 'newsFixture')})
        self.assertEqual(rows, [
            ([[(('cursor', 1), True)], [(('field', 'newsFixture'), True)]], ['NEWS'],
             [('field', 'newsFixture', 0)]),
            ([[(('cursor', 1), True)], [(('cursor', 2), True)]], ['GENERIC'], []),
            ([[(('cursor', 1), True)]], ['HISTORY'], [('cursor', 2)]),
            ([], ['INTRO'], [('cursor', 1)]),
        ])

    def test_a_field_the_port_never_writes_keeps_its_new_save_answer(self):
        # cityFixture is not the port's: its NEWS branch is dead, as on a fresh save forever.
        rows = self.rows({})
        self.assertEqual([keys for _t, keys, _e in rows], [['GENERIC'], ['HISTORY'], ['INTRO']])

    def test_a_reachable_write_the_port_cannot_make_is_refused(self):
        with self.assertRaisesRegex(LookupError, 'does not keep'):
            choice(NEWS, NEWS_DEFAULTS, {'metFixture': 1},
                   {'newsFixture': ('field', 'newsFixture')})
