"""A door the cook does not resolve is listed with its reason, never silently gone (host/world.py resolve_gates)."""
import json
import sys
import unittest
from unittest import mock
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))
import world


def gate(name, target, entry, **changes):
    found = {'source': f'level1:{name}', 'name': name, 'enabled': True, 'target_scene': target, 'entry_point': entry,
             'trigger_bounds': [0, 0, 1, 1], 'position': [1.0, 1.0, 0.0]}
    found.update(changes)
    return found


class GateCensusTests(unittest.TestCase):
    def test_each_unresolved_door_names_its_reason(self):
        here = {'scene_id': 0, 'scene_name': 'A', 'file': 'level1', 'gates': [
            gate('top1', 'C', 'bot1'),
            gate('left1', 'B', 'right1', enabled=False),
            gate('right1', 'B', 'nowhere'),
            gate('bot1', 'B', 'left1', trigger_bounds=None),
        ]}
        del here['gates'][3]['trigger_bounds']
        there = {'scene_id': 1, 'scene_name': 'B', 'file': 'level2', 'gates': [gate('left1', 'A', 'right1')]}
        report = {'scenes': [here, there], 'regions': []}
        self.assertEqual(world.resolve_gates(report, [], here), [])
        self.assertEqual([(d['name'], d['reason']) for d in here['dropped_gates']], [
            ('top1', 'target scene not admitted'),
            ('left1', 'disabled'),
            ('right1', "entry point 'nowhere' matches 0 gates of the target"),
            ('bot1', 'no trigger bounds'),
        ])
        there['resolved_gates'] = []
        here['resolved_gates'] = []
        there['dropped_gates'] = []
        line = world.census_line([here, there])
        self.assertIn('4 dropped', line)
        self.assertIn('unadmitted targets: C', line)

    def test_a_door_control_door_resolves_with_its_component_disabled(self):
        # Dirtmouth's door_mapper: the TransitionPoint ships disabled and the Door Control FSM departs anyway.
        here = {'scene_id': 0, 'scene_name': 'A', 'file': 'level1', 'gates': [
            gate('door1', 'B', 'left1', enabled=False, door_control={'target_scene': 'B', 'entry_point': 'left1'})]}
        there = {'scene_id': 1, 'scene_name': 'B', 'file': 'level2', 'gates': [gate('left1', 'A', 'door1')]}
        report = {'scenes': [here, there], 'regions': []}
        with mock.patch.object(world, 'locate_region', lambda regions, scene_id, xy: 0), \
                mock.patch.object(world, 'entry_ground_y', lambda file, x, y, distance=None: y):
            resolved = world.resolve_gates(report, [], here)
        self.assertEqual(here['dropped_gates'], [])
        self.assertEqual([(g['target_scene'], g['side']) for g in resolved], [(1, 5)])

    def test_door_arrival_cannot_silently_infer_a_wrong_walk_direction(self):
        for entry in ('right1', 'top1'):
            with self.subTest(entry=entry):
                here = {'scene_id': 0, 'scene_name': 'A', 'file': 'level1', 'gates': [
                    gate('door1', 'B', entry, door_control={'target_scene': 'B', 'entry_point': entry})]}
                there = {'scene_id': 1, 'scene_name': 'B', 'file': 'level2', 'gates': [gate(entry, 'A', 'door1')]}
                with mock.patch.object(world, 'locate_region', return_value=0), \
                        mock.patch.object(world, 'entry_ground_y', return_value=1.0), \
                        self.assertRaisesRegex(ValueError, 'expected left or door entry'):
                    world.resolve_gates({'scenes': [here, there], 'regions': []}, [], here)

    def test_ascent_uses_the_same_bottom_marker_as_top1_but_requires_a_door_press(self):
        here = {'scene_id': 2, 'scene_name': 'Crossroads_01', 'file': 'level37', 'gates': [
            gate('top1', 'Town', 'bot1'),
            gate('door1', 'Town', 'bot1', source='level37:5309', door_control={'ascent': True})]}
        town = {'scene_id': 1, 'scene_name': 'Town', 'file': 'level7', 'gates': [
            gate('bot1', 'Crossroads_01', 'top1', respawn_marker=[4., 5.], always_enter='right')]}
        with mock.patch.object(world, 'locate_region', return_value=100):
            top, enter = world.resolve_gates({'scenes': [here, town], 'regions': []}, [], here)
        self.assertEqual((top['side'], enter['side']), (3, 6))
        self.assertEqual(enter['spawn'], top['spawn'])
        self.assertEqual(enter['entry_vy'], top['entry_vy'])
        self.assertNotEqual(enter['entry_vy'], 0)

    def test_a_side_exit_into_a_door_carries_the_door_entry_bit(self):
        # Room_Charm_Shop's left1 leads to Crossroads_04's door_charmshop: the Knight enters at a door, with no walk-in.
        here = {'scene_id': 0, 'scene_name': 'A', 'file': 'level1', 'gates': [gate('left1', 'B', 'door1')]}
        there = {'scene_id': 1, 'scene_name': 'B', 'file': 'level2', 'gates': [
            gate('door1', 'A', 'left1', door_control={'target_scene': 'A', 'entry_point': 'left1'})]}
        report = {'scenes': [here, there], 'regions': []}
        with mock.patch.object(world, 'locate_region', lambda regions, scene_id, xy: 0), \
                mock.patch.object(world, 'entry_ground_y', lambda file, x, y, distance=None: y):
            resolved = world.resolve_gates(report, [], here)
        self.assertEqual([g['side'] for g in resolved], [1 | world.DOOR_ENTRY])


if __name__ == '__main__':
    unittest.main()
