//! Public event stream (stable since 0.2.0; semver applies).
//!
//! Semantics:
//! - [`Event::StringChunk`] fires once per `Parser::feed` that saw string
//!   content (value-role strings only; keys emit [`Event::ObjectKey`]).
//!   Chunks are decoded: escapes resolved, surrogate pairs paired per
//!   WHATWG, lone surrogates become `U+FFFD`. The invariant
//!   `StringDone == concat(StringChunk)` always holds.
//! - [`Event::NumberDone`] carries the raw number text. A number still
//!   pending when `Parser::finish` is called is NOT observable as an
//!   event (the returned `Value` carries it).
//! - [`Event::Truncated`] fires exactly once at the moment parsing stops
//!   normally, with reason `"depth"`, `"syntax"`, `"multiple"`, or
//!   `"trailing"`. **No events follow a `Truncated`.**
//! - Collect events into a `Vec<Event>` via `Parser::drain_events`; drain
//!   between feeds to keep memory flat on large streams. **Consuming a
//!   `Drain` only partially (early `break`/`take`) discards the remaining
//!   events** — iterate fully or accept the loss. **Consuming a
//!   `Drain` only partially (early `break`/`take`) discards the remaining
//!   events** — iterate fully or accept the loss.

/// Events emitted by the state machine as JSON tokens complete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An object opened.
    ObjectStart,
    /// An object key completed — decoded exactly like a [`Event::StringDone`]
    /// value (escapes resolved, lone surrogates → `U+FFFD`).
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
    /// A number completed (terminated by structure or stream end at a
    /// strict grammar boundary); carries the raw text.
    NumberDone(String),
    /// `true` or `false` completed.
    BoolDone(bool),
    /// `null` completed.
    NullDone,
    /// Parsing stopped normally; fires exactly once at the transition.
    /// Reason: `"depth"` (nesting cap), `"syntax"` (structural error),
    /// `"multiple"` (second top-level document), `"trailing"` (invalid
    /// content after the top-level value). No events follow this one.
    Truncated(String),
}
