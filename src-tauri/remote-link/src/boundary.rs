//! Tells whether output ends in the middle of a sequence or character. The
//! screen must not be taken then, or what follows would not make sense.
#[derive(Default, Clone, Copy, PartialEq)]
enum S { #[default] Clear, Esc, Csi, Text, TextEsc, Char(u8) }

#[derive(Default)]
pub struct Boundary(S);

impl Boundary {
    pub fn is_clear(&self) -> bool { self.0 == S::Clear }
    pub fn feed(&mut self, d: &[u8]) {
        for &b in d {
            self.0 = match (self.0, b) {
                (S::Text, 0x1b) => S::TextEsc,
                (S::Text, 0x07) => S::Clear,
                (S::Text, _) => S::Text,
                (S::TextEsc, b'\\') => S::Clear,
                (_, 0x1b) => S::Esc,
                (_, 0x18 | 0x1a) => S::Clear,
                (S::Esc | S::TextEsc, b'[') => S::Csi,
                (S::Esc | S::TextEsc, b']' | b'P' | b'X' | b'^' | b'_') => S::Text,
                (S::Esc | S::TextEsc, 0x20..=0x2f) => S::Esc,
                (S::Csi, 0x00..=0x3f) => S::Csi,
                (S::Char(n), 0x80..=0xbf) if n > 1 => S::Char(n - 1),
                (S::Clear | S::Char(_), 0xc2..=0xdf) => S::Char(1),
                (S::Clear | S::Char(_), 0xe0..=0xef) => S::Char(2),
                (S::Clear | S::Char(_), 0xf0..=0xf4) => S::Char(3),
                _ => S::Clear,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tells_whether_something_is_unfinished() {
        for (d, clear) in [
            (&b"abc"[..], true), (b"\x1b", false), (b"\x1b[3", false), (b"\x1b[31m", true), (b"\x1b(", false), (b"\x1b(B", true),
            (b"\x1b]0;a", false), (b"\x1b]0;a\x07", true), (b"\x1b]0;a\x1b", false), (b"\x1b]0;a\x1b\\", true), (b"\x1b7", true),
            ("あ".as_bytes(), true), (&"あ".as_bytes()[..1], false), (&"あ".as_bytes()[..2], false), (&"🙂".as_bytes()[..3], false), ("🙂".as_bytes(), true),
        ] {
            let mut b = Boundary::default();
            b.feed(d);
            assert_eq!(b.is_clear(), clear, "{d:?}");
        }
    }
}
