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

# What Rust source can read files with: include!-family macros, std::fs (also through `use std::{fs, ..}`
# and a bare `fs::`), File::open, path probes (exists, is_file, is_dir, metadata), env! (a build-time
# path), and other programs (std::process, Command).
FILE_READS = r'\binclude(_str|_bytes)?!|\bstd::fs\b|\bstd::\{[^}]*\bfs\b|\bfs::\w|\bFile::open\b|\bstd::process\b|\bCommand::new\b'
READS = re.compile(FILE_READS + r'|\benv!\s*\(|\.(exists|is_file|is_dir|try_exists|metadata)\s*\(')
# A string literal, or literals joined by `/` (ROOT/'game'/'src'/'x.rs'), that ends in .rs.
RUST_PATH = re.compile(r"""((?:['"][\w./-]+['"]\s*/\s*)*['"][\w./-]*\.rs['"])""")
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
            # Rust the module writes out itself (a probe source in a string) is checked in place.
            hit = re.search(FILE_READS, source)
            self.assertIsNone(hit, f'{name} carries Rust that reads files ({hit and hit.group(0)})')
            for joined in sorted(set(RUST_PATH.findall(source))):
                literal = '/'.join(re.findall(r"""['"]([\w./-]+)['"]""", joined))
                start = ROOT / literal
                if not start.is_file():
                    continue
                for path in sorted(rust_closure(start)):
                    hit = READS.search(path.read_text())
                    self.assertIsNone(hit, f'{name} compiles {path.relative_to(ROOT)}, which reads files '
                                           f'({hit and hit.group(0)}): take {name} out of tests/before_cook.txt')

    def test_paths_joined_with_slashes_are_found(self):
        source = "x = ROOT/'tests'/'npc_state_runtime.rs'; y = 'game/src/trim_policy.rs'"
        found = {'/'.join(re.findall(r"""['"]([\w./-]+)['"]""", j)) for j in RUST_PATH.findall(source)}
        self.assertEqual(found, {'tests/npc_state_runtime.rs', 'game/src/trim_policy.rs'})

    def test_reads_pattern_sees_every_spelling(self):
        for text in ('include!("x")', 'include_bytes!("x")', 'std::fs::read', 'use std::{fs, io};',
                     'fs::metadata(p)', 'fs::exists(p)', 'File::open(p)', 'Path::new(p).exists()', 'p.is_file()',
                     'env!("CARGO_MANIFEST_DIR")', 'std::process::Command::new("git")'):
            self.assertIsNotNone(READS.search(text), text)
        self.assertIsNone(READS.search('let fsm = 1; transform::fsx(2);'))

    def test_closure_follows_path_attributes(self):
        files = {p.relative_to(ROOT).as_posix() for p in rust_closure(ROOT / 'tests/scenery_occlusion_runtime.rs')}
        self.assertIn('game/src/scenery_occlusion.rs', files)
        self.assertIn('game/src/tile_runs.rs', files)


if __name__ == '__main__':
    unittest.main()
