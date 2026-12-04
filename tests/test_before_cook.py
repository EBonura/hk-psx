"""tests/before_cook.txt: the host test modules the build runs before the cook.

The build traces those modules' Python processes and stops if one touches the cook's outputs
(host/hk-build/host_tests.rs). The tracer cannot see inside the Rust they compile and run, so this
checks it here: every Rust file named in a listed module that runs rustc, and every file those reach through
`mod` and `#[path]`, must read nothing at compile or run time (no include!, no std::fs), so a warm
checkout's stale data/ can never reach a before-cook test. A listed module may not run cargo,
whose build scripts and dependencies this cannot follow.
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LIST = ROOT / 'tests/before_cook.txt'

READS = re.compile(r'\binclude(_str|_bytes)?!|\bstd::fs\b|\bfs::(read|File|open)|\bFile::open\b|\benv!\s*\(')
PATH_MOD = re.compile(r'#\[path\s*=\s*"([^"]+)"\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;')
PLAIN_MOD = re.compile(r'^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;', re.M)


def listed():
    names = []
    for line in LIST.read_text().splitlines():
        line = line.split('#', 1)[0].strip()
        if line:
            names.append(line)
    return names


def rust_closure(start):
    """Every file `start` reaches through `mod` declarations; raises if one cannot be found."""
    seen, todo = set(), [start.resolve()]
    while todo:
        path = todo.pop()
        if path in seen:
            continue
        seen.add(path)
        text = path.read_text()
        with_path = set()
        for target, name in PATH_MOD.findall(text):
            with_path.add(name)
            todo.append((path.parent / target).resolve())
        for name in PLAIN_MOD.findall(text):
            if name in with_path:
                continue
            base = path.parent if path.name in ('mod.rs', 'lib.rs', 'main.rs') else path.parent / path.stem
            found = [p for p in (base / f'{name}.rs', base / name / 'mod.rs', path.parent / f'{name}.rs') if p.is_file()]
            if not found:
                raise FileNotFoundError(f'{path}: mod {name} not found')
            todo.append(found[0].resolve())
    return seen


class BeforeCookTests(unittest.TestCase):
    def test_list_is_sorted_unique_and_present(self):
        names = listed()
        self.assertEqual(names, sorted(set(names)))
        for name in names:
            self.assertTrue((ROOT / 'tests' / name).is_file(), name)

    def test_listed_modules_compile_only_rust_that_reads_nothing(self):
        for name in listed():
            source = (ROOT / 'tests' / name).read_text()
            self.assertNotRegex(source, r"""['"]cargo['"]""", f'{name} runs cargo')
            if not re.search(r"""['"]rustc['"]""", source):
                continue  # Reading a Rust file's text is a Python read, which the build traces.
            for literal in sorted(set(re.findall(r"""['"]([\w./-]+\.rs)['"]""", source))):
                start = ROOT / literal
                if not start.is_file():
                    continue
                for path in sorted(rust_closure(start)):
                    hit = READS.search(path.read_text())
                    self.assertIsNone(hit, f'{name} compiles {path.relative_to(ROOT)}, which reads files '
                                           f'({hit and hit.group(0)}): take {name} out of tests/before_cook.txt')

    def test_closure_follows_path_attributes(self):
        files = {p.relative_to(ROOT).as_posix() for p in rust_closure(ROOT / 'tests/scenery_occlusion_runtime.rs')}
        self.assertIn('game/src/scenery_occlusion.rs', files)
        self.assertIn('game/src/tile_runs.rs', files)


if __name__ == '__main__':
    unittest.main()
