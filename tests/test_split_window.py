"""Exercise production arena placement with the Fungus1_04 gate's actual chunk sizes."""
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class SplitWindowTests(unittest.TestCase):
    def test_concurrent_read_survives_each_remaining_output(self):
        source = (ROOT / 'game/src/disc.rs').read_text()
        # The target-only driver needs MMIO. Compile its unmodified placement
        # methods with just the pack accessors replaced by recorded descriptors.
        start = source.index("    fn window_sectors(")
        end = source.index("    /// Sectors a prefetch of", start)
        fixture = """
const ARENA_TOTAL: usize = 207 * 2048;
const SECTOR_BYTES: usize = 2048;
struct Cache;
// Stored bytes, raw length, decoded output base. Code and SFX are not decoded.
const GROUP: &[(usize, usize, usize)] = &[
    (86308,0,0), (187552,0,0), (11838,17076,0), (12547,27460,0),
    (13749,32768,0), (13091,32768,0), (10978,32768,0), (14822,32768,0),
    (5390,32768,0), (12227,32768,0), (11738,32768,0), (12383,32768,0),
    (13180,32768,0), (9076,32768,0), (3088,32768,0), (7007,32768,0),
    (4590,32768,0), (5295,6816,0), (2048,0,0),
    (168598,221488,0), (5958,14516,221488),
];
fn staged_len(_:usize)->usize { GROUP.len() }
fn member(_:usize,j:usize)->usize { j }
fn chunk_spec(j:usize)->Option<(usize,u32,usize)> { Some((GROUP[j].0,0,0)) }
fn in_place(_:usize,j:usize)->Option<(usize,usize)> { Some((GROUP[j].1,GROUP[j].2)) }
impl Cache {
""" + source[start:end] + """
}
fn main() {
    let k = Cache.split_at(15).unwrap();
    assert_eq!(k,13);
    let a = ARENA_TOTAL - Cache.window_sectors(15,0,k)*SECTOR_BYTES;
    let b = Cache.split_b_base(15);
    assert!(Cache.window_fits_at(15,k,GROUP.len(),b));
    let end = b + Cache.window_sectors(15,k,GROUP.len())*SECTOR_BYTES;
    let mut concurrent = false;
    for j in 0..k {
        if a + Cache.window_sectors(15,0,j)*SECTOR_BYTES >= end {
            let (_,raw,lo) = GROUP[j];
            assert!(lo+raw <= b, "A[{j}] writes through {b} into B");
            concurrent |= raw != 0;
        }
    }
    assert!(concurrent, "the actual gate still supports overlapping the read");
}
"""
        with tempfile.TemporaryDirectory(prefix='hk-window-') as d:
            exe = Path(d) / 'windows'
            subprocess.run(['rustc', '--edition=2021', '-Awarnings',
                            '-Zcrate-attr=feature(optimize_attribute)', '-', '-o', exe],
                           cwd=ROOT, input=fixture, text=True, check=True)
            subprocess.run([exe], check=True)


if __name__ == '__main__':
    unittest.main()
