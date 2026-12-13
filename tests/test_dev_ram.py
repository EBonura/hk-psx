"""HK_DEV_RAM=8 (host/dev_ram.py): the dev 8 MiB link layer, the disc name and the refused values."""
import importlib
import os
import re
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))

SCRIPT = ('MEMORY {\n'
          '    IMAGE (rwx) : ORIGIN = 0, LENGTH = 1\n'
          '    MODLINK (rwx) : ORIGIN = 0x90000000, LENGTH = 0x10000\n'
          '}\n'
          'SECTIONS {\n'
          '    .text : {\n'
          '    }\n'
          '    .bss (NOLOAD) : {\n'
          '        *(.bss .bss.*);\n'
          '    }\n'
          '}\n')


def load(value):
    env = {k: v for k, v in os.environ.items() if k != 'HK_DEV_RAM'}
    if value is not None:
        env['HK_DEV_RAM'] = value
    with patch.dict(os.environ, env, clear=True):
        import dev_ram
        return importlib.reload(dev_ram)


class DevRam(unittest.TestCase):
    def tearDown(self):
        load(None)

    def test_off_leaves_the_script_and_the_name(self):
        for value in (None, '', '0', '2'):
            dev_ram = load(value)
            self.assertFalse(dev_ram.ON)
            self.assertEqual(dev_ram.layer(SCRIPT), SCRIPT)
            self.assertEqual(dev_ram.disc_name('Hollow Knight (hk-psx)'), 'Hollow Knight (hk-psx)')

    def test_on_gives_the_buffers_addresses_above_2_mib_and_allocates_nothing_there(self):
        dev_ram = load('8')
        out = dev_ram.layer(SCRIPT)
        # No section and no memory region above 2 MiB: the shared publisher refuses any allocated section
        # outside the resident image's bounds.
        self.assertNotIn('NOLOAD) : {\n        __hk', out)
        self.assertNotIn('DEVHIGH', out)
        self.assertIn('    __hk_dev_high_start = 0x80200000;\n', out)
        self.assertIn('    HK_MUSIC_FIFO = 0x80200000;\n', out)
        self.assertIn(f'    __hk_dev_high_end = {0x80200000 + dev_ram.high_bytes():#x};\n', out)
        self.assertLess(out.index('HK_MUSIC_FIFO ='), out.index('    .text : {'))
        self.assertEqual(dev_ram.disc_name('Hollow Knight (hk-psx)'), 'Hollow Knight (hk-psx) DEV-8MB')

    def test_the_moved_sizes_match_the_guest(self):
        dev_ram = load('8')
        src = (ROOT / 'game/src/audio_stream.rs').read_text()
        sectors = int(re.search(r'const FIFO_SECTORS: usize = (\d+);', src)[1])
        sector = int(re.search(r'const SECTOR: usize = (\d+);', src)[1])
        self.assertEqual(dict(dev_ram.high_buffers())['HK_MUSIC_FIFO'], sectors * sector)

    def test_the_tree_tables_reservation_matches_the_guest(self):
        dev_ram = load('8')
        src = (ROOT / 'game/src/enemies.rs').read_text()
        self.assertIn('#[link_name = "HK_DEV_TREES"]', src)
        self.assertEqual(int(re.search(r'const TREES_BYTES: usize = ([\d_]+);', src)[1].replace('_', '')), dev_ram.TREES_BYTES)
        self.assertEqual(dict(dev_ram.high_buffers())['HK_DEV_TREES'], dev_ram.TREES_BYTES)
    def test_the_scissor_cache_size_matches_the_guest(self):
        dev_ram = load('8')
        render = (ROOT / 'game/src/render.rs').read_text()
        self.assertIn('type ScissorCache = alpha_scissor_cache::Primary<MAX_DRAWS>;', render)
        self.assertIn('"HK_SCISSOR_CACHE"', render)
        self.assertIn('const MAX_DRAWS: usize = crate::disc::SCENE_DRAW_CAPACITY;', render)
        cache = (ROOT / 'game/src/alpha_scissor_cache.rs').read_text()
        entry = int(re.search(r'size_of::<Entry>\(\) == (\d+)', cache)[1])
        self.assertEqual(entry, dev_ram.SCISSOR_ENTRY_BYTES)
        self.assertEqual(int(re.search(r'const UNPREPARED: u8 = (\d+);', cache)[1]), 0)
        manifest = (ROOT / 'data/scene_manifest.rs').read_text()
        draws = int(re.search(r'pub const SCENE_DRAW_CAPACITY:\s*usize\s*=\s*(\d+);', manifest)[1])
        slots = int(re.search(r'const PRIMARY_ENTRIES: usize = (\d+);', cache)[1])
        self.assertEqual(slots, dev_ram.SCISSOR_ENTRIES)
        self.assertIn(f'size_of::<ScissorCache>() == {slots} * {entry} + 2 * MAX_DRAWS', render)
        self.assertEqual(dict(dev_ram.high_buffers())['HK_SCISSOR_CACHE'], slots * entry + 2 * draws)

    def test_the_render_tables_match_the_guest(self):
        dev_ram = load('8')
        render = (ROOT / 'game/src/render.rs').read_text()
        for sym in ('HK_RENDER_COVERS', 'HK_POOL_INFO', 'HK_TILE_EVENTS', 'HK_SCISSOR_SECONDARY', 'HK_RENDER_DRAW_RECORDS',
                    'HK_RENDER_TILE_DRAWS'):
            self.assertIn(f'"{sym}"', render)
        self.assertIn(f'size_of::<tile_events::Events<MAX_DRAWS>>() == {dev_ram.TILE_NODE_BYTES} + 2 * MAX_DRAWS', render)
        self.assertIn(f'size_of::<alpha_scissor_cache::Secondary>() == {dev_ram.SCISSOR_SECONDARY_BYTES}', render)
        self.assertIn(f'size_of::<alpha_scissor_cache::Cover>() == {dev_ram.COVER_BYTES}', render)
        self.assertIn('[u16; POOL_INFO_CAPACITY]', render)
        sizes = dict(dev_ram.high_buffers())
        manifest = (ROOT / 'data/scene_manifest.rs').read_text()
        textures = int(re.search(r'pub const SCENE_TEXTURE_CAPACITY:\s*usize\s*=\s*(\d+);', manifest)[1])
        self.assertEqual(sizes['HK_RENDER_COVERS'], textures * 4)
        self.assertIn(f'size_of::<BoundTexture>() == {dev_ram.TEMPLATE_BYTES}', render)
        self.assertEqual(sizes['HK_RENDER_TEMPLATES'], textures * 12)
        draws = int(re.search(r'pub const SCENE_DRAW_CAPACITY:\s*usize\s*=\s*(\d+);', manifest)[1])
        self.assertEqual(sizes['HK_TILE_EVENTS'], 1800 + 2 * draws)
        self.assertEqual(sizes['HK_RENDER_DRAW_RECORDS'], draws * 4)
        self.assertEqual(sizes['HK_RENDER_TILE_DRAWS'], draws * 4)

    def test_tile_events_scale_with_cooked_draw_capacity(self):
        dev_ram = load('8')
        for draws in (32, 480, 768, 1024):
            with patch.object(dev_ram, '_manifest_const', return_value=draws):
                sizes = dict(dev_ram.render_buffers())
            self.assertEqual(sizes['HK_TILE_EVENTS'], 300 * 6 + 2 * draws)

    def test_other_values_are_refused(self):
        with self.assertRaises(ValueError):
            load('4')

    def test_a_changed_script_is_refused(self):
        dev_ram = load('8')
        with self.assertRaises(ValueError):
            dev_ram.layer(SCRIPT.replace('    .text : {', '    .code : {'))


if __name__ == '__main__':
    unittest.main()
