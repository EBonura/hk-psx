"""Compile the real title module against bounded native GPU/pad traces."""
import json,os,struct,subprocess,tempfile,unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
class MenuRuntimeTests(unittest.TestCase):
    def test_real_menu_navigation_settings_start_and_retry_contract(self):
        build=subprocess.run(['cargo','build','--locked','--manifest-path',str(ROOT/'shared/hk-sim/Cargo.toml'),'--message-format=json'],check=True,capture_output=True,text=True)
        artifacts=[json.loads(line) for line in build.stdout.splitlines()]
        libraries=[Path(f) for a in artifacts if a.get('reason')=='compiler-artifact' and a['target']['name']=='hk_sim' for f in a['filenames'] if f.endswith('.rlib')]
        self.assertEqual(len(libraries),1)
        library=libraries[0]
        with tempfile.TemporaryDirectory(prefix='hk-menu-test-') as temp:
            root=Path(temp);(root/'game').mkdir();(root/'data').mkdir()
            pixels=256*240+64*240+2*192*32
            art=struct.pack('<8sHHI',b'HKMENU03',320,240,pixels)+bytes(512+pixels)+bytes([6]*95+[0])
            # The disc chunk carries the glyph sheet right after the title art
            # (host/build_guest.py boot_art), then the title's ornaments (10,768 bytes) the area cards' glyph strip (7,680) the controller icons (544), then the Baldur Shell HUD (928); MENU_BYTES is the title art alone.
            # The default style's extras follow (an empty "HKX1" blob), then the logos' 4bpp halves.
            (root/'data/menu.hk').write_bytes(art+bytes(12832+10768+7680+544)+bytes([0xA5])*928+b'HKX1'+bytes(508)+bytes(64))
            # Two logos of two halves each; the style table the cooker writes (menu.rs checks the names against menu_state).
            names=['Classic','HD','Grimm','GG','Infected','Shade','Steel','Eternal','Voidheart','Modern']
            (root/'data/menu_logos.rs').write_text('pub const LOGOS:[[(usize,u8,u8);2];2]=[[(0,8,4),(16,8,4)],[(32,8,4),(48,8,4)]];\npub const LOGO_BYTES:usize=64;\n'
                                                   'pub const STYLE_LOGO:[u8;10]=[0,0,0,0,0,0,0,0,1,0];\n'
                                                   'pub const COOKED_NAMES:[&str;10]='+json.dumps(names)+';\npub const DEFAULT_STYLE:u8=9;\n')
            # The art is read from the disc now; the guest links only its size,
            # checksum and glyph advances, which host/cook_menu.py generates.
            (root/'data/menu.rs').write_text(f'pub const MENU_BYTES:usize={len(art)};\npub const MENU_CHECKSUM:u32=0;\n'
                                              f'pub const MENU_METRICS:[u8;96]={[6]*95+[0]};\n')
            # The title's ornaments are cooked by hk-cook dialogue-art; the module links their offsets and sizes only.
            (root/'data/menu_ornaments.rs').write_text('pub const TITLE_FLEUR_TOP:(usize,u8,u8)=(0,192,25);\npub const TITLE_FLEUR_BOTTOM:(usize,u8,u8)=(2400,128,14);\n'
                                                       'pub const TITLE_POINTER:(usize,u8,u8)=(3296,20,14);\npub const TITLE_POINTER_MIRRORED:(usize,u8,u8)=(3436,20,14);\n'
                                                       'pub const TITLE_POINTER_SLOTS:[usize;12]=[3296,3436,3576,3716,3856,3996,4136,4276,4416,4556,4696,4836];\n'
                                                       'pub const TITLE_ORNAMENT_BYTES:usize=4976;\n')
            binary=root/'menu-tests';env=dict(os.environ,CARGO_MANIFEST_DIR=str(root/'game'))
            compiled=subprocess.run(['rustc','--edition=2021','-Awarnings','--test',str(ROOT/'tests/menu_runtime.rs'),'--extern','hk_sim='+str(library),'-L','dependency='+str(library.parent/'deps'),'-o',str(binary)],env=env,capture_output=True,text=True)
            self.assertEqual(compiled.returncode,0,compiled.stdout+compiled.stderr)
            run=subprocess.run([str(binary)],capture_output=True,text=True)
            self.assertEqual(run.returncode,0,run.stdout+run.stderr)


class PauseRuntimeTests(unittest.TestCase):
    def test_the_pause_list_and_its_panes(self):
        """game/src/pause.rs's own tests, in tests/pause_runtime.rs. One thread: they share the panes' statics."""
        from hk_externs import externs
        with tempfile.TemporaryDirectory(prefix='hk-pause-test-') as temp:
            binary=Path(temp)/'pause-tests'
            env=dict(os.environ,CARGO_MANIFEST_DIR=str(ROOT/'game'))
            compiled=subprocess.run(['rustc','--edition=2021','-Awarnings','--test',str(ROOT/'tests/pause_runtime.rs'),*externs(),'-o',str(binary)],env=env,capture_output=True,text=True)
            self.assertEqual(compiled.returncode,0,compiled.stdout+compiled.stderr)
            run=subprocess.run([str(binary),'pause::','--test-threads=1'],capture_output=True,text=True)
            self.assertEqual(run.returncode,0,run.stdout+run.stderr)
            self.assertIn('test pause::tests::map_shortcut_overrides_the_remembered_pane_without_turning_left ... ok',run.stdout)
            self.assertIn('test result: ok. 10 passed; 0 failed; 0 ignored;',run.stdout)
