//! Five GP0 words per rectangle, including its own texture page command.
//! Three complete commands share one DMA tag. No command spans a packet.

pub const GROUP: usize = 3;
const WORDS: usize = 5;
pub const PACKET_WORDS: usize = 1 + GROUP * WORDS;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Glyph {
    pub mode: u32,
    pub color: u32,
    pub xy: u32,
    pub uv: u32,
    pub wh: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Packet {
    tag: u32,
    items: [Glyph; GROUP],
}

const _: () = assert!(core::mem::size_of::<Glyph>() == 4 * WORDS);
const _: () = assert!(core::mem::size_of::<Packet>() == 4 * (1 + GROUP * WORDS));
#[cfg(not(test))]
const _: () = assert!(GROUP * WORDS <= psx_gpu::chain::MAX_NODE_WORDS);

pub struct Packets<const N: usize> {
    nodes: [Packet; N],
    used: usize,
    hud: usize,
}

impl<const N: usize> Packets<N> {
    pub const fn new() -> Self {
        const EMPTY: Glyph = Glyph {
            mode: 0,
            color: 0,
            xy: 0,
            uv: 0,
            wh: 0,
        };
        Self {
            nodes: [Packet {
                tag: 0,
                items: [EMPTY; GROUP],
            }; N],
            used: 0,
            hud: 0,
        }
    }

    pub fn clear(&mut self) {
        self.used = 0;
        self.hud = 0;
    }

    pub fn used(&self) -> usize {
        self.used
    }

    /// The storage from packet `first` on.
    pub fn tail(&mut self, first: usize) -> *mut u32 {
        (&raw mut self.nodes[first..]).cast()
    }

    pub fn full(&self) -> bool {
        self.used >= N * GROUP
    }

    #[inline(never)]
    pub fn next(&mut self) -> &mut Glyph {
        let i = self.used;
        let glyph = &mut self.nodes[i / GROUP].items[i % GROUP];
        self.used += 1;
        glyph
    }

    /// The coin and wallet share the font with the dialogue but belong
    /// below the map, fades and menu backdrops. Start panel glyphs in the
    /// next free packet so both parts have independent ordering-table tags.
    pub fn finish_hud(&mut self) {
        self.hud = self.used;
        self.used = self.used.next_multiple_of(GROUP);
    }

    /// Link only populated commands, never the alignment gap or stale
    /// commands after the final rectangle. OT insertion reverses the nodes.
    pub fn prepend(&mut self, hud: bool, mut link: impl FnMut(&mut Packet, u8)) {
        let (first, mut left) = if hud {
            (0, self.hud)
        } else {
            (self.hud.next_multiple_of(GROUP), self.used)
        };
        while left > first {
            let i = (left - 1) / GROUP;
            link(&mut self.nodes[i], ((left - i * GROUP) * WORDS) as u8);
            left = i * GROUP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallet_and_panel_keep_exact_counts_and_disjoint_tags_at_every_split() {
        let mut queue = Packets::<161>::new();
        for total in [480, 479, 480, 64, 22, 5, 4, 3, 2, 1, 0] {
            for wallet in 0..=total.min(22) {
                queue.clear();
                for i in 0..wallet {
                    queue.next().xy = i;
                }
                queue.finish_hud();
                for i in wallet..total {
                    assert!(!queue.full());
                    queue.next().xy = i;
                }
                let mut addresses = std::collections::HashSet::new();
                for (hud, expected) in [(false, wallet..total), (true, 0..wallet)] {
                    let mut drawn = Vec::new();
                    queue.prepend(hud, |packet, len| {
                        assert!(addresses.insert(packet as *mut Packet));
                        assert!(matches!(len, 5 | 10 | 15));
                        for glyph in packet.items[..len as usize / WORDS].iter().rev() {
                            drawn.push(glyph.xy);
                        }
                    });
                    assert!(drawn.into_iter().rev().eq(expected));
                }
            }
        }
    }


    #[test]
    fn every_panel_length_preserves_exact_word_order_and_skips_stale_commands() {
        let mut queue = Packets::<160>::new();
        // Decrease first, leaving the previous (longer) panel in storage.
        for n in (0..=480).rev() {
            queue.clear();
            let mut expected = Vec::new();
            for i in 0..n {
                let id = 5 * i + (n << 16);
                *queue.next() = Glyph {
                    mode: id,
                    color: id + 1,
                    xy: id + 2,
                    uv: id + 3,
                    wh: id + 4,
                };
                expected.extend(id..id + 5);
            }
            assert_eq!(queue.full(), n == 480);
            let mut chain = Vec::new();
            queue.prepend(false, |p, len| {
                assert!(matches!(len, 5 | 10 | 15));
                let mut payload = Vec::new();
                for g in &p.items[..len as usize / WORDS] {
                    payload.extend([g.mode, g.color, g.xy, g.uv, g.wh]);
                }
                chain.push(payload);
            });
            assert_eq!(chain.len(), (n as usize).div_ceil(GROUP));
            assert_eq!(chain.into_iter().rev().flatten().collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    #[should_panic]
    fn refuses_a_write_past_the_last_slot() {
        let mut queue = Packets::<1>::new();
        for _ in 0..=GROUP {
            queue.next();
        }
    }
}
