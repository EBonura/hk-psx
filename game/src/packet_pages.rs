//! Which physical packet pages the CPU may write, which wait to be handed to
//! the GPU's channel, and which the channel may still read.
//!
//! Pages rotate. Packets go on the page being built from its top word down.
//! The oldest waiting page may already be handed over down to `kicked_at`.
//! One chunk walks at a time, so the pages of the last handover (`walked` of
//! them, just before the waiting ones) are free again when the channel idles.

/// A power of two, so an index is a mask and not a bounds check.
pub const MOST: usize = 8;
pub struct Pages {
    /// Pages in rotation, at most `MOST`.
    pages: usize,
    /// The page being built.
    page: usize,
    /// Pages with words not handed over yet, the one being built included.
    waiting: usize,
    walked: usize,
    kicked_at: usize,
    /// The word each full page stopped at.
    low: [u16; MOST],
}

impl Pages {
    pub const fn new(pages: usize, top: usize) -> Self {
        Self { pages, page: 0, waiting: 1, walked: 0, kicked_at: top, low: [0; MOST] }
    }
    /// Start again on the first page, with the channel idle.
    pub fn restart(&mut self, pages: usize, top: usize) {
        self.pages = pages;
        self.page = 0;
        self.waiting = 1;
        self.walked = 0;
        self.kicked_at = top;
    }
    pub fn count(&self) -> usize {
        self.pages
    }
    /// Whether words down to `built` on the current page are still to be handed over.
    #[inline(always)]
    pub fn unkicked(&self, built: usize) -> bool {
        self.waiting != 1 || self.kicked_at != built
    }
    /// The current page is full down to `built`: the next page, or `None`
    /// while the channel may read every other one (hand over a chunk first).
    pub fn advance(&mut self, built: usize, top: usize) -> Option<usize> {
        self.low[self.page % MOST] = built as u16;
        if !self.unkicked(built) {
            // Handed over to its last word: only the walk still holds it.
            self.walked += 1;
            self.waiting = 0;
            self.kicked_at = top;
        }
        if self.waiting + self.walked >= self.pages {
            return None;
        }
        self.page = if self.page + 1 == self.pages { 0 } else { self.page + 1 };
        self.waiting += 1;
        Some(self.page)
    }
    /// The oldest waiting pages for one chunk, with the channel idle: at most
    /// half the rotation, so the pages after them are not all behind one walk.
    pub fn chunk(&self) -> usize {
        self.waiting.min(self.pages / 2)
    }
    pub fn waiting(&self) -> usize {
        self.waiting
    }
    /// Hand over the oldest `count` waiting pages: `link(page, low, high)`
    /// for each, newest first (a list insertion prepends).
    #[inline(always)]
    pub fn hand_over(&mut self, count: usize, built: usize, top: usize, mut link: impl FnMut(usize, usize, usize)) {
        self.low[self.page % MOST] = built as u16;
        let mut at = self.page + self.pages - (self.waiting - count);
        for i in (0..count).rev() {
            if at >= self.pages {
                at -= self.pages;
            }
            link(at, self.low[at % MOST] as usize, if i == 0 { self.kicked_at } else { top });
            at += self.pages - 1;
        }
        if count == self.waiting {
            // The page being built goes on below what was handed over.
            (self.walked, self.waiting, self.kicked_at) = (count - 1, 1, built);
        } else {
            (self.walked, self.waiting, self.kicked_at) = (count, self.waiting - count, top);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOP: usize = 24;

    /// A frame of packets of random lengths against a channel that ends its
    /// walk at random times: every word is read once, in drawing order, as it
    /// was written, and no page is written while the channel may read it.
    #[test]
    fn every_packet_is_read_once_in_order_and_never_overwritten_early() {
        let mut seed = 1u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) % n
        };
        for round in 0..4000 {
            let pages = [3, 7][round % 2];
            let mut q = Pages::new(pages, TOP);
            let mut memory = [[0u32; TOP]; 7];
            // The chunk being walked: (page, low, high) oldest first.
            let mut walk: Vec<(usize, usize, usize)> = Vec::new();
            let (mut read, mut wrote) = (Vec::new(), Vec::new());
            let (mut page, mut next, mut id) = (0, TOP, 1u32);
            let speed = 1 + random(12);
            let finish = |walk: &mut Vec<(usize, usize, usize)>, memory: &[[u32; TOP]; 7], read: &mut Vec<u32>| {
                for (p, low, high) in walk.drain(..) {
                    read.extend(memory[p][low..high].iter().rev());
                }
            };
            for _ in 0..random(90) {
                if random(speed) == 0 {
                    finish(&mut walk, &memory, &mut read);
                }
                if random(3) == 0 && walk.is_empty() && q.unkicked(next) {
                    q.hand_over(q.chunk(), next, TOP, |p, l, h| walk.insert(0, (p, l, h)));
                }
                let words = 1 + random(TOP as u32) as usize;
                if next < words {
                    page = loop {
                        if let Some(p) = q.advance(next, TOP) {
                            break p;
                        }
                        finish(&mut walk, &memory, &mut read);
                        q.hand_over(q.chunk(), next, TOP, |p, l, h| walk.insert(0, (p, l, h)));
                        assert!(walk.iter().any(|w| w.1 < w.2), "an empty chunk");
                    };
                    next = TOP;
                }
                for _ in 0..words {
                    next -= 1;
                    assert!(!walk.iter().any(|&(p, l, h)| p == page && (l..h).contains(&next)));
                    assert!(next < TOP);
                    memory[page][next] = id;
                    wrote.push(id);
                    id += 1;
                }
            }
            finish(&mut walk, &memory, &mut read);
            q.hand_over(q.waiting(), next, TOP, |p, l, h| walk.insert(0, (p, l, h)));
            finish(&mut walk, &memory, &mut read);
            assert_eq!(read, wrote, "round {round}");
        }
    }
}
