//! Three small stand-ins for core routines whose general forms cost the resident image about 2.9 KiB
//! (`str::split(char)` 1,124 B, `str::from_utf8` 1,004 B, `<[u16]>::contains` 744 B, measured on candidate c20's
//! link). Each gives the same answer as the routine it replaces on every input its callers have; the tests below
//! compare them with core's.

/// `s.split(sep as char)` for an ASCII `sep`.
pub fn split(s: &str, sep: u8) -> Split<'_> {
    Split { rest: Some(s), sep }
}
pub struct Split<'a> {
    rest: Option<&'a str>,
    sep: u8,
}
impl<'a> Iterator for Split<'a> {
    type Item = &'a str;
    #[inline(never)]
    fn next(&mut self) -> Option<&'a str> {
        let s = self.rest?;
        let mut i = 0;
        while i < s.len() {
            if s.as_bytes()[i] == self.sep {
                // SAFETY: an ASCII byte is never inside a UTF-8 sequence, so `i` and `i + 1` are both character
                // boundaries of `s`, and `i < s.len()`.
                let (head, tail) = unsafe { (s.get_unchecked(..i), s.get_unchecked(i + 1..)) };
                self.rest = Some(tail);
                return Some(head);
            }
            i += 1;
        }
        self.rest = None;
        Some(s)
    }
}

/// `core::str::from_utf8(bytes).ok()` for text built from ASCII bytes (digits, signs, literals): `None` when a
/// byte is not ASCII. It differs from core's only on well-formed multi-byte text, which no caller writes.
#[inline(never)]
pub fn text(bytes: &[u8]) -> Option<&str> {
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] >= 0x80 {
            return None;
        }
        i += 1;
    }
    // SAFETY: every byte is ASCII, which is UTF-8.
    Some(unsafe { core::str::from_utf8_unchecked(bytes) })
}

/// `s.contains(&v)`.
#[inline(never)]
pub fn has(s: &[u16], v: u16) -> bool {
    let mut i = 0;
    while i < s.len() {
        if s[i] == v {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[test]
    fn split_is_cores_split_on_an_ascii_separator() {
        for s in ["", "\n", "a", "a\n", "\na", "a\nb", "a\n\nb\n", "one two  three", " ", "é\nü", "\u{2014}\n\n\u{1f600} x"] {
            for sep in [b'\n', b' '] {
                let ours: Vec<&str> = split(s, sep).collect();
                let cores: Vec<&str> = s.split(sep as char).collect();
                assert_eq!(ours, cores, "{s:?} on {sep}");
            }
        }
    }

    #[test]
    fn text_is_cores_from_utf8_on_ascii_and_refuses_the_rest() {
        for len in 0..4usize {
            // Every byte string of up to three bytes over a set with ASCII, continuation and lead bytes.
            let set = [0u8, b'0', b'+', 0x7f, 0x80, 0xbf, 0xc2, 0xe2, 0xff];
            let mut at = [0usize; 3];
            loop {
                let bytes: Vec<u8> = at[..len].iter().map(|&i| set[i]).collect();
                let cores = core::str::from_utf8(&bytes).ok();
                if bytes.is_ascii() {
                    assert_eq!(text(&bytes), cores);
                } else {
                    assert_eq!(text(&bytes), None);
                }
                let mut k = 0;
                while k < len {
                    at[k] += 1;
                    if at[k] < set.len() {
                        break;
                    }
                    at[k] = 0;
                    k += 1;
                }
                if k == len {
                    break;
                }
            }
        }
    }

    #[test]
    fn has_is_cores_contains() {
        let s: Vec<u16> = (0..40u16).map(|i| i.wrapping_mul(7919) % 23).collect();
        for len in 0..=s.len() {
            for v in 0..25 {
                assert_eq!(has(&s[..len], v), s[..len].contains(&v), "{len} {v}");
            }
        }
    }
}
