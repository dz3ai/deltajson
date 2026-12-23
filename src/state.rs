//! Internal streaming JSON state machine (str in, Events out).
//!
//! Consumed by `snapshot` (Task 6) and `Parser` (Task 7); dead until then.
#![allow(dead_code)]

use crate::events::Event;

/// Why the stream stopped being parsed normally.
///
/// `"multiple"` = second top-level value, `"syntax"` = structural error
/// (poisoned stream), `"depth"` = nesting depth cap hit (Task 4+).
type Reason = &'static str;

const MULTIPLE: Reason = "multiple";
const SYNTAX: Reason = "syntax";

#[derive(Debug, Clone, Copy)]
enum LitKind {
    Null,
    True,
    False,
}

impl LitKind {
    fn rest_init(self) -> &'static str {
        match self {
            LitKind::Null => "ull",
            LitKind::True => "rue",
            LitKind::False => "alse",
        }
    }

    fn event(self) -> Event {
        match self {
            LitKind::Null => Event::NullDone,
            LitKind::True => Event::BoolDone(true),
            LitKind::False => Event::BoolDone(false),
        }
    }
}

#[derive(Debug)]
enum Mode {
    /// Before the first value.
    Top,
    /// After the top-level value completed; only whitespace allowed.
    TopDone,
    /// Mid-literal; `rest` is the not-yet-matched remainder.
    Literal { kind: LitKind, rest: &'static str },
    /// Accumulating number text; emitted on terminator or flush.
    Number(String),
    /// Inside a string: `acc` = decoded so far, `pending` = chunk not yet
    /// emitted (flushed once per feed).
    StringVal { acc: String, pending: String },
    /// Just saw a backslash inside a string.
    Escape { acc: String, pending: String },
    /// Collecting 4 hex digits of a `\uXXXX` escape.
    UnicodeEscape {
        hex: String,
        acc: String,
        pending: String,
    },
    /// Structural error or second top value: consume silently forever.
    Poisoned,
}

/// Feeds `&str` slices (already valid UTF-8, see `Buffer`), emits `Event`s.
#[derive(Debug)]
pub(crate) struct Machine {
    mode: Mode,
    events: Vec<Event>,
    truncated: Option<Reason>,
    done: bool,
    #[allow(dead_code)] // enforced from Task 4 on
    max_depth: usize,
}

impl Machine {
    pub(crate) fn new(max_depth: usize) -> Self {
        Self {
            mode: Mode::Top,
            events: Vec::new(),
            truncated: None,
            done: false,
            max_depth,
        }
    }

    /// Take the events emitted since the last call.
    pub(crate) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// True once the top-level value completed cleanly.
    pub(crate) fn is_top_done(&self) -> bool {
        self.done
    }

    /// `Some(reason)` when the stream stopped parsing normally.
    pub(crate) fn truncated(&self) -> Option<&str> {
        self.truncated
    }

    /// Terminate any pending scalar at end-of-stream (called by finish).
    pub(crate) fn flush(&mut self) {
        if let Mode::Number(raw) = std::mem::replace(&mut self.mode, Mode::TopDone) {
            if valid_number_shape(&raw) {
                self.events.push(Event::NumberDone(raw));
                self.done = true;
            } else {
                self.poison(SYNTAX);
            }
        }
    }

    fn poison(&mut self, reason: Reason) {
        if self.truncated.is_none() {
            self.truncated = Some(reason);
        }
        self.mode = Mode::Poisoned;
    }

    pub(crate) fn feed_str(&mut self, s: &str) {
        let mut it = s.chars().peekable();
        while let Some(&c) = it.peek() {
            // Take the mode out so each arm owns its state outright; every
            // arm assigns the next mode before advancing. The placeholder
            // `Poisoned` left behind on `break` is exactly what we want.
            let mode = std::mem::replace(&mut self.mode, Mode::Poisoned);
            match mode {
                Mode::Poisoned => break,
                Mode::Top => match c {
                    ' ' | '\t' | '\n' | '\r' => {
                        it.next();
                        self.mode = Mode::Top;
                    }
                    'n' => {
                        it.next();
                        self.mode = Mode::Literal {
                            kind: LitKind::Null,
                            rest: LitKind::Null.rest_init(),
                        };
                    }
                    't' => {
                        it.next();
                        self.mode = Mode::Literal {
                            kind: LitKind::True,
                            rest: LitKind::True.rest_init(),
                        };
                    }
                    'f' => {
                        it.next();
                        self.mode = Mode::Literal {
                            kind: LitKind::False,
                            rest: LitKind::False.rest_init(),
                        };
                    }
                    '0'..='9' | '-' => {
                        it.next();
                        self.mode = Mode::Number(c.to_string());
                    }
                    '"' => {
                        it.next();
                        self.mode = Mode::StringVal {
                            acc: String::new(),
                            pending: String::new(),
                        };
                    }
                    // Containers arrive in Task 4; until then they are
                    // structural errors at the top level.
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
                Mode::TopDone => {
                    if matches!(c, ' ' | '\t' | '\n' | '\r') {
                        it.next();
                        self.mode = Mode::TopDone;
                    } else {
                        self.poison(MULTIPLE);
                    }
                }
                Mode::Literal { kind, rest } => {
                    if c == rest.chars().next().unwrap() {
                        it.next();
                        if rest.len() == 1 {
                            self.events.push(kind.event());
                            self.done = true;
                            self.mode = Mode::TopDone;
                        } else {
                            self.mode = Mode::Literal {
                                kind,
                                rest: &rest[1..],
                            };
                        }
                    } else {
                        self.poison(SYNTAX);
                    }
                }
                Mode::Number(mut raw) => {
                    if c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E') {
                        raw.push(c);
                        it.next();
                        self.mode = Mode::Number(raw);
                    } else {
                        // Terminator: validate and emit, then reprocess the
                        // same character in Top mode (do not advance).
                        if valid_number_shape(&raw) {
                            self.events.push(Event::NumberDone(raw));
                            self.done = true;
                            self.mode = Mode::Top;
                        } else {
                            self.poison(SYNTAX);
                        }
                    }
                }
                Mode::StringVal { acc, pending } => match c {
                    '"' => {
                        it.next();
                        if !pending.is_empty() {
                            self.events.push(Event::StringChunk(pending));
                        }
                        self.events.push(Event::StringDone(acc));
                        self.done = true;
                        self.mode = Mode::TopDone;
                    }
                    '\\' => {
                        it.next();
                        self.mode = Mode::Escape { acc, pending };
                    }
                    _ => {
                        let mut acc = acc;
                        let mut pending = pending;
                        acc.push(c);
                        pending.push(c);
                        it.next();
                        self.mode = Mode::StringVal { acc, pending };
                    }
                },
                Mode::Escape {
                    mut acc,
                    mut pending,
                } => {
                    it.next();
                    match c {
                        'n' => acc.push('\n'),
                        't' => acc.push('\t'),
                        'r' => acc.push('\r'),
                        'b' => acc.push('\u{8}'),
                        'f' => acc.push('\u{C}'),
                        '"' => acc.push('"'),
                        '\\' => acc.push('\\'),
                        '/' => acc.push('/'),
                        'u' => {
                            self.mode = Mode::UnicodeEscape {
                                hex: String::new(),
                                acc,
                                pending,
                            };
                            continue;
                        }
                        _ => {
                            self.poison(SYNTAX);
                            continue;
                        }
                    }
                    pending.push(acc.chars().last().expect("just pushed"));
                    self.mode = Mode::StringVal { acc, pending };
                }
                Mode::UnicodeEscape {
                    mut hex,
                    mut acc,
                    mut pending,
                } => {
                    if c.is_ascii_hexdigit() {
                        hex.push(c);
                        it.next();
                        if hex.len() == 4 {
                            let code = u32::from_str_radix(&hex, 16).expect("4 hex digits");
                            let ch = char::from_u32(code).unwrap_or('\u{FFFD}');
                            acc.push(ch);
                            pending.push(ch);
                            self.mode = Mode::StringVal { acc, pending };
                        } else {
                            self.mode = Mode::UnicodeEscape { hex, acc, pending };
                        }
                    } else {
                        self.poison(SYNTAX);
                    }
                }
            }
        }
        // Per-feed chunk granularity: one StringChunk per feed that saw
        // content, not one per character.
        if let Mode::StringVal { pending, .. } = &mut self.mode {
            if !pending.is_empty() {
                let chunk = Event::StringChunk(std::mem::take(pending));
                self.events.push(chunk);
            }
        }
    }
}

/// Structural JSON number grammar check (semantic Value-ization is the
/// snapshot layer's backstop).
fn valid_number_shape(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    // Integer part: 0 | [1-9][0-9]*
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
    i == b.len()
}

#[cfg(test)]
mod tests {
    use super::{Event, Machine};

    fn feed_all(m: &mut Machine, chunks: &[&str]) {
        for c in chunks {
            m.feed_str(c);
        }
    }

    #[test]
    fn null_splits_at_every_position() {
        for split in 0..=4 {
            let mut m = Machine::new(512);
            let (a, b) = ("null".split_at(split));
            feed_all(&mut m, &[a, b]);
            m.flush();
            assert_eq!(m.take_events(), vec![Event::NullDone], "split at {split}");
            assert!(m.is_top_done(), "split at {split}");
            assert_eq!(m.truncated(), None, "split at {split}");
        }
    }

    #[test]
    fn true_and_false_literals() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["tru", "e"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(true)]);

        let mut m = Machine::new(512);
        feed_all(&mut m, &["fal", "s", "e"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(false)]);
    }

    #[test]
    fn integer_number() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["123"]);
        assert!(
            m.take_events().is_empty(),
            "number must not be emitted before a terminator or flush"
        );
        m.flush();
        assert_eq!(m.take_events(), vec![Event::NumberDone("123".to_string())]);
        assert!(m.is_top_done());
    }

    #[test]
    fn number_across_chunks() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["12", "e", "-5"]);
        assert!(m.take_events().is_empty(), "nothing emitted mid-number");
        m.flush();
        assert_eq!(
            m.take_events(),
            vec![Event::NumberDone("12e-5".to_string())]
        );
    }

    #[test]
    fn number_continues_across_feeds() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["123"]);
        feed_all(&mut m, &["4"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::NumberDone("1234".to_string())]);
    }

    #[test]
    fn number_terminated_by_whitespace() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["123 "]);
        assert_eq!(m.take_events(), vec![Event::NumberDone("123".to_string())]);
        assert!(m.is_top_done());
    }

    #[test]
    fn plain_string_split_across_feeds() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["\"a", "b\""]);
        assert_eq!(
            m.take_events(),
            vec![
                Event::StringChunk("a".to_string()),
                Event::StringChunk("b".to_string()),
                Event::StringDone("ab".to_string()),
            ]
        );
        assert!(m.is_top_done());
    }

    #[test]
    fn escape_inside_string_decoded_in_chunk() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["\"a\\nb\""]);
        assert_eq!(
            m.take_events(),
            vec![
                Event::StringChunk("a\nb".to_string()),
                Event::StringDone("a\nb".to_string()),
            ]
        );
    }

    #[test]
    fn whitespace_only_is_incomplete_not_error() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["  \t\n"]);
        m.flush();
        assert!(m.take_events().is_empty());
        assert!(!m.is_top_done());
        assert_eq!(m.truncated(), None);
    }

    #[test]
    fn second_top_level_value_records_multiple() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["true"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(true)]);
        feed_all(&mut m, &["false"]);
        assert_eq!(m.truncated(), Some("multiple"));
    }

    #[test]
    fn garbage_after_top_level_records_multiple() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["true"]);
        m.flush();
        feed_all(&mut m, &[" "]);
        assert_eq!(m.truncated(), None, "whitespace after top is fine");
        feed_all(&mut m, &["x"]);
        assert_eq!(m.truncated(), Some("multiple"));
    }

    #[test]
    fn literal_mismatch_poisons_syntax() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &["nul", "x"]);
        m.flush();
        assert_eq!(m.truncated(), Some("syntax"));
        assert!(!m.is_top_done());
        assert!(m.take_events().is_empty(), "frozen state emits nothing new");
        // Feeding more after poison changes nothing.
        feed_all(&mut m, &["more garbage"]);
        assert_eq!(m.take_events().len(), 0);
    }
}

#[cfg(test)]
mod dbg {
    use super::Machine;
    #[test]
    fn dbg_chunks() {
        let mut m = Machine::new(512);
        m.feed_str("\"a");
        eprintln!("after feed1: {:?}", m.take_events());
        m.feed_str("b\"");
        eprintln!("after feed2: {:?}", m.take_events());
    }
}
