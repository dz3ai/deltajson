//! Public event stream (stable since 0.2.0; semver applies).
//!
//! Semantics:
//! - **Batch semantics:** events belong to the most recent feed — each
//!   `Parser::feed` starts a fresh batch, so memory is flat by
//!   construction. Two views of the same batch: `Parser::event_refs`
//!   (borrowed, zero-copy `EventRef` items) and `Parser::drain_events`
//!   (owned). Note: dropping a `Drain` before full iteration discards the
//!   remaining events of the batch — iterate fully or accept the loss.
//!   `Parser::reset` also discards the current batch.
//! - [`Event::StringChunk`] fires once per `Parser::feed` that saw string
//!   content (value-role strings only; keys emit [`Event::ObjectKey`]).
//!   Chunks are decoded: escapes resolved, surrogate pairs paired per
//!   WHATWG, lone surrogates become `U+FFFD`. For each string,
//!   `StringDone` always carries the **complete decoded value**; a
//!   consumer that processes every batch observes
//!   `concat(chunks) == StringDone`.
//! - [`Event::NumberDone`] carries the raw number text. A number still
//!   pending when `Parser::finish` is called is NOT observable as an
//!   event (the returned `Value` carries it).
//! - [`Event::Truncated`] fires exactly once at the moment parsing stops
//!   normally, with reason `"depth"`, `"syntax"`, `"multiple"`, or
//!   `"trailing"`. **No events follow a `Truncated`.** The durable query
//!   is `Parser::stop_reason()`.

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

/// A borrowed projection of [`Event`] — zero-copy read view of the current
/// batch. Valid until the next `Parser::feed` / `reset` / `finish` (the
/// batch belongs to the most recent feed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventRef<'a> {
    /// An object opened.
    ObjectStart,
    /// An object key completed — decoded exactly like a
    /// [`EventRef::StringDone`] value.
    ObjectKey(&'a str),
    /// An object closed.
    ObjectEnd,
    /// An array opened.
    ArrayStart,
    /// An array closed.
    ArrayEnd,
    /// String content decoded since the last feed (see [`Event::StringChunk`]).
    StringChunk(&'a str),
    /// A string closed; carries the fully decoded value.
    StringDone(&'a str),
    /// A number completed; carries the raw text.
    NumberDone(&'a str),
    /// `true` or `false` completed.
    BoolDone(bool),
    /// `null` completed.
    NullDone,
    /// Parsing stopped normally; fires exactly once at the transition (see
    /// [`Event::Truncated`]).
    Truncated(&'a str),
}

/// Borrowed iterator over the current event batch — see
/// `Parser::event_refs`.
pub struct EventRefs<'a> {
    inner: std::slice::Iter<'a, Event>,
}

impl<'a> EventRefs<'a> {
    pub(crate) fn new(inner: std::slice::Iter<'a, Event>) -> Self {
        Self { inner }
    }
}

impl<'a> Iterator for EventRefs<'a> {
    type Item = EventRef<'a>;

    fn next(&mut self) -> Option<EventRef<'a>> {
        self.inner.next().map(Event::as_ref)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<'a> ExactSizeIterator for EventRefs<'a> {}

impl Event {
    /// Borrowed projection of this event.
    pub fn as_ref(&self) -> EventRef<'_> {
        match self {
            Event::ObjectStart => EventRef::ObjectStart,
            Event::ObjectKey(k) => EventRef::ObjectKey(k),
            Event::ObjectEnd => EventRef::ObjectEnd,
            Event::ArrayStart => EventRef::ArrayStart,
            Event::ArrayEnd => EventRef::ArrayEnd,
            Event::StringChunk(s) => EventRef::StringChunk(s),
            Event::StringDone(s) => EventRef::StringDone(s),
            Event::NumberDone(raw) => EventRef::NumberDone(raw),
            Event::BoolDone(b) => EventRef::BoolDone(*b),
            Event::NullDone => EventRef::NullDone,
            Event::Truncated(reason) => EventRef::Truncated(reason),
        }
    }
}
