//! Internal event stream (v0.1 unstable: hidden until v0.2 stabilization).

/// Events emitted by the state machine as JSON tokens complete.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An object opened.
    ObjectStart,
    /// An object key completed (raw, unescaped).
    ObjectKey(String),
    /// An object closed.
    ObjectEnd,
    /// An array opened.
    ArrayStart,
    /// An array closed.
    ArrayEnd,
    /// String content decoded since the last event (plain text and/or
    /// completed escapes). Emitted once per `feed_str` that saw content.
    StringChunk(String),
    /// A string closed; carries the fully decoded value.
    StringDone(String),
    /// A number completed; carries the raw text.
    NumberDone(String),
    /// `true` or `false` completed.
    BoolDone(bool),
    /// `null` completed.
    NullDone,
    /// The stream was truncated or poisoned; reason is `"depth"`,
    /// `"syntax"`, or `"multiple"`.
    Truncated(String),
}
