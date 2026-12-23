//! Byte buffer with incremental UTF-8 validation.

/// Accumulates raw bytes and releases them as valid UTF-8 text.
///
/// Chunk boundaries may split multi-byte characters: incomplete trailing
/// sequences stay buffered until their continuation arrives. Bytes that can
/// never become valid UTF-8 are replaced with `U+FFFD` and consumed —
/// feeding never fails and never panics.
#[derive(Default)]
// Wired into Machine in the next task; dead until then.
#[allow(dead_code)]
pub(crate) struct Buffer {
    bytes: Vec<u8>,
}

// Wired into Machine in the next task; dead until then.
#[allow(dead_code)]
impl Buffer {
    pub(crate) fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// True when no bytes are buffered (every fed byte has been released).
    pub(crate) fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Release every complete character as a `String`; keep any incomplete
    /// trailing sequence buffered. Invalid byte sequences become one
    /// `U+FFFD` each and are consumed.
    pub(crate) fn take(&mut self) -> String {
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.bytes) {
                Ok(s) => {
                    out.push_str(s);
                    self.bytes.clear();
                    return out;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid > 0 {
                        // `from_utf8` proved this prefix is valid UTF-8;
                        // the checked conversion cannot fail.
                        let s = std::str::from_utf8(&self.bytes[..valid])
                            .expect("prefix validated by from_utf8");
                        out.push_str(s);
                        self.bytes.drain(..valid);
                    }
                    match e.error_len() {
                        // Maximal invalid subsequence: one replacement char.
                        Some(bad_len) => {
                            out.push('\u{FFFD}');
                            self.bytes.drain(..bad_len);
                        }
                        // Incomplete trailing sequence: keep buffering.
                        None => return out,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Buffer;

    #[test]
    fn ascii_passthrough() {
        let mut b = Buffer::new();
        b.push(b"hello world");
        assert_eq!(b.take(), "hello world");
        assert!(b.is_empty());
    }

    #[test]
    fn two_byte_char_split_midway() {
        let mut b = Buffer::new();
        b.push(&b"caf"[..]);
        assert_eq!(b.take(), "caf");
        b.push(&[0xC3]); // first byte of U+00E9
        assert_eq!(b.take(), "");
        b.push(&[0xA9]);
        assert_eq!(b.take(), "é");
        assert!(b.is_empty());
    }

    #[test]
    fn three_byte_char_split_everywhere() {
        let bytes = "中".as_bytes(); // E4 B8 AD
        for split in 1..3 {
            let mut b = Buffer::new();
            b.push(&bytes[..split]);
            assert_eq!(b.take(), "", "split at {split}: nothing complete yet");
            b.push(&bytes[split..]);
            assert_eq!(b.take(), "中", "split at {split}");
            assert!(b.is_empty(), "split at {split}");
        }
    }

    #[test]
    fn four_byte_char_split_midway() {
        let bytes = "😀".as_bytes(); // F0 9F 98 80
        let mut b = Buffer::new();
        b.push(&bytes[..2]);
        assert_eq!(b.take(), "");
        b.push(&bytes[2..]);
        assert_eq!(b.take(), "😀");
        assert!(b.is_empty());
    }

    #[test]
    fn invalid_byte_replaced_with_replacement_char() {
        let mut b = Buffer::new();
        b.push(&[0xFF]);
        let out = b.take();
        assert_eq!(out, "\u{FFFD}");
        assert!(b.is_empty(), "invalid byte is consumed, not buffered");
    }

    #[test]
    fn invalid_byte_among_valid_text() {
        let mut b = Buffer::new();
        b.push(b"a\xFF".to_vec().as_slice());
        b.push(b"b");
        assert_eq!(b.take(), "a\u{FFFD}b");
        assert!(b.is_empty());
    }

    #[test]
    fn dangling_lead_byte_completes_on_next_push() {
        let mut b = Buffer::new();
        b.push(&[0xC3]);
        assert_eq!(b.take(), "");
        b.push(&[0xA9]);
        assert_eq!(b.take(), "é");
    }

    #[test]
    fn mixed_stream_with_invalid_sequences() {
        // 0xE0 requires a continuation in A0..BF; 0x80 is outside that range,
        // so per Unicode maximal-subpart rules (WHATWG decoder semantics,
        // same granularity as std's Utf8Error::error_len) E0 and 80 are two
        // separate invalid subsequences → two U+FFFD.
        let mut b = Buffer::new();
        b.push(&[b'x', 0xE0, 0x80, b'y']);
        assert_eq!(b.take(), "x\u{FFFD}\u{FFFD}y");
        assert!(b.is_empty());
    }
}
