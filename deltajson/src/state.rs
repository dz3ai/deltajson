//! Internal streaming JSON state machine (str in, Events out).
//!
use crate::events::Event;
use serde_json::Value;

/// Why the stream stopped being parsed normally.
///
/// `"multiple"` = second top-level value, `"syntax"` = structural error
/// (poisoned stream), `"depth"` = nesting depth cap hit.
type Reason = &'static str;

const MULTIPLE: Reason = "multiple";
const SYNTAX: Reason = "syntax";
const DEPTH: Reason = "depth";
const TRAILING: Reason = "trailing";

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    fn value(self) -> Value {
        match self {
            LitKind::Null => Value::Null,
            LitKind::True => Value::Bool(true),
            LitKind::False => Value::Bool(false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// String is a JSON value (or array element / object value).
    Value,
    /// String is an object key.
    Key,
}

/// An open container on the nesting stack, accumulating content for
/// snapshot reconstruction.
#[derive(Debug)]
pub(crate) enum Frame {
    Obj {
        pairs: Vec<(String, Value)>,
        open_key: Option<String>,
    },
    Arr {
        items: Vec<Value>,
    },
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
    /// Inside a string (value or key role). `hi` holds an unpaired high
    /// surrogate waiting for its low half.
    Str {
        acc: String,
        pending: String,
        role: Role,
        hi: Option<u16>,
    },
    /// Just saw a backslash inside a string.
    Esc {
        acc: String,
        pending: String,
        role: Role,
        hi: Option<u16>,
    },
    /// Collecting 4 hex digits of a `\uXXXX` escape.
    Uni {
        hex: String,
        acc: String,
        pending: String,
        role: Role,
        hi: Option<u16>,
    },
    /// In an object: expecting a key string or the closing `}`.
    ExpectKey { allow_close: bool },
    /// After `[` or `,` in an array: a value or (only if `allow_close`,
    /// i.e. no comma was just seen) the closing `]`.
    ExpectValue { allow_close: bool },
    /// In an object after a key: expecting `:`.
    ExpectColon,
    /// Inside a container after a completed item: expecting `,` or the
    /// closer (`obj` selects which closer is legal).
    AfterItem { obj: bool },
    /// Structural error / second top value / depth skip: consume silently.
    Poisoned,
}

/// Feeds `&str` slices (already valid UTF-8, see `Buffer`), emits `Event`s.
#[derive(Debug)]
pub(crate) struct Machine {
    mode: Mode,
    stack: Vec<Frame>,
    truncated: Option<Reason>,
    done: bool,
    max_depth: usize,
    /// Completed top-level value (kept for snapshot after done).
    top: Option<Value>,
    /// Current event batch (cleared by each `Parser::feed`).
    events: Vec<Event>,
}

impl Machine {
    pub(crate) fn new(max_depth: usize) -> Self {
        Self {
            mode: Mode::Top,
            stack: Vec::new(),
            truncated: None,
            done: false,
            max_depth,
            top: None,
            events: Vec::new(),
        }
    }

    /// Append to the current batch. Batches are cleared by each
    /// `Parser::feed` — memory stays flat by construction.
    fn emit(&mut self, e: Event) {
        self.events.push(e);
    }

    /// Take the events emitted since the last call (test-only; the public
    /// path is `Parser::drain_events`).
    #[cfg(test)]
    pub(crate) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Borrow-drain the event stream: iterating yields each event once and
    /// removes it, so memory stays flat between drains.
    pub(crate) fn drain_events(&mut self) -> std::vec::Drain<'_, Event> {
        self.events.drain(..)
    }

    /// Borrowed view of the current batch (see `Parser::event_refs`).
    pub(crate) fn event_refs(&self) -> crate::events::EventRefs<'_> {
        crate::events::EventRefs::new(self.events.iter())
    }

    /// Discard the current event batch (called at the top of
    /// `Parser::feed`: events belong to the most recent feed).
    pub(crate) fn clear_events(&mut self) {
        self.events.clear();
    }

    /// True once the top-level value completed cleanly.
    pub(crate) fn is_top_done(&self) -> bool {
        self.done
    }

    /// `Some(reason)` when the stream stopped parsing normally. The reason
    /// is a compile-time constant, so the reference truly is `'static`.
    pub(crate) fn truncated(&self) -> Option<&'static str> {
        self.truncated
    }

    /// Open containers, innermost last (for snapshot reconstruction).
    pub(crate) fn snapshot_frames(&self) -> &[Frame] {
        &self.stack
    }

    /// Dot-path of a *keyless* scalar still mid-parse, if any (top-level
    /// `"$"` or array element `"$[i]"`). Scalars owned by an object key are
    /// excluded — they are reported as dropped pairs by the diagnostics
    /// fold instead (spec Q1 ruling).
    pub(crate) fn pending_scalar_path(&self) -> Option<String> {
        let pending = matches!(
            self.mode,
            Mode::Number(_)
                | Mode::Literal { .. }
                | Mode::Str {
                    role: Role::Value,
                    ..
                }
                | Mode::Esc {
                    role: Role::Value,
                    ..
                }
                | Mode::Uni {
                    role: Role::Value,
                    ..
                }
        );
        if !pending {
            return None;
        }
        // A key directly owns any pending scalar: its pair will be dropped,
        // so it is excluded from pending (innermost frame decides).
        if let Some(Frame::Obj {
            open_key: Some(_), ..
        }) = self.stack.last()
        {
            return None;
        }
        let mut path = String::from("$");
        for f in &self.stack {
            match f {
                Frame::Arr { items } => path += &format!("[{}]", items.len()),
                Frame::Obj {
                    open_key: Some(k), ..
                } => path += &format!(".{k}"),
                Frame::Obj { .. } => {}
            }
        }
        Some(path)
    }

    /// The completed top-level value, if the stream finished cleanly.
    pub(crate) fn top_value(&self) -> Option<&Value> {
        self.top.as_ref()
    }

    /// Terminate any pending scalar at end-of-stream (called by finish).
    pub(crate) fn flush(&mut self) {
        if !matches!(self.mode, Mode::Number(_)) {
            return;
        }
        let Mode::Number(raw) = std::mem::replace(&mut self.mode, Mode::Poisoned) else {
            unreachable!("guarded above")
        };
        if !valid_number_shape(&raw) {
            // The stream simply ended mid-number (e.g. "1." at EOF): that
            // is truncation, reported by finish as UnexpectedEnd — same as
            // an unclosed string or a partial literal. (A number broken by
            // a real terminator inside feed_str stays a syntax error.)
            return;
        }
        match Value::from_str_checked(&raw) {
            Some(v) => {
                self.emit(Event::NumberDone(raw));
                self.attach(v);
            }
            None => self.poison(SYNTAX),
        }
    }

    fn poison(&mut self, reason: Reason) {
        if self.truncated.is_none() {
            self.truncated = Some(reason);
            // The transition event: exactly once, nothing follows it.
            self.emit(Event::Truncated(reason.to_string()));
        }
        self.mode = Mode::Poisoned;
    }

    /// Route a completed value into the innermost open container (or mark
    /// the stream done at the top level) and enter the follow-up mode.
    fn attach(&mut self, v: Value) {
        match self.stack.last_mut() {
            None => {
                self.top = Some(v);
                self.done = true;
                self.mode = Mode::TopDone;
            }
            Some(Frame::Arr { items }) => {
                items.push(v);
                self.mode = Mode::AfterItem { obj: false };
            }
            Some(Frame::Obj { pairs, open_key }) => match open_key.take() {
                Some(key) => {
                    pairs.push((key, v));
                    self.mode = Mode::AfterItem { obj: true };
                }
                // A bare value inside an object (no key): structural error.
                None => self.poison(SYNTAX),
            },
        }
    }

    /// Open a container, enforcing the depth cap. Depth overflow poisons
    /// the stream with reason `"depth"` (everything after is consumed and
    /// discarded) and emits one `Truncated("depth")` event.
    fn open(&mut self, obj: bool) {
        if self.stack.len() >= self.max_depth {
            self.poison(DEPTH); // emits Truncated("depth") exactly once
            return;
        }
        self.stack.push(if obj {
            Frame::Obj {
                pairs: Vec::new(),
                open_key: None,
            }
        } else {
            Frame::Arr { items: Vec::new() }
        });
        self.emit(if obj {
            Event::ObjectStart
        } else {
            Event::ArrayStart
        });
        self.mode = if obj {
            Mode::ExpectKey { allow_close: true }
        } else {
            Mode::ExpectValue { allow_close: true }
        };
    }

    /// Close the innermost container and attach it as a value.
    fn close(&mut self) {
        let frame = self.stack.pop().expect("close only with open frame");
        match frame {
            Frame::Obj { pairs, .. } => {
                self.emit(Event::ObjectEnd);
                let mut map = serde_json::Map::new();
                for (k, v) in pairs {
                    map.insert(k, v);
                }
                self.attach(Value::Object(map));
            }
            Frame::Arr { items } => {
                self.emit(Event::ArrayEnd);
                self.attach(Value::Array(items));
            }
        }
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
                    c if is_ws(c) => {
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
                        self.mode = Mode::Str {
                            acc: String::new(),
                            pending: String::new(),
                            role: Role::Value,
                            hi: None,
                        };
                    }
                    '{' => {
                        it.next();
                        self.open(true);
                    }
                    '[' => {
                        it.next();
                        self.open(false);
                    }
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
                Mode::TopDone => {
                    if is_ws(c) {
                        it.next();
                        self.mode = Mode::TopDone;
                    } else if matches!(c, 'n' | 't' | 'f' | '"' | '{' | '[' | '-' | '0'..='9') {
                        // Something that could start another JSON document.
                        self.poison(MULTIPLE);
                    } else {
                        // Garbage that is not a document start.
                        self.poison(TRAILING);
                    }
                }
                Mode::Literal { kind, rest } => {
                    if c == rest.chars().next().unwrap() {
                        it.next();
                        if rest.len() == 1 {
                            self.emit(kind.event());
                            let v = kind.value();
                            self.attach(v);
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
                        // same character in the follow-up mode.
                        if !valid_number_shape(&raw) {
                            self.poison(SYNTAX);
                            continue;
                        }
                        match Value::from_str_checked(&raw) {
                            Some(v) => {
                                self.emit(Event::NumberDone(raw));
                                // attach sets TopDone (top level) or
                                // AfterItem (inside a container); the
                                // terminator `c` is reprocessed there.
                                self.attach(v);
                            }
                            None => self.poison(SYNTAX),
                        }
                    }
                }
                Mode::Str {
                    mut acc,
                    mut pending,
                    role,
                    mut hi,
                } => match c {
                    '"' => {
                        it.next();
                        match role {
                            Role::Key => {
                                // Keys must sit directly in an object.
                                let ok = matches!(self.stack.last(), Some(Frame::Obj { .. }));
                                if !ok {
                                    self.poison(SYNTAX);
                                    continue;
                                }
                                // An unpaired high surrogate at close
                                // becomes U+FFFD (same rule as values).
                                if hi.take().is_some() {
                                    acc.push('\u{FFFD}');
                                }
                                self.emit(Event::ObjectKey(acc.clone()));
                                if let Some(Frame::Obj { open_key, .. }) = self.stack.last_mut() {
                                    *open_key = Some(acc);
                                }
                                self.mode = Mode::ExpectColon;
                            }
                            Role::Value => {
                                // An unpaired high surrogate at close
                                // becomes U+FFFD.
                                if hi.take().is_some() {
                                    acc.push('\u{FFFD}');
                                    pending.push('\u{FFFD}');
                                }
                                // Flush the trailing chunk before Done so no
                                // content is lost when the string closes
                                // mid-feed.
                                if !pending.is_empty() {
                                    self.emit(Event::StringChunk(pending));
                                }
                                self.emit(Event::StringDone(acc.clone()));
                                let v = Value::String(acc);
                                self.attach(v);
                            }
                        }
                    }
                    '\\' => {
                        it.next();
                        self.mode = Mode::Esc {
                            acc,
                            pending,
                            role,
                            hi,
                        };
                    }
                    _ => {
                        // A plain char right after an unpaired high
                        // surrogate means the pair never completed.
                        if hi.take().is_some() {
                            acc.push('\u{FFFD}');
                            pending.push('\u{FFFD}');
                        }
                        // Raw control characters < 0x20 are invalid inside
                        // JSON strings (RFC 8259); strict like serde_json.
                        if (c as u32) < 0x20 {
                            self.poison(SYNTAX);
                            continue;
                        }
                        acc.push(c);
                        pending.push(c);
                        it.next();
                        self.mode = Mode::Str {
                            acc,
                            pending,
                            role,
                            hi,
                        };
                    }
                },
                Mode::Esc {
                    mut acc,
                    mut pending,
                    role,
                    mut hi,
                } => {
                    it.next();
                    let decoded = match c {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\u{8}',
                        'f' => '\u{C}',
                        '"' => '"',
                        '\\' => '\\',
                        '/' => '/',
                        'u' => {
                            self.mode = Mode::Uni {
                                hex: String::new(),
                                acc,
                                pending,
                                role,
                                hi,
                            };
                            continue;
                        }
                        _ => {
                            self.poison(SYNTAX);
                            continue;
                        }
                    };
                    // A simple escape after an unpaired high surrogate
                    // means the pair never completed.
                    let unpaired = hi.take().is_some();
                    if unpaired {
                        acc.push('\u{FFFD}');
                        pending.push('\u{FFFD}');
                    }
                    acc.push(decoded);
                    pending.push(decoded);
                    self.mode = Mode::Str {
                        acc,
                        pending,
                        role,
                        hi,
                    };
                }
                Mode::Uni {
                    mut hex,
                    mut acc,
                    mut pending,
                    role,
                    mut hi,
                } => {
                    if c.is_ascii_hexdigit() {
                        hex.push(c);
                        it.next();
                        if hex.len() == 4 {
                            let code = u32::from_str_radix(&hex, 16).expect("4 hex digits");
                            push_utf16(&mut acc, &mut pending, &mut hi, code);
                            self.mode = Mode::Str {
                                acc,
                                pending,
                                role,
                                hi,
                            };
                        } else {
                            self.mode = Mode::Uni {
                                hex,
                                acc,
                                pending,
                                role,
                                hi,
                            };
                        }
                    } else {
                        self.poison(SYNTAX);
                    }
                }
                Mode::ExpectKey { allow_close } => match c {
                    c if is_ws(c) => {
                        it.next();
                        self.mode = Mode::ExpectKey { allow_close };
                    }
                    '"' => {
                        it.next();
                        self.mode = Mode::Str {
                            acc: String::new(),
                            pending: String::new(),
                            role: Role::Key,
                            hi: None,
                        };
                    }
                    '}' if allow_close => {
                        it.next();
                        self.close();
                    }
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
                Mode::ExpectValue { allow_close } => match c {
                    c if is_ws(c) => {
                        it.next();
                        self.mode = Mode::ExpectValue { allow_close };
                    }
                    '"' => {
                        it.next();
                        self.mode = Mode::Str {
                            acc: String::new(),
                            pending: String::new(),
                            role: Role::Value,
                            hi: None,
                        };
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
                    '{' => {
                        it.next();
                        self.open(true);
                    }
                    '[' => {
                        it.next();
                        self.open(false);
                    }
                    ']' if allow_close => {
                        it.next();
                        self.close();
                    }
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
                Mode::ExpectColon => match c {
                    c if is_ws(c) => {
                        it.next();
                        self.mode = Mode::ExpectColon;
                    }
                    ':' => {
                        it.next();
                        self.mode = Mode::ExpectValue { allow_close: false };
                    }
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
                Mode::AfterItem { obj } => match c {
                    c if is_ws(c) => {
                        it.next();
                        self.mode = Mode::AfterItem { obj };
                    }
                    ',' => {
                        it.next();
                        self.mode = if obj {
                            Mode::ExpectKey { allow_close: false }
                        } else {
                            Mode::ExpectValue { allow_close: false }
                        };
                    }
                    '}' if obj => {
                        it.next();
                        self.close();
                    }
                    ']' if !obj => {
                        it.next();
                        self.close();
                    }
                    _ => {
                        self.poison(SYNTAX);
                    }
                },
            }
        }
        // Per-feed chunk granularity: one StringChunk per feed that saw
        // content (value-role strings only — keys stay chunk-free).
        if let Mode::Str { pending, role, .. }
        | Mode::Esc { pending, role, .. }
        | Mode::Uni { pending, role, .. } = &mut self.mode
        {
            if !pending.is_empty() && *role == Role::Value {
                let chunk = Event::StringChunk(std::mem::take(pending));
                self.emit(chunk);
            }
        }
    }
}

/// Decode one `\uXXXX` code unit into the string state, pairing
/// high+low surrogates and turning unpaired/lone ones into `U+FFFD`
/// (WHATWG decoder semantics).
fn push_utf16(acc: &mut String, pending: &mut String, hi: &mut Option<u16>, code: u32) {
    match code {
        // High surrogate: hold it; a previously held one is unpaired.
        0xD800..=0xDBFF => {
            if hi.take().is_some() {
                acc.push('\u{FFFD}');
                pending.push('\u{FFFD}');
            }
            *hi = Some(code as u16);
        }
        // Low surrogate: pair with a held high, else lone → U+FFFD.
        0xDC00..=0xDFFF => match hi.take() {
            Some(high) => {
                let combined = 0x10000 + ((u32::from(high) - 0xD800) << 10) + (code - 0xDC00);
                let ch = char::from_u32(combined).expect("valid surrogate pair");
                acc.push(ch);
                pending.push(ch);
            }
            None => {
                acc.push('\u{FFFD}');
                pending.push('\u{FFFD}');
            }
        },
        // Regular char: an unpaired held high becomes U+FFFD first.
        _ => {
            if hi.take().is_some() {
                acc.push('\u{FFFD}');
                pending.push('\u{FFFD}');
            }
            let ch = char::from_u32(code).expect("non-surrogate BMP char");
            acc.push(ch);
            pending.push(ch);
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

/// `serde_json::Number` parsing that never panics; `None` when the text is
/// not a JSON number.
trait FromStrChecked {
    fn from_str_checked(raw: &str) -> Option<Value>;
}

impl FromStrChecked for Value {
    fn from_str_checked(raw: &str) -> Option<Value> {
        serde_json::from_str::<serde_json::Number>(raw)
            .ok()
            .map(Value::Number)
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, Machine};

    fn machine() -> Machine {
        Machine::new(512)
    }

    fn feed_all(m: &mut Machine, chunks: &[&str]) {
        for c in chunks {
            m.feed_str(c);
        }
    }

    #[test]
    fn null_splits_at_every_position() {
        for split in 0..=4 {
            let mut m = machine();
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
        let mut m = machine();
        feed_all(&mut m, &["tru", "e"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(true)]);

        let mut m = machine();
        feed_all(&mut m, &["fal", "s", "e"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(false)]);
    }

    #[test]
    fn integer_number() {
        let mut m = machine();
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
        let mut m = machine();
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
        let mut m = machine();
        feed_all(&mut m, &["123"]);
        feed_all(&mut m, &["4"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::NumberDone("1234".to_string())]);
    }

    #[test]
    fn number_terminated_by_whitespace() {
        let mut m = machine();
        feed_all(&mut m, &["123 "]);
        assert_eq!(m.take_events(), vec![Event::NumberDone("123".to_string())]);
        assert!(m.is_top_done());
    }

    #[test]
    fn plain_string_split_across_feeds() {
        let mut m = machine();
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
        let mut m = machine();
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
        let mut m = machine();
        feed_all(&mut m, &["  \t\n"]);
        m.flush();
        assert!(m.take_events().is_empty());
        assert!(!m.is_top_done());
        assert_eq!(m.truncated(), None);
    }

    #[test]
    fn second_top_level_value_records_multiple() {
        let mut m = machine();
        feed_all(&mut m, &["true"]);
        m.flush();
        assert_eq!(m.take_events(), vec![Event::BoolDone(true)]);
        feed_all(&mut m, &["false"]);
        assert_eq!(m.truncated(), Some("multiple"));
    }

    #[test]
    fn garbage_after_top_level_records_multiple() {
        let mut m = machine();
        feed_all(&mut m, &["true"]);
        m.flush();
        feed_all(&mut m, &[" "]);
        assert_eq!(m.truncated(), None, "whitespace after top is fine");
        feed_all(&mut m, &["x"]);
        // Non-value-start garbage after the top value is "trailing";
        // only content that could start another document is "multiple".
        assert_eq!(m.truncated(), Some("trailing"));
        let mut m = machine();
        feed_all(&mut m, &["true"]);
        m.flush();
        feed_all(&mut m, &["[1]"]);
        assert_eq!(m.truncated(), Some("multiple"));
    }

    #[test]
    fn literal_mismatch_poisons_syntax() {
        let mut m = machine();
        feed_all(&mut m, &["nul", "x"]);
        m.flush();
        assert_eq!(m.truncated(), Some("syntax"));
        assert!(!m.is_top_done());
        // The poison transition emits exactly one Truncated event...
        assert_eq!(
            m.take_events(),
            vec![Event::Truncated("syntax".to_string())]
        );
        // ...and the frozen state emits nothing after it.
        feed_all(&mut m, &["more garbage"]);
        assert_eq!(m.take_events().len(), 0);
    }
}

#[cfg(test)]
mod containers {
    use super::{Event, Machine};

    fn machine() -> Machine {
        Machine::new(512)
    }

    fn feed_all(m: &mut Machine, chunks: &[&str]) {
        for c in chunks {
            m.feed_str(c);
        }
    }

    #[test]
    fn nested_array_events() {
        let mut m = machine();
        feed_all(&mut m, &["[1,", "[2,", "3]]"]);
        m.flush();
        assert_eq!(
            m.take_events(),
            vec![
                Event::ArrayStart,
                Event::NumberDone("1".to_string()),
                Event::ArrayStart,
                Event::NumberDone("2".to_string()),
                Event::NumberDone("3".to_string()),
                Event::ArrayEnd,
                Event::ArrayEnd,
            ]
        );
        assert!(m.is_top_done());
        assert_eq!(m.truncated(), None);
    }

    #[test]
    fn nested_object_events() {
        let mut m = machine();
        feed_all(&mut m, &["{", "\"a\":{\"b\"", ":1}}"]);
        m.flush();
        assert_eq!(
            m.take_events(),
            vec![
                Event::ObjectStart,
                Event::ObjectKey("a".to_string()),
                Event::ObjectStart,
                Event::ObjectKey("b".to_string()),
                Event::NumberDone("1".to_string()),
                Event::ObjectEnd,
                Event::ObjectEnd,
            ]
        );
        assert!(m.is_top_done());
    }

    #[test]
    fn whitespace_between_tokens() {
        let mut m = machine();
        feed_all(&mut m, &["{ \"a\" : 1 , \"b\" : 2 }"]);
        assert_eq!(
            m.take_events(),
            vec![
                Event::ObjectStart,
                Event::ObjectKey("a".to_string()),
                Event::NumberDone("1".to_string()),
                Event::ObjectKey("b".to_string()),
                Event::NumberDone("2".to_string()),
                Event::ObjectEnd,
            ]
        );
    }

    #[test]
    fn object_key_across_chunks() {
        let mut m = machine();
        feed_all(&mut m, &["{\"na", "me\": 1}"]);
        assert_eq!(
            m.take_events(),
            vec![
                Event::ObjectStart,
                Event::ObjectKey("name".to_string()),
                Event::NumberDone("1".to_string()),
                Event::ObjectEnd,
            ]
        );
    }

    #[test]
    fn empty_containers() {
        let mut m = machine();
        feed_all(&mut m, &["[]"]);
        assert_eq!(m.take_events(), vec![Event::ArrayStart, Event::ArrayEnd]);
        assert!(m.is_top_done());

        let mut m = machine();
        feed_all(&mut m, &["{}"]);
        assert_eq!(m.take_events(), vec![Event::ObjectStart, Event::ObjectEnd]);
        assert!(m.is_top_done());
    }

    #[test]
    fn depth_512_passes() {
        let deep = format!("{}1{}", "[".repeat(512), "]".repeat(512));
        let mut m = machine();
        feed_all(&mut m, &[&deep]);
        m.flush();
        assert_eq!(m.truncated(), None);
        assert!(m.is_top_done());
    }

    #[test]
    fn depth_513_truncates_at_depth() {
        let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
        let mut m = machine();
        feed_all(&mut m, &[&over]);
        assert_eq!(m.truncated(), Some("depth"));
        let n = m.take_events().len();
        assert!(n > 0);
        // More input after truncation changes nothing and never panics.
        feed_all(&mut m, &["[1,2,\"x\","]);
        assert_eq!(m.truncated(), Some("depth"));
        assert_eq!(m.take_events().len(), 0);
    }

    #[test]
    fn trailing_comma_is_syntax() {
        let mut m = machine();
        feed_all(&mut m, &["[1,]"]);
        m.flush();
        assert_eq!(m.truncated(), Some("syntax"));
    }

    #[test]
    fn frames_are_exposed_for_snapshot() {
        let mut m = machine();
        feed_all(&mut m, &["{\"a\": [1,"]);
        assert!(
            m.snapshot_frames().len() >= 1,
            "open containers on the stack"
        );
    }
}

#[cfg(test)]
mod escapes {
    use super::{Event, Machine};

    fn machine() -> Machine {
        Machine::new(512)
    }

    fn feed_all(m: &mut Machine, chunks: &[&str]) {
        for c in chunks {
            m.feed_str(c);
        }
    }

    fn done(m: &mut Machine) -> String {
        let mut value = String::new();
        for e in m.take_events() {
            if let Event::StringDone(s) = e {
                value = s;
            }
        }
        value
    }

    #[test]
    fn escape_split_after_backslash() {
        let mut m = machine();
        feed_all(&mut m, &["\"a\\", "nb\""]);
        assert_eq!(done(&mut m), "a\nb");
        assert!(m.is_top_done());
    }

    #[test]
    fn unicode_escape_split_inside_hex() {
        let mut m = machine();
        feed_all(&mut m, &["\"\\u4", "e2d\""]);
        assert_eq!(done(&mut m), "中");
        assert!(m.is_top_done());
    }

    #[test]
    fn surrogate_pair_across_chunks() {
        let mut m = machine();
        feed_all(&mut m, &["\"\\uD83D", "\\uDE00\""]);
        assert_eq!(done(&mut m), "😀");
    }

    #[test]
    fn lone_high_surrogate_becomes_replacement_char() {
        let mut m = machine();
        feed_all(&mut m, &["\"\\uD800x\""]);
        assert_eq!(done(&mut m), "\u{FFFD}x");
    }

    #[test]
    fn lone_low_surrogate_becomes_replacement_char() {
        let mut m = machine();
        feed_all(&mut m, &["\"\\uDE00\""]);
        assert_eq!(done(&mut m), "\u{FFFD}");
    }

    #[test]
    fn invalid_escape_letter_poisons() {
        let mut m = machine();
        feed_all(&mut m, &["\"a\\q\""]);
        m.flush();
        assert_eq!(m.truncated(), Some("syntax"));
    }

    #[test]
    fn truncated_unicode_escape_drops_tail() {
        // Stream ends mid-\uXXXX: the escape never completes. finish() will
        // report UnexpectedEnd; the buffered partial must not panic.
        let mut m = machine();
        feed_all(&mut m, &["\"abc\\u0"]);
        m.flush();
        assert!(!m.is_top_done());
        assert_eq!(m.truncated(), None);
    }

    #[test]
    fn truncated_escape_backslash_drops_tail() {
        let mut m = machine();
        feed_all(&mut m, &["\"abc\\"]);
        m.flush();
        assert!(!m.is_top_done());
        assert_eq!(m.truncated(), None);
    }

    #[test]
    fn string_value_chunk_content_is_decoded() {
        let mut m = machine();
        feed_all(&mut m, &["\"\\u4e2d文\""]);
        let events = m.take_events();
        assert_eq!(
            events,
            vec![
                Event::StringChunk("中文".to_string()),
                Event::StringDone("中文".to_string()),
            ]
        );
    }
}

#[cfg(test)]
mod control_chars {
    use super::Machine;

    fn machine() -> Machine {
        Machine::new(512)
    }

    #[test]
    fn raw_control_char_in_string_poisons() {
        let mut m = machine();
        m.feed_str("\"a\nb\""); // raw newline, not \n
        m.flush();
        assert_eq!(m.truncated(), Some("syntax"));
    }

    #[test]
    fn escaped_newline_is_fine() {
        let mut m = machine();
        m.feed_str("\"a\\nb\"");
        m.flush();
        assert_eq!(m.truncated(), None);
        assert!(m.is_top_done());
    }

    #[test]
    fn del_char_0x7f_is_accepted() {
        let mut m = machine();
        m.feed_str("\"a\u{7F}b\"");
        m.flush();
        assert_eq!(m.truncated(), None);
    }
}

#[cfg(test)]
mod events_memory {
    use super::Machine;

    #[test]
    fn drain_clears_and_undrained_accumulates() {
        // Contract: events accumulate between drains (they are the API),
        // and draining clears them — the "drain per feed" pattern keeps a
        // long-lived parser memory-flat.
        let mut m = Machine::new(512);
        m.feed_str("[1,");
        assert_eq!(m.drain_events().by_ref().count(), 2); // ArrayStart, NumberDone
        assert_eq!(m.drain_events().count(), 0);

        for _ in 0..1000 {
            m.feed_str("\"chunk \"");
        }
        // Undrained events accumulate (documented contract), bounded by
        // how long the consumer waits — not by the total stream size:
        let pending = m.drain_events().count();
        assert_eq!(m.drain_events().count(), 0);
        assert!(pending > 0);
    }
}

#[cfg(test)]
mod fffd_consistency {
    use super::{Event, Machine};

    fn feed_all(m: &mut Machine, chunks: &[&str]) {
        for c in chunks {
            m.feed_str(c);
        }
    }

    /// Invariant: StringDone == concat(StringChunk) for any string content
    /// (escapes decoded, surrogate pairs paired, lone surrogates → FFFD).
    #[test]
    fn done_equals_concat_of_chunks() {
        let cases: Vec<Vec<&str>> = vec![
            vec!["\"a\\nb\""],
            vec![r#""\uD83D"#, r#"\uDE00""#],
            vec![r#""x\uD800y""#],
            vec![r#""\u4e2d文\u0041""#],
            // backslash at a chunk boundary, escape completes next feed
            vec![r#""ab\"#, r#"nb""#],
            // C2 regression: lone surrogate followed by an escape
            vec![r#""\uD800\n""#],
            // control: lone surrogate followed by a \uXXXX escape
            vec![r#""\uD800\u0041""#],
        ];
        for chunks in &cases {
            let mut m = Machine::new(512);
            feed_all(&mut m, chunks);
            let mut concat = String::new();
            let mut done = None;
            for e in m.take_events() {
                match e {
                    Event::StringChunk(s) => concat.push_str(&s),
                    Event::StringDone(s) => done = Some(s),
                    _ => {}
                }
            }
            assert_eq!(
                concat,
                done.expect("string should close"),
                "chunks: {chunks:?}"
            );
        }
    }

    #[test]
    fn lone_high_surrogate_in_key_becomes_fffd() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &[r#"{"\uD800": 1}"#]);
        assert_eq!(
            m.take_events(),
            vec![
                Event::ObjectStart,
                Event::ObjectKey("\u{FFFD}".to_string()),
                Event::NumberDone("1".to_string()),
                Event::ObjectEnd,
            ]
        );
    }

    #[test]
    fn value_close_puts_fffd_in_final_chunk() {
        let mut m = Machine::new(512);
        feed_all(&mut m, &[r#""x\uD800""#]);
        let events = m.take_events();
        let last_chunk = events.iter().find_map(|e| match e {
            Event::StringChunk(s) => Some(s.clone()),
            _ => None,
        });
        assert_eq!(last_chunk, Some("x\u{FFFD}".to_string()));
    }
}
