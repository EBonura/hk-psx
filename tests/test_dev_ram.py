"""HK_DEV_RAM=8 (host/dev_ram.py): the dev 8 MiB link layer, the disc name and the refused values."""
import importlib
import os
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

    def test_on_places_the_buffers_above_2_mib_before_bss_sees_them(self):
        dev_ram = load('8')
        out = dev_ram.layer(SCRIPT)
        self.assertIn('    DEVHIGH (rw) : ORIGIN = 0x80200000, LENGTH = 0x600000\n', out)
        high = out.index('.hk_dev_high (NOLOAD)')
        self.assertLess(high, out.index('    .text : {'))
        self.assertLess(out.index('*(.bss.HK_MUSIC_FIFO)'), out.index('*(.bss .bss.*)'))
        self.assertIn('} > DEVHIGH', out)
        self.assertEqual(dev_ram.disc_name('Hollow Knight (hk-psx)'), 'Hollow Knight (hk-psx) DEV-8MB')

    def test_other_values_are_refused(self):
        with self.assertRaises(ValueError):
            load('4')

    def test_a_changed_script_is_refused(self):
        dev_ram = load('8')
        with self.assertRaises(ValueError):
            dev_ram.layer(SCRIPT.replace('MODLINK', 'OTHER'))


if __name__ == '__main__':
    unittest.main()
