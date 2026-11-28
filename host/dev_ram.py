"""HK_DEV_RAM=8: a development build that needs a dev kit's 8 MiB of main RAM. It never ships.

Development boards (DTL-H2000 class) had 8 MiB of main RAM where a retail console has 2 MiB, mirrored
four times across 0x80000000..0x80800000. A build made this way runs only on such a board, or on an
emulator built to model one (PSoXide's `devkit-ram` feature): it lets a feature be run and checked
while the resident image is still over the retail budget, before the RAM is won back.

What changes, and nothing else:

* The link. A few large zero-initialised buffers (`HIGH_SECTIONS`) leave `.bss` for `.hk_dev_high`, a
  NOLOAD section at 0x80200000, above the retail RAM. The EXE is unchanged in kind: no byte of it lands
  above 2 MiB, and the stack, the module pool, the scene core's window and every other address the
  retail layout fixes stay where they are. The low image gains that buffer's room, so code and data
  that no longer fit 2 MiB still link. `_start` does not clear the section: the buffers moved are ones
  the game fills before it reads them, and an emulator powers on with RAM zeroed.
* The guest: feature `dev-ram-8m`, which makes `main` stop at once (a BREAK, the fault the gates
  count) when the RAM above 2 MiB is a mirror of the RAM below it, as on a retail console.
* The name: the disc is `Hollow Knight (hk-psx) DEV-8MB` with volume `HKDEV8`, so it can never replace
  or pass for the shipping pair. (dist/hk-psx.exe, an internal copy, keeps its name; its gate receipt names
  the feature.)
* The refusals: hk-build will not write a DEV disc to the user's disc library (the default `--library`),
  and does not pin docs/BUDGET.md from it. The build report carries `dev_ram` with `ships: false` and
  the retail figure: how far over or under the 2 MiB budget the image would be with the buffers back
  in `.bss` (tools/ram_ledger.py prints it for any build).
"""
import os

_VALUE = os.environ.get('HK_DEV_RAM', '').strip()
if _VALUE not in ('', '0', '2', '8'):
    raise ValueError(f'HK_DEV_RAM={_VALUE!r}: 8 (a dev kit\'s 8 MiB) or unset/0/2 (the retail console)')
ON = _VALUE == '8'

FEATURE = 'dev-ram-8m'
DISC_SUFFIX = ' DEV-8MB'
VOLUME = 'HKDEV8'
# The RAM a dev kit has past the retail 2 MiB, as KSEG0 addresses.
HIGH_BASE = 0x80200000
HIGH_END = 0x80800000
# Input sections moved above 2 MiB. Zero-initialised buffers only, each one the game writes before it reads
# (the music FIFO: the CD fills a sector before the ring uploads it). 90,112 B today, far more than the image is
# over; another buffer joins the list only when the overrun outgrows it.
HIGH_SECTIONS = ('.bss.HK_MUSIC_FIFO',)


def layer(script):
    """The layered linker script (code_modules.layer's output) with `.hk_dev_high` before `.text`, so its rules
    take their input sections before `.bss`'s catch-all does. Unchanged when the mode is off."""
    if not ON:
        return script
    import re

    def sub(pattern, replacement, text):
        out, count = re.subn(pattern, replacement, text, flags=re.M)
        if count != 1:
            raise ValueError('linker script changed; review the dev 8 MiB layer: ' + pattern)
        return out
    script = sub(r'^(    MODLINK \(rwx\) : [^\n]*)$',
                 r'\1\n    DEVHIGH (rw) : ORIGIN = %#x, LENGTH = %#x' % (HIGH_BASE, HIGH_END - HIGH_BASE), script)
    block = ['    /* hk-psx HK_DEV_RAM=8 (host/dev_ram.py): buffers above the retail 2 MiB. A dev kit only. */',
             '    .hk_dev_high (NOLOAD) : {',
             '        __hk_dev_high_start = .;',
             *[f'        *({name})' for name in HIGH_SECTIONS],
             '        . = ALIGN(4);',
             '        __hk_dev_high_end = .;',
             '    } > DEVHIGH',
             '']
    return sub(r'^(    \.text : \{)$', '\n'.join(block) + r'\n\1', script)


def disc_name(name):
    return name + DISC_SUFFIX if ON else name
