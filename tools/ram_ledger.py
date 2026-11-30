#!/usr/bin/env python3
"""How far over or under the retail 2 MiB budget each build's resident image is.

The budget figure is free RAM below the module pool (docs/BUDGET.md, the build report's
`free_below_pool_bytes`): from the end of `.bss` to the pool, which sits under the stack reserve. A dev
8 MiB build (HK_DEV_RAM=8, host/dev_ram.py) links some buffers above 2 MiB instead; this counts them back,
so its figure is the one a retail link of the same tree would have (to within the buffers' 4-byte alignment).

Each argument is a library directory (its game.map), a link map, or a build report (build-*.json).

    python3 tools/ram_ledger.py build/lib-d8 build/lib-ship
    python3 tools/ram_ledger.py build/lib-d8 --label death-fx --ledger ../ram-ledger.tsv

--ledger appends one row per build to a TSV (date, label, retail free, over by, linked free, bytes above
2 MiB, source), the running "RAM over" record a feature-first branch keeps. Exit 0 always: it reports.
"""
import argparse
import datetime
import json
import re
from pathlib import Path


def from_map(path):
    text = Path(path).read_text()

    def assigned(name, default=None):
        m = re.search(r'\b' + name + r' = (0x[0-9a-fA-F]+)', text)
        if m:
            return int(m[1], 16)
        if default is None:
            raise ValueError(f'{path}: no {name} in the map')
        return default

    def section(name):
        m = re.search(r'^([0-9a-f]+)\s+[0-9a-f]+\s+([0-9a-f]+)\s+\d+\s+' + re.escape(name) + r'$', text, re.M)
        return (int(m[1], 16), int(m[2], 16)) if m else None

    bss = section('.bss')
    if not bss:
        raise ValueError(f'{path}: no .bss row in the map')
    # The link's own assignments (host/stack_budget.py, host/code_modules.py layer); RAM_SIZE is the SDK's 2M default
    # when the map has no override (a link from before the scene core).
    stack_init = 0x80000000 + assigned('RAM_SIZE_OVERRIDE', 0x200000) - 0x100
    pool_base = stack_init - assigned('STACK_RESERVE_OVERRIDE') - assigned('POOL_BYTES', 0)
    linked = pool_base - (bss[0] + bss[1])
    # A dev 8 MiB link assigns the moved buffers' bounds as absolute symbols (host/dev_ram.py).
    high = assigned('__hk_dev_high_end', 0) - assigned('__hk_dev_high_start', 0)
    return linked, high


def from_report(path):
    memory = json.loads(Path(path).read_text())['memory']
    return memory['free_below_pool_bytes'], memory.get('dev_high_bytes', 0)


def measure(arg):
    p = Path(arg)
    if p.is_dir():
        p = p / 'game.map'
    if p.suffix == '.json':
        linked, high = from_report(p)
    else:
        linked, high = from_map(p)
    return {'source': str(p), 'linked_free': linked, 'high': high, 'retail_free': linked - high}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('builds', nargs='+', help='library directory, link map or build report')
    ap.add_argument('--label', action='append', default=[], help='name for each build in order (default: its path)')
    ap.add_argument('--ledger', help='TSV to append one row per build to')
    args = ap.parse_args()
    rows = []
    for i, arg in enumerate(args.builds):
        row = measure(arg)
        row['label'] = args.label[i] if i < len(args.label) else arg
        rows.append(row)
    width = max(len(r['label']) for r in rows)
    print(f'{"build":<{width}}  {"retail free":>11}  {"verdict":<17}  {"linked free":>11}  {"above 2 MiB":>11}')
    for r in rows:
        free = r['retail_free']
        verdict = f'under by {free:,}' if free >= 0 else f'OVER by {-free:,}'
        print(f'{r["label"]:<{width}}  {free:>11,}  {verdict:<17}  {r["linked_free"]:>11,}  {r["high"]:>11,}'
              + ('  (dev 8 MiB)' if r['high'] else ''))
    if args.ledger:
        ledger = Path(args.ledger)
        new = not ledger.exists()
        now = datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%MZ')
        with ledger.open('a') as out:
            if new:
                out.write('date\tlabel\tretail_free\tover_by\tlinked_free\tabove_2mib\tsource\n')
            for r in rows:
                out.write(f'{now}\t{r["label"]}\t{r["retail_free"]}\t{max(0, -r["retail_free"])}\t'
                          f'{r["linked_free"]}\t{r["high"]}\t{r["source"]}\n')


if __name__ == '__main__':
    main()
