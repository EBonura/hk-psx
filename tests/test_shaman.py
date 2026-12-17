"""Compile the Snail Shaman state machine and run its own tests."""
import os, subprocess, tempfile, unittest
from pathlib import Path
from hk_externs import externs
ROOT = Path(__file__).resolve().parents[1]


class ShamanTests(unittest.TestCase):
    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_shaman_voice_tables(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        from npc_dialogue import state_extras
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        sc = shaman.Scene(source, shaman.Catalog(source).files[shaman.SCENE])
        four = ['Shaman_01', 'Shaman_02', 'Shaman_03', 'Shaman_04']
        tables = {
            'Meet': four, 'Summoned 1': ['Shaman_04'], 'Summoned 2': ['Shaman_03'],
            'Trapped 1': four, 'Trapped 2': ['Shaman_01'],
            'Killed Blocker 1': four, 'Killed Blocker 2': four,
            'Open Gate Dial': [], 'Opened': ['Shaman_04'],
        }
        for name, line in shaman.STATE_KEYS:
            owner = shaman._gid(sc, name)
            clips, _ = state_extras(source, sc, owner, [line])
            self.assertEqual(clips, tables[line], line)
            control = shaman._fsm(sc, owner, 'Conversation Control')
            state = next(s for s in control['states'] if s['name'] == line)
            plays = shaman._action(state, 'AudioPlayerOneShot')
            self.assertEqual(len(plays), int(bool(clips)), line)
            for play in plays:
                self.assertEqual([play[k]['value'] for k in ('pitchMin', 'pitchMax', 'volume', 'delay')],
                                 [1, 1, 1, 0], line)
                weights = [v['value'] for k, v in play.items() if k.isdecimal()
                           and isinstance(v, dict) and isinstance(v.get('value'), float)]
                self.assertEqual(weights, [1] * len(clips), line)

    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_shaman_speaker_and_hero_facing(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        from focus import fsm_variables
        from npc_sources import _component
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        sc = shaman.Scene(source, shaman.Catalog(source).files[shaman.SCENE])
        for name, scale, turn in [(shaman.MEETING, 1, True), (shaman.TRAPPED, -1, False),
                                  (shaman.KILLED, 1, True)]:
            owner = shaman._gid(sc, name)
            self.assertEqual(sc.world(sc.go_transform[owner])[0][0], scale)
            self.assertEqual(_component(sc, owner, 'tk2dSprite')['_scale']['x'], 1)
            npc = shaman._fsm(sc, owner, 'npc_control')
            variables = fsm_variables(npc)
            self.assertFalse(variables['Always Faces Hero'] or variables['Sprite Faces Right'])
            self.assertEqual(variables['Turns To Speak'], turn)
            if turn:
                turning = {s['name']: s for s in npc['states']}
                for move, value in [('Turn Self R', -1), ('Turn Back', 1)]:
                    scale_x, = shaman._action(turning[move], 'SetScale')
                    self.assertEqual(scale_x['x']['value'], value)
            control = shaman._fsm(sc, owner, 'Conversation Control')
            states = {s['name']: s for s in control['states']}
            for actor, line in shaman.STATE_KEYS:
                if actor != name:
                    continue
                clips = [a['clipName']['value'] for a in shaman._action(states[line], 'Tk2dPlayAnimation')
                         if a['gameObject']['gameObject']['name'] == 'Hero']
                self.assertEqual(clips, ['LookUp'] if name == shaman.MEETING or line == 'Opened' else [])
            if name == shaman.MEETING:
                hero = states['Turn Hero?']
                turn, = shaman._action(hero, 'Tk2dPlayAnimation')
                self.assertEqual(turn['clipName']['value'], 'TurnToIdle')
                self.assertEqual(shaman._action(hero, 'Tk2dPlayFrame')[0]['frame']['value'], 0)
                self.assertEqual(shaman._action(hero, 'FloatCompare')[0]['greaterThan'], 'LOOK END')
                self.assertEqual(shaman._action(hero, 'CallMethodProper')[0]['methodName']['value'], 'FaceLeft')
                end, = shaman._action(states['Hero Lookend'], 'Tk2dPlayAnimation')
                self.assertEqual(end['clipName']['value'], 'LookUpEnd')
        from ability_art import knight_animation
        _, library = knight_animation(source)
        clips = {c['name']: c for c in library['clips']}

        def ids(name):
            return [(f['spriteCollection'], f['spriteId']) for f in clips[name]['frames']]

        self.assertEqual(ids('TurnToIdle'), ids('Turn') + ids('Idle'))
        self.assertEqual((len(ids('Turn')), clips['Turn']['fps'], clips['TurnToIdle']['fps']), (2, 20, 12))

    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_shaman_check_proximity(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        from focus import fsm_variables
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        sc = shaman.Scene(source, shaman.Catalog(source).files[shaman.SCENE])
        for name, centre in [(shaman.MEETING, 1569589), (shaman.TRAPPED, 2566339), (shaman.KILLED, 2573599)]:
            owner = shaman._gid(sc, name)
            self.assertEqual(round(sc.point(owner)[0] * 65536), centre)
            fsm = shaman._fsm(sc, owner, 'npc_control')
            variables = fsm_variables(fsm)
            self.assertEqual(variables['Move To Offset'], 2)
            self.assertFalse(variables['Hero Always Left'] or variables['Hero Always Right'])
            states = {s['name']: s for s in fsm['states']}
            intervals = shaman._action(states['Check Proximity'], 'FloatInRange')
            self.assertEqual([r['trueEvent'] for r in intervals], ['MOVE RIGHT', 'MOVE LEFT'])
            for side, turn, speed in [('Left', 'Right', -6), ('Right', 'Left', 6)]:
                move = states['Move Hero ' + side]
                self.assertEqual(shaman._action(move, 'SetVelocity2d')[0]['x']['value'], speed)
                self.assertEqual(shaman._action(move, 'Wait')[0]['time']['value'], 3)
                self.assertEqual(move['transitions'][0]['toState'], 'Turn Hero ' + turn)
                self.assertEqual(states['Turn Hero ' + turn]['transitions'][0]['toState'], 'Convo Start')

    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_spell_fall_source(self):
        """Independent timings for both extreme contacts in the native spell test."""
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        from world import entry_terrain_cooked
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        level = shaman.Catalog(source).files[shaman.SCENE]
        sc = shaman.Scene(source, level)
        getter = shaman._gid(sc, 'Knight Get Fireball')
        owner = shaman._child(sc, getter, 'Knight Cutscene Animator')
        orb = shaman._gid(sc, shaman.ORB)
        pickup = shaman._fsm(sc, orb, 'Vengeful Spirit')
        get = next(s for s in pickup['states'] if s['name'] == 'Get')
        # Getter takes the Hero Pos variable at contact, not the placed
        # prefab's position. Only the camera is moved by the later tweens.
        from focus import action_fields
        data = get['actionData']
        for name, expected in [('GetPosition', 'Hero'), ('SetPosition', 'Fireball Getter')]:
            idx, = [i for i, action in enumerate(data['actionNames'])
                    if action.endswith(name) and data['actionEnabled'][i]]
            self.assertEqual(action_fields(data, idx)['gameObject']['gameObject']['name'], expected)
            first = data['actionStartIndex'][idx]
            j = data['paramName'].index('vector', first, data['actionStartIndex'][idx + 1])
            pos = data['paramDataPos'][j]
            self.assertEqual(bytes(data['byteData'][pos + 12:pos + data['paramByteDataSize'][j]]), b'\x01Hero Pos')
        states = {s['name']: s for s in shaman._fsm(sc, getter, 'Get Fireball')['states']}
        for st in states.values():
            for tween in shaman._action(st, 'iTweenMoveBy'):
                self.assertEqual(tween['gameObject']['gameObject']['name'], 'Main Camera Obj')
        fall = {s['name']: s for s in shaman._fsm(sc, owner, 'Check Fall')['states']}

        def field(state, action, key):
            row, = shaman._action(state, action)
            return row[key]['value'] if isinstance(row[key], dict) else row[key]

        self.assertEqual(field(get, 'SetGravity2dScale', 'gravityScale'), 0)
        self.assertFalse(field(get, 'SetMeshRenderer', 'active'))
        self.assertEqual(shaman._action(get, 'SetGravity2dScale')[0]['gameObject']['gameObject']['name'], 'Hero')
        self.assertEqual(shaman._action(get, 'SetMeshRenderer')[0]['gameObject']['gameObject']['name'], 'Hero')
        # The authored Land and the resident hardLanding are separate
        # assets. Check that the resident mono version still lines up.
        land = fall['Land']['actionData']
        i = land['paramName'].index('audioClip')
        ref = land['fsmObjectParams'][land['paramDataPos'][i]]['value']
        original = source.read(source.ref(sc.file, ref))
        mono = source.read(source.file('resources.assets').objects[1215])
        self.assertEqual((original['m_Name'], mono['m_Name']), ('hero_land_hard', 'hero_land_hard mono test'))
        for key in ('m_Length', 'm_Frequency'):
            self.assertEqual(original[key], mono[key])
        for key in ('pitchMin', 'pitchMax', 'volume'):
            self.assertEqual(field(fall['Land'], 'AudioPlayerOneShotSingle', key), 1)
        self.assertEqual(field(fall['Land'], 'AudioPlayerOneShotSingle', 'delay'), 0)
        self.assertEqual([field(states[s], 'Wait', 'time') for s in ('Start', 'Rumble')], [3, 2])
        self.assertEqual(field(states['Rumble'], 'SetFsmBool', 'variableName'), 'RumblingMed')
        self.assertTrue(field(states['Rumble'], 'SetFsmBool', 'setValue'))
        self.assertFalse(field(states['Get'], 'SetFsmBool', 'setValue'))
        self.assertEqual(field(states['Get'], 'SendEventByName', 'sendEvent'), 'BigShake')
        self.assertEqual(field(fall['Fall'], 'Collision2dEventLayer', 'collideLayer'), 8)
        self.assertEqual(field(fall['Fall'], 'Collision2dEvent', 'collideTag'), 'TileMap')
        for state, next_state in [(states['Get'], 'Fall'), (fall['Fall'], 'Land'), (fall['Land'], 'Black')]:
            self.assertIn(('FINISHED', next_state), [(t['fsmEvent']['name'], t['toState']) for t in state['transitions']])
        # The dummy Knight, not the playable one, determines when Black can start.
        def component(name):
            value, = (t for k, t in sc.objects.values()
                      if k == name and t['m_GameObject']['m_PathID'] == owner)
            return value

        box = component('BoxCollider2D')
        offset = sc.point(owner)[1] - sc.point(getter)[1] + box['m_Offset']['y'] - box['m_Size']['y'] / 2
        self.assertEqual(round(offset * 65536), -32625)
        rigid = component('Rigidbody2D')
        self.assertEqual((rigid['m_GravityScale'], rigid['m_LinearDamping']), (0, 0))
        library = source.ref(sc.file, component('tk2dSpriteAnimator')['library'])
        clips = {c['name']: c for c in source.read(library)['clips']}
        for state, ticks in [(states['Get'], 45), (fall['Land'], 10)]:
            clip = clips[field(state, 'Tk2dPlayAnimationWithEvents', 'clipName')]
            self.assertEqual(field(state, 'Tk2dPlayAnimationWithEvents', 'animationCompleteEvent'), 'FINISHED')
            self.assertEqual(len(clip['frames']) * 60 / clip['fps'], ticks)

        # Include the maximum horizontal reach of both boxes around the trigger.
        x0, y0, x1, y1 = shaman._box(sc, orb)
        floors = [(a, b) for a, b in entry_terrain_cooked(source, level)
                  if min(a[0], b[0]) <= x1 + 1 and max(a[0], b[0]) >= x0 - 1
                  and min(a[1], b[1]) < 13 and max(a[1], b[1]) >= 7]
        self.assertEqual(floors, [((32, 7, 0), (0, 7, 0))])
        globals_file = source.file('globalgamemanagers')
        step = source.read(globals_file.objects[8])['Fixed Timestep']
        dt = step['m_Count'] * step['m_Rate']['m_Denominator'] / step['m_Rate']['m_Numerator']
        gravity = source.read(globals_file.objects[15])['m_Gravity']['y']
        gravity *= field(states['Fall'], 'SetGravity2dScale', 'gravityScale')
        self.assertAlmostEqual(dt, 0.02)
        self.assertEqual(gravity, -45)
        for hero, steps, ticks in [(round(y0 * 65536) + 7168, 19, 23), (round(y1 * 65536) + 91136, 24, 29)]:
            y, speed = hero / 65536 + offset, 0
            for _ in range(steps):
                self.assertGreater(y, 7)
                speed += gravity * dt
                y += speed * dt
            self.assertLessEqual(y, 7)
            self.assertEqual(round(steps * dt * 60), ticks)

    @unittest.skipUnless(Path(os.environ.get('HKD', ''), 'hollow_knight_Data').is_dir(), 'needs HKD')
    def test_spell_checkpoints(self):
        import sys
        sys.path.insert(0, str(ROOT / 'host'))
        import shaman
        source = shaman.Source(Path(os.environ['HKD'], 'hollow_knight_Data'))
        level = shaman.Catalog(source).files[shaman.SCENE]
        sc = shaman.Scene(source, level)
        owner = shaman._child(sc, shaman._gid(sc, 'Knight Get Fireball'), 'Knight Cutscene Animator')
        fall = shaman._fsm(sc, owner, 'Check Fall')
        death, hazard = shaman._spell_checkpoints(sc, level, fall)
        self.assertEqual(death, (47.37788009643555, 8.400625, -1))
        self.assertEqual(hazard, (47.439998626708984, 8.579999923706055, 1))

    @unittest.skipUnless((ROOT / 'data/shaman.rs').is_file(), 'needs host/shaman.py output')
    def test_shaman_sequence(self):
        with tempfile.TemporaryDirectory(prefix='hk-shaman-test-') as temp:
            binary = Path(temp) / 'shaman-tests'
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test',
                                       str(ROOT / 'tests/shaman_runtime.rs'), '-o', str(binary), *externs()],
                                      capture_output=True, text=True,
                                      env=dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game')))
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            self.assertIn('the_spell_is_met_summoned_taken_and_woken_from ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
