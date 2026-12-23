//! Property tests: the library must agree with serde_json on any chunk
//! split of any valid JSON document, and mid-stream snapshots must equal
//! an independent batch "close-the-prefix" oracle.
//!
//! Split points are chosen at char boundaries; byte-interior UTF-8 splits
//! are covered by `Buffer` unit tests and the fuzz target.
//!
//! `PROPTEST_CASES` env var overrides the case count (release check runs
//! 1_000_000).

use proptest::prelude::*;
use serde_json::Value;

fn cases() -> proptest::test_runner::Config {
    let n = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1024);
    proptest::test_runner::Config {
        cases: n,
        ..proptest::test_runner::Config::default()
    }
}

// ---------------------------------------------------------------- docs

fn leaf() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|i| Value::Number(i.into())),
        // Finite floats only; NaN/Inf have no JSON representation.
        (-1e9..1e9f64)
            .prop_filter("finite only", |f| f.is_finite())
            .prop_map(|f| serde_json::Number::from_f64(f)
                .map(Value::Number)
                .unwrap_or(Value::Null)),
        any::<String>().prop_map(Value::String),
    ]
}

fn arb_value() -> impl Strategy<Value = Value> {
    leaf().prop_recursive(3, 64, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            proptest::collection::vec((any::<String>(), inner), 0..4)
                .prop_map(|pairs| pairs
                    .into_iter()
                    .collect::<serde_json::Map<String, Value>>())
                .prop_map(Value::Object),
        ]
    })
}

/// Map a fraction of the doc length to the next char boundary.
fn char_boundary(doc: &str, target: usize) -> usize {
    let mut t = target.min(doc.len());
    while t < doc.len() && !doc.is_char_boundary(t) {
        t += 1;
    }
    t
}

/// Deterministic split points derived from fractions (proptest varies the
/// fractions); snapped to char boundaries.
fn splits(doc: &str, fracs: &[f64]) -> Vec<usize> {
    let mut points: Vec<usize> = fracs
        .iter()
        .map(|f| char_boundary(doc, (*f * doc.len() as f64) as usize))
        .filter(|p| *p > 0 && *p < doc.len())
        .collect();
    points.sort_unstable();
    points.dedup();
    points
}

fn feed_by_splits(p: &mut deltajson::Parser, doc: &str, points: &[usize]) {
    let bytes = doc.as_bytes();
    let mut start = 0usize;
    for &pt in points {
        p.feed(&bytes[start..pt]);
        start = pt;
    }
    p.feed(&bytes[start..]);
}

proptest! {
    #![proptest_config(predicate_config())]

    #[test]
    fn finish_equals_serde_on_any_split(
        doc in arb_value().prop_map(|v| v.to_string()),
        fracs in proptest::collection::vec(0.0..1.0f64, 1..6),
    ) {
        let expected: Value = serde_json::from_str(&doc).unwrap();
        let mut p = deltajson::Parser::new();
        let points = splits(&doc, &fracs);
        feed_by_splits(&mut p, &doc, &points);
        prop_assert_eq!(p.finish().unwrap(), expected);
    }
}

fn predicate_config() -> proptest::test_runner::Config {
    cases()
}

// ------------------------------------------------------------- oracle

/// Independent batch implementation of the snapshot rules: parse complete
/// content, auto-close open containers, drop EOF-pending scalars and their
/// pending pairs. Deliberately a different code path from the library.
mod oracle {
    use serde_json::{Map, Value};

    fn valid_number(s: &str) -> bool {
        let b = s.as_bytes();
        let (mut i, n) = (0usize, b.len());
        if i < n && b[i] == b'-' {
            i += 1;
        }
        match b.get(i) {
            Some(b'0') => i += 1,
            Some(d) if d.is_ascii_digit() => {
                while b.get(i).is_some_and(|d| d.is_ascii_digit()) {
                    i += 1;
                }
            }
            _ => return false,
        }
        if b.get(i) == Some(&b'.') {
            i += 1;
            if !b.get(i).is_some_and(|d| d.is_ascii_digit()) {
                return false;
            }
            while b.get(i).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
            }
        }
        if matches!(b.get(i), Some(b'e') | Some(b'E')) {
            i += 1;
            if matches!(b.get(i), Some(b'+') | Some(b'-')) {
                i += 1;
            }
            if !b.get(i).is_some_and(|d| d.is_ascii_digit()) {
                return false;
            }
            while b.get(i).is_some_and(|d| d.is_ascii_digit()) {
                i += 1;
            }
        }
        i == n
    }

    /// An open object frame with its own key state (no shared variables —
    /// that was the bug in the first oracle draft).
    #[derive(Debug)]
    struct ObjFrame {
        map: Map<String, Value>,
        held_key: Option<String>,
    }

    /// Snapshot semantics for a full prefix: parse complete content,
    /// auto-close containers, drop EOF-pending scalars and their pending
    /// pairs, freeze on structural errors.
    pub fn close(prefix: &str) -> Value {
        let chars: Vec<char> = prefix.chars().collect();
        let n = chars.len();
        let mut i = 0usize;
        let mut stack: Vec<Slot> = Vec::new();
        let mut poisoned = false;

        enum Slot {
            Arr(Vec<Value>),
            Obj(ObjFrame),
        }

        // Attach a completed value into the innermost frame.
        macro_rules! attach {
            ($v:expr) => {{
                let v: Value = $v;
                match stack.last_mut() {
                    None => {}
                    Some(Slot::Arr(items)) => items.push(v),
                    Some(Slot::Obj(frame)) => match frame.held_key.take() {
                        Some(k) => {
                            frame.map.insert(k, v);
                        }
                        None => {
                            poisoned = true; // value where a key belongs
                        }
                    },
                }
            }};
        }

        while i < n && !poisoned {
            let c = chars[i];
            match c {
                c if c == ' ' || c == '\t' || c == '\n' || c == '\r' => {
                    i += 1;
                    continue;
                }
                '"' => {
                    // Scan a full string; if it never closes, the pending
                    // key/pair it belongs to is dropped entirely.
                    let Some(s) = scan_string(&chars, &mut i) else {
                        break;
                    };
                    match stack.last_mut() {
                        Some(Slot::Obj(frame)) if frame.held_key.is_none() => {
                            frame.held_key = Some(s); // it's a key
                        }
                        _ => attach!(Value::String(s)),
                    }
                    continue;
                }
                '{' => {
                    stack.push(Slot::Obj(ObjFrame {
                        map: Map::new(),
                        held_key: None,
                    }));
                    i += 1;
                    continue;
                }
                '[' => {
                    stack.push(Slot::Arr(Vec::new()));
                    i += 1;
                    continue;
                }
                '}' => {
                    if matches!(stack.last(), Some(Slot::Obj(_))) {
                        let slot = stack.pop().unwrap();
                        if let Slot::Obj(frame) = slot {
                            // A held key without value at close: dropped.
                            attach!(Value::Object(frame.map));
                        }
                        i += 1;
                        continue;
                    }
                    poisoned = true;
                }
                ']' => {
                    if matches!(stack.last(), Some(Slot::Arr(_))) {
                        let slot = stack.pop().unwrap();
                        if let Slot::Arr(items) = slot {
                            attach!(Value::Array(items));
                        }
                        i += 1;
                        continue;
                    }
                    poisoned = true;
                }
                ':' => {
                    match stack.last_mut() {
                        Some(Slot::Obj(frame)) if frame.held_key.is_some() => i += 1,
                        _ => poisoned = true,
                    }
                    continue;
                }
                ',' => {
                    i += 1;
                    continue;
                }
                '0'..='9' | '-' => {
                    let start = i;
                    while i < n
                        && (chars[i].is_ascii_digit()
                            || matches!(chars[i], '+' | '-' | '.' | 'e' | 'E'))
                    {
                        i += 1;
                    }
                    let raw: String = chars[start..i].iter().collect();
                    // Terminated (or EOF with valid shape and more doc left)?
                    // A number reaching EOF inside the prefix is PENDING —
                    // the real doc continues it — so it is dropped.
                    if i < n {
                        if valid_number(&raw) {
                            if let Some(v) = serde_json::from_str::<serde_json::Number>(&raw)
                                .ok()
                                .map(Value::Number)
                            {
                                attach!(v);
                            } else {
                                poisoned = true;
                            }
                        } else {
                            poisoned = true;
                        }
                    } else {
                        break; // pending at EOF → dropped, stop scanning
                    }
                    continue;
                }
                't' | 'f' | 'n' => {
                    let lit = match c {
                        't' => "true",
                        'f' => "false",
                        _ => "null",
                    };
                    let avail = n - i;
                    if avail >= lit.len()
                        && chars[i..i + lit.len()].iter().collect::<String>() == lit
                    {
                        let v = match c {
                            't' => Value::Bool(true),
                            'f' => Value::Bool(false),
                            _ => Value::Null,
                        };
                        attach!(v);
                        i += lit.len();
                    } else {
                        break; // partial literal at EOF → dropped
                    }
                    continue;
                }
                _ => {
                    poisoned = true; // garbage between values → freeze
                }
            }
        }

        // Close whatever remained open, innermost first. Held keys and
        // EOF-pending pairs are dropped (Obj) / child containers attach as
        // the last item (Arr) — same fold as the library's snapshot.
        let mut inner: Option<Value> = None;
        while let Some(slot) = stack.pop() {
            let closed = match slot {
                Slot::Obj(mut frame) => {
                    if let (Some(k), Some(v)) = (frame.held_key.take(), inner.take()) {
                        frame.map.insert(k, v);
                    }
                    Value::Object(frame.map)
                }
                Slot::Arr(mut items) => {
                    if let Some(v) = inner.take() {
                        items.push(v);
                    }
                    Value::Array(items)
                }
            };
            inner = Some(closed);
        }
        inner.unwrap_or(Value::Null)
    }

    /// Scan a `"`-delimited string starting at `chars[*i] == '"'`; advance
    /// `*i` past the closing quote. `None` when the string never closes
    /// (EOF) — the caller drops the whole pending construct.
    fn scan_string(chars: &[char], i: &mut usize) -> Option<String> {
        let n = chars.len();
        let mut acc = String::new();
        *i += 1; // opening quote
        while *i < n {
            let c = chars[*i];
            match c {
                '"' => {
                    *i += 1;
                    return Some(acc);
                }
                '\\' => {
                    *i += 1;
                    if *i >= n {
                        return None;
                    }
                    match chars[*i] {
                        'n' => acc.push('\n'),
                        't' => acc.push('\t'),
                        'r' => acc.push('\r'),
                        'b' => acc.push('\u{8}'),
                        'f' => acc.push('\u{C}'),
                        '"' => acc.push('"'),
                        '\\' => acc.push('\\'),
                        '/' => acc.push('/'),
                        'u' => {
                            let mut hex = String::new();
                            while *i + 1 < n && hex.len() < 4 {
                                *i += 1;
                                if chars[*i].is_ascii_hexdigit() {
                                    hex.push(chars[*i]);
                                } else {
                                    return None; // invalid \uXXXX
                                }
                            }
                            if hex.len() < 4 {
                                return None; // EOF inside escape
                            }
                            *i += 1;
                            let code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                            // WHATWG pairing, same as the library.
                            match code {
                                0xD800..=0xDBFF => {
                                    // hold: needs a following \uDC00..DFFF
                                    if *i + 1 < n
                                        && chars[*i + 1] == '\\'
                                        && *i + 2 < n
                                        && chars[*i + 2] == 'u'
                                    {
                                        *i += 2;
                                        let mut lo = String::new();
                                        while *i < n && lo.len() < 4 {
                                            if chars[*i].is_ascii_hexdigit() {
                                                lo.push(chars[*i]);
                                                *i += 1;
                                            } else {
                                                return None;
                                            }
                                        }
                                        if lo.len() < 4 {
                                            return None;
                                        }
                                        let low = u32::from_str_radix(&lo, 16).unwrap_or(0xFFFD);
                                        if (0xDC00..=0xDFFF).contains(&low) {
                                            let combined = 0x10000
                                                + ((u32::from(code) - 0xD800) << 10)
                                                + (low - 0xDC00);
                                            acc.push(char::from_u32(combined).expect("valid pair"));
                                        } else {
                                            acc.push('\u{FFFD}');
                                            let ch = char::from_u32(low).unwrap_or('\u{FFFD}');
                                            acc.push(ch);
                                        }
                                    } else {
                                        acc.push('\u{FFFD}');
                                    }
                                }
                                0xDC00..=0xDFFF => acc.push('\u{FFFD}'),
                                _ => acc.push(char::from_u32(code).unwrap_or('\u{FFFD}')),
                            }
                        }
                        _ => return None,
                    }
                    *i += 1;
                }
                _ if (c as u32) < 0x20 => return None, // raw control char
                _ => {
                    acc.push(c);
                    *i += 1;
                }
            }
        }
        None
    }
}

proptest! {
    #![proptest_config(predicate_config())]

    #[test]
    fn snapshot_matches_close_prefix_oracle(
        doc in arb_value().prop_map(|v| v.to_string()),
        fracs in proptest::collection::vec(0.0..1.0f64, 1..8),
    ) {
        // Every char-boundary prefix of a valid doc must snapshot identically
        // to the independent oracle.
        let n = doc.len();
        let mut pts: Vec<usize> = fracs
            .iter()
            .map(|f| char_boundary(&doc, (*f * n as f64) as usize))
            .filter(|p| *p > 0)
            .collect();
        pts.sort_unstable();
        pts.dedup();
        for pt in pts {
            let prefix = &doc[..pt];
            let mut p = deltajson::Parser::new();
            p.feed(prefix.as_bytes());
            let got = p.snapshot();
            let want = oracle::close(prefix);
            prop_assert_eq!(got, want, "prefix mismatch in doc at some point");
        }
    }
}
