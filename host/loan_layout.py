"""Offline check of the experimental 2 MiB room allocator, never a publication permit.

Use lengths from verified linked descriptors and transports, in bytes. Each row
starts with nine fixed slots in module order (Shade through late art), then
the cold pool limit and the scene suffix reserved against prefetch, in sectors.
The guest always grants the first four owned effects in addition to the legacy
HK_FX_FIT result. Slots may alias only across mutually exclusive demands.
"""
from dataclasses import dataclass

SECTOR = 2048
POOL = 110592
POOL_BASE = 0x801D6F00
SCENE = 423936
HORNET = 34
SHADE, DEATH, WAKE, FX, FX_SPELL, SPELL, THORNS, WOMB, LATE = range(9)
PRIORITY = (FX, FX_SPELL, THORNS, WOMB, SPELL, LATE)


@dataclass(frozen=True)
class Room:
    code: dict[int, int]  # module id -> linked image bytes
    art_image: int  # room data image bytes charged by the legacy publisher
    art_reserve: int  # whole room art transport including decode headroom
    scene_used: int  # aligned resident scene + metadata
    scene_capacity: int  # resident descriptor capacity before loans
    coverage_used: int
    reserves: tuple[int, ...]  # full transport reserves for modules 43..51
    fit: tuple[int, int, int]  # light, Shade, retired HK_FX_FIT bytes


def _cold_end(room: Room, limit: int) -> int:
    """Cold first fit decreasing, including signed-low-half relocation windows."""
    placed = []
    # The guest chooses code before art on ties. Only code needs a window.
    images = [(size, module) for module, size in room.code.items()]
    if room.art_reserve:
        images.append((room.art_reserve, None))
    for size, module in sorted(images, key=lambda entry: -entry[0]):
        at = 0
        for first, end in sorted(placed) + [(limit, limit)]:
            if module is not None:
                left = 65536 - ((POOL_BASE + at + 32768) & 65535)
                if size > left:
                    at += left
            if at + size <= first:
                placed.append((at, at + size))
                break
            at = end
        else:
            raise ValueError(f'cold pool overflow placing module {module}')
    return max((end for _, end in placed), default=0)


def _budgets(room: Room) -> tuple[int, int, int]:
    if not room.code and not room.art_image:
        return (255, 255, 255)  # no publisher row for an empty room
    light = POOL - 4096 - sum(room.code.values()) - room.art_image
    light -= max(room.reserves[DEATH], room.reserves[WAKE])
    full = light if HORNET in room.code else light - room.reserves[SHADE]
    retired = light + room.code.get(HORNET, 0)
    return tuple(max(0, n // SECTOR) for n in (light, full, retired))


def _requests(room: Room):
    for retired in range(2 if HORNET in room.code else 1):
        for shade in (False, True):
            for wants in range(64):
                left = room.fit[2 if retired else int(shade)] * SECTOR
                live = [SHADE] if shade else []
                for bit, pack in enumerate(PRIORITY):
                    if not wants & (1 << bit):
                        continue
                    size = room.reserves[pack]
                    granted = size <= left
                    if granted:
                        left -= size
                    if granted or bit < 4:
                        live.append(pack)
                for clip in ([], [DEATH], [WAKE]):
                    yield live + clip


def validate(room: Room, row: bytes, coverage: int) -> int:
    """`coverage` is the arena the row was planned against (hk-build loan_layout.rs Plan.coverage)."""
    """Return cold pool headroom in bytes, or raise ValueError on any unsafe demand."""
    if not isinstance(row, bytes) or len(row) != 11:
        raise ValueError('expected exactly 11 placement bytes')
    if any(type(x) is not int or x < 0 or x % 4 for x in (
        room.scene_used, room.scene_capacity, room.coverage_used, room.art_image,
        room.art_reserve, *room.reserves, *room.code.values(),
    )):
        raise ValueError('expected nonnegative word-aligned byte lengths')
    if any(type(m) is not int or not 0 <= m < 37 or not 0 < n <= 65536
           for m, n in room.code.items()):
        raise ValueError('invalid code module or size')
    if len(room.reserves) != 9 or any(not n or n % SECTOR for n in room.reserves):
        raise ValueError('expected nine nonzero carried transport reservations in whole sectors')
    if (room.art_reserve % SECTOR or bool(room.art_reserve) != bool(room.art_image)
            or room.art_reserve < room.art_image):
        raise ValueError('invalid room art reservation')
    if room.fit != _budgets(room):
        raise ValueError('stale HK_FX_FIT budgets')

    cold = row[9] * SECTOR
    scene_end = room.scene_used + row[10] * SECTOR
    if not (cold <= POOL and 0 < room.scene_used <= room.scene_capacity <= SCENE
            and scene_end <= SCENE and 0 < room.coverage_used <= coverage):
        raise ValueError('invalid arena prefix or prefetch boundary')
    headroom = cold - _cold_end(room, cold)
    bases = (0, room.scene_used, room.coverage_used)
    floors = (cold, room.scene_used, room.coverage_used)
    limits = (POOL, scene_end, coverage)
    spans = {}
    for pack, slot in enumerate(row[:9]):
        if slot == 255 and pack in (SPELL, LATE):
            continue
        arena, offset = divmod(slot, 64)
        if arena >= 3:
            raise ValueError(f'invalid arena for pack {pack}')
        start = bases[arena] + offset * SECTOR
        end = start + room.reserves[pack]
        if start < floors[arena] or end > limits[arena]:
            raise ValueError(f'pack {pack} outside reserved suffix')
        spans[pack] = (arena, start, end)

    # lease() evicts old occupants only in the pool. A scene or coverage
    # alias leaves a stale resident bit even across mutually exclusive clips.
    for arena in (1, 2):
        last = 0
        for _, start, end in sorted(span for span in spans.values() if span[0] == arena):
            if start < last:
                raise ValueError(f'non-evictable overlap in arena {arena}')
            last = end

    for live in _requests(room):
        last = [0, 0, 0]
        if any(pack not in spans for pack in live):
            raise ValueError(f'missing granted pack in {live}')
        for arena, start, end in sorted(spans[pack] for pack in live):
            if start < last[arena]:
                raise ValueError(f'overlap in arena {arena} for packs {live}')
            last[arena] = end
    return headroom
