"""The Hunter's Journal: the cook's pure parts, and the guest's journal and Hunter against the cooked table."""
import os, subprocess, sys, tempfile, unittest
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'host'))
import journal
from hk_externs import externs


class CookTests(unittest.TestCase):
    def test_no_name_is_no_journal_byte(self):
        self.assertEqual(journal.name_index(None), journal.NONE)
        self.assertEqual(journal.name_index(''), journal.NONE)

    def test_distinct_names_keep_first_appearance_and_shared_names(self):
        entries = [{'playerDataName': 'Crawler'}, {'playerDataName': 'Buzzer'}, {'playerDataName': 'Crawler'},
                   {'playerDataName': ''}]
        self.assertEqual(journal.distinct_names(entries), ['Crawler', 'Buzzer'])


class RuntimeTests(unittest.TestCase):
    def test_kills_page_and_choice(self):
        if not (ROOT / 'data/journal.rs').is_file():
            self.skipTest('the journal is not cooked; the build cooks it')
        with tempfile.TemporaryDirectory() as temp:
            binary = Path(temp) / 'journal_runtime'
            env = dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT / 'game'))
            compiled = subprocess.run(['rustc', '--edition=2021', '-Awarnings', '--test', str(ROOT / 'tests/journal_runtime.rs'),
                                       '-o', str(binary), *externs()], env=env, capture_output=True, text=True)
            self.assertEqual(compiled.returncode, 0, compiled.stdout + compiled.stderr)
            run = subprocess.run([str(binary)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
