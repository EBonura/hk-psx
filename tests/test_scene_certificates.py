"""The guest build refuses joint residency before any cook or publication."""
import sys
import unittest
from pathlib import Path
from unittest.mock import patch
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'host'))


class SceneCertificates(unittest.TestCase):
    def test_build_rejects_joint_before_any_cook_or_publication(self):
        import build_guest
        # The refusal is an argument check: it must come before the symbol gate, the publisher's SDK check
        # (HK_OVERLAY_SDK) and any cook, so it holds in any environment.
        with patch.object(build_guest,'scene_manifest')as pack,patch.object(build_guest,'run')as run:
            with self.assertRaisesRegex(ValueError,'scene_gate'):build_guest.build(residency='joint')
            pack.assert_not_called()
            self.assertEqual(run.call_count,0,'build ran a tool before refusing the residency argument')

if __name__=='__main__':unittest.main()
