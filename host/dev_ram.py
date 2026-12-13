"""HK_DEV_RAM=8: a development build that needs a dev kit's 8 MiB of main RAM. It never ships.

Development boards (DTL-H2000 class) had 8 MiB of main RAM where a retail console has 2 MiB, mirrored
four times across 0x80000000..0x80800000. A build made this way runs only on such a board, or on an
emulator built to model one (PSoXide's `devkit-ram` feature): it lets a feature be run and checked
while the resident image is still over the retail budget, before the RAM is won back.

What changes, and nothing else:

* The link. A few large zero-initialised buffers (`high_buffers()`) are not defined by the guest at all in
  this mode: it declares them `extern`, and the layered linker script gives each an absolute address from
  0x80200000 up, above the retail RAM. No section is allocated there, so the shared module publisher (SDK
  psoxide-hazard `overlay_pack`, which refuses any allocated section above 2 MiB or outside its
  resident/cold ownership) sees the same sections as a retail link. The EXE is unchanged in kind: no byte
  of it lands above 2 MiB, and the stack, the module pool, the scene core's window and every other address
  the retail layout fixes stay where they are. The low image gains the buffers' room, so code and data
  that no longer fit 2 MiB still link. Nothing clears them: the buffers moved are ones the game fills
  before it reads them, and an emulator powers on with RAM zeroed. `__hk_dev_high_start` and
  `__hk_dev_high_end` bound them in the map (tools/ram_ledger.py, host/build_report.py read them).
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
# Buffers moved above 2 MiB, by their `#[no_mangle]` / `link_name` symbol and size in bytes (the guest declares each one
# `extern` under `dev-ram-8m`). Zero-initialised buffers only, each one the game writes before it reads, and none a
# DMA channel reads or writes (the dev-kit gate masks DMA addresses to 2 MiB):
# * the music FIFO: the CD fills a sector before the ring uploads it; its size is audio_stream.rs FIFO_BYTES, which
#   tests/test_dev_ram.py checks;
# * the scene coverage arena (disc.rs COVERAGE_BUFFER): a validated chunk is copied in by the CPU before anything
#   reads it; its size is the cook's COVERAGE_ARENA_BYTES (data/scene_coverage_manifest.rs), read at link time;
# * the texture templates (render.rs TEMPLATES): a CPU table rewritten for every texture at each scene load, whose
#   power-on zeros are its ZERO; SCENE_TEXTURE_CAPACITY (data/scene_manifest.rs) entries of 20 bytes.
# * the alpha scissor cache (render.rs SCISSOR_CACHE): a CPU table whose power-on zeros are Entry::EMPTY (count
#   UNPREPARED), invalidated at every scene change including the first; SCENE_DRAW_CAPACITY entries of 40 bytes.
# * the dev tree tables (enemies.rs walker_trees `TREES`, the Walker and critter family trees a dev build runs): every
#   entry is valid as zeros (free), and main clears them once at boot (`enemies::clear_dev_trees`) since nothing else
#   clears this RAM; `TREES_BYTES` there is this reservation, and a const assertion holds the tables to it.
# * four more render tables (render.rs `dev_high!`), each all zero at power-on as its initial value is: the alpha covers
#   (COVERS, filled per texture at each scene load), the draw pool info (POOL_INFO, read only under its own valid
#   bits, which stay in .bss), the tile events (TILE_EVENTS, rebuilt before each read) and the secondary scissor cache
#   (SCISSOR_SECONDARY, invalidated at every scene change). They joined when the menus' Inventory and Map panes, the
#   shop's talk and the screens they raise outgrew the ones above (fit ledger, 2026-12-05). The draw records and the
#   tile draws (DRAW_RECORDS, TILE_DRAWS: `init` fills them for the bound view before anything reads them;
#   SCENE_DRAW_CAPACITY words each) joined the same day when the hit's crack, cooked at the size it is drawn,
#   outgrew the dev link by 4,376 B.
# Another buffer joins the list only when the overrun outgrows these.
TREES_SYMBOL = 'HK_DEV_TREES'
TREES_BYTES = 32_768
FIXED_BUFFERS = (('HK_MUSIC_FIFO', 90_112), (TREES_SYMBOL, TREES_BYTES))
COVERAGE_SYMBOL = 'HK_COVERAGE_BUFFER'


def coverage_bytes(root=None):
    """The cooked coverage arena size (0 before the cook has written its manifest)."""
    import re
    from pathlib import Path
    path = Path(root or Path(__file__).resolve().parents[1]) / 'data' / 'scene_coverage_manifest.rs'
    if not path.exists():
        return 0
    m = re.search(r'pub const COVERAGE_ARENA_BYTES:\s*usize\s*=\s*(\d+);', path.read_text())
    if not m:
        raise ValueError(f'{path}: no COVERAGE_ARENA_BYTES')
    return int(m[1])


TEMPLATES_SYMBOL = 'HK_RENDER_TEMPLATES'
# render.rs asserts size_of::<TextureTemplate>() == 20.
TEMPLATE_BYTES = 20


def template_bytes(root=None):
    """render.rs TEMPLATES: SCENE_TEXTURE_CAPACITY entries (0 before the cook has written its manifest)."""
    import re
    from pathlib import Path
    path = Path(root or Path(__file__).resolve().parents[1]) / 'data' / 'scene_manifest.rs'
    if not path.exists():
        return 0
    m = re.search(r'pub const SCENE_TEXTURE_CAPACITY:\s*usize\s*=\s*(\d+);', path.read_text())
    if not m:
        raise ValueError(f'{path}: no SCENE_TEXTURE_CAPACITY')
    return int(m[1]) * TEMPLATE_BYTES


SCISSOR_SYMBOL = 'HK_SCISSOR_CACHE'
# alpha_scissor_cache.rs asserts size_of::<Entry>() == 40.
SCISSOR_ENTRY_BYTES = 40


def scissor_bytes(root=None):
    """render.rs SCISSOR_CACHE: SCENE_DRAW_CAPACITY entries (0 before the cook has written its manifest)."""
    import re
    from pathlib import Path
    path = Path(root or Path(__file__).resolve().parents[1]) / 'data' / 'scene_manifest.rs'
    if not path.exists():
        return 0
    m = re.search(r'pub const SCENE_DRAW_CAPACITY:\s*usize\s*=\s*(\d+);', path.read_text())
    if not m:
        raise ValueError(f'{path}: no SCENE_DRAW_CAPACITY')
    return int(m[1]) * SCISSOR_ENTRY_BYTES


COVER_BYTES = 4  # pointer to the resident texture's 20-byte cover
TILE_EVENTS_BYTES = 5896
SCISSOR_SECONDARY_BYTES = 5184
# render.rs DRAW_RECORDS (a 32-bit pointer) and TILE_DRAWS ((u16, u16)): 4 bytes a draw each.
DRAW_WORD_BYTES = 4


def _manifest_const(root, file, name):
    import re
    from pathlib import Path
    path = Path(root or Path(__file__).resolve().parents[1]) / 'data' / file
    if not path.exists():
        return 0
    m = re.search(rf'pub const {name}:\s*usize\s*=\s*(\d+);', path.read_text())
    if not m:
        raise ValueError(f'{path}: no {name}')
    return int(m[1])


def render_buffers(root=None):
    """render.rs `dev_high!` tables: (symbol, bytes)."""
    textures = _manifest_const(root, 'scene_manifest.rs', 'SCENE_TEXTURE_CAPACITY')
    pool = _manifest_const(root, 'scene_coverage_manifest.rs', 'COVERAGE_GROUP_POOL_CAPACITY')
    draws = _manifest_const(root, 'scene_manifest.rs', 'SCENE_DRAW_CAPACITY')
    return (('HK_RENDER_COVERS', textures * COVER_BYTES), ('HK_POOL_INFO', pool * 2),
            ('HK_TILE_EVENTS', TILE_EVENTS_BYTES), ('HK_SCISSOR_SECONDARY', SCISSOR_SECONDARY_BYTES),
            ('HK_RENDER_DRAW_RECORDS', draws * DRAW_WORD_BYTES), ('HK_RENDER_TILE_DRAWS', draws * DRAW_WORD_BYTES))


def high_buffers(root=None):
    """(symbol, bytes) of every buffer linked above 2 MiB, in address order."""
    return FIXED_BUFFERS + ((COVERAGE_SYMBOL, coverage_bytes(root)), (TEMPLATES_SYMBOL, template_bytes(root)),
                            (SCISSOR_SYMBOL, scissor_bytes(root))) + render_buffers(root)


def high_bytes(root=None):
    """The bytes the moved buffers take above 2 MiB (each 4-aligned)."""
    return sum((size + 3) & ~3 for _, size in high_buffers(root))


def layer(script):
    """The layered linker script (code_modules.layer's output) with each moved buffer's absolute address assigned
    before `.text`. Unchanged when the mode is off."""
    if not ON:
        return script
    import re

    at = HIGH_BASE
    rows = ['    /* hk-psx HK_DEV_RAM=8 (host/dev_ram.py): buffers above the retail 2 MiB. A dev kit only. */',
            f'    __hk_dev_high_start = {at:#x};']
    for name, size in high_buffers():
        rows.append(f'    {name} = {at:#x};')
        at += (size + 3) & ~3
    if at > HIGH_END:
        raise ValueError('the moved buffers do not fit the dev kit\'s RAM')
    rows += [f'    __hk_dev_high_end = {at:#x};', '']
    out, count = re.subn(r'^(    \.text : \{)$', '\n'.join(rows) + r'\n\1', script, flags=re.M)
    if count != 1:
        raise ValueError('linker script changed; review the dev 8 MiB layer: .text')
    return out
def disc_name(name):
    return name + DISC_SUFFIX if ON else name
