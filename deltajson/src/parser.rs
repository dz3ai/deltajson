//! Public facade: byte chunks in, snapshots and a strict finish out.

use crate::buffer::Buffer;
use crate::error::FinishError;
use crate::events::{Event, EventRefs};
use crate::snapshot::{snapshot, snapshot_with_diagnostics, SnapshotDiagnostics};
use crate::state::Machine;
use serde_json::Value;

/// Streaming partial-JSON parser. Never fails on `feed`; `finish` decides
/// whether the stream was one complete, strict JSON document.
///
/// # Example
/// ```
/// use deltajson::Parser;
///
/// let mut p = Parser::new();
/// // LLM tool-call arguments arrive split at arbitrary byte boundaries:
/// p.feed(b"{\"files\": [\"a.rs\", \"b.rs\"");
/// // Live snapshot mid-stream: closed content is visible, the open
/// // container is auto-closed, incomplete pieces are dropped.
/// assert_eq!(
///     p.snapshot(),
///     serde_json::json!({"files": ["a.rs", "b.rs"]})
/// );
/// p.feed(b"]}");
/// assert!(p.is_complete());
/// assert_eq!(
///     p.finish().unwrap(),
///     serde_json::json!({"files": ["a.rs", "b.rs"]})
/// );
/// ```
pub struct Parser {
    buffer: Buffer,
    machine: Machine,
    max_depth: usize,
}

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    /// A parser with the default depth limit (512).
    pub fn new() -> Self {
        Self::with_max_depth(512)
    }

    /// A parser with a custom nesting depth limit. Content nested deeper
    /// than `max_depth` is consumed and discarded; `finish` reports
    /// [`FinishError::DepthLimitExceeded`].
    pub fn with_max_depth(max_depth: usize) -> Self {
        Self {
            buffer: Buffer::new(),
            machine: Machine::new(max_depth),
            max_depth,
        }
    }

    /// Feed the next chunk of raw bytes. Chunk boundaries may fall anywhere
    /// (mid-character, mid-escape, mid-number); invalid UTF-8 bytes become
    /// `U+FFFD`. This never errors and never panics.
    pub fn feed(&mut self, chunk: &[u8]) {
        // Events belong to the most recent feed: start a fresh batch (an
        // empty feed also starts one — "most recent" is literal).
        self.machine.clear_events();
        self.buffer.push(chunk);
        let s = self.buffer.take();
        if !s.is_empty() {
            self.machine.feed_str(&s);
        }
    }

    /// True once a complete top-level value has been seen.
    pub fn is_complete(&self) -> bool {
        self.machine.is_top_done()
    }

    /// Take the current event batch as owned values (the borrowed view is
    /// `event_refs`). The batch is whatever the most recent `feed` emitted;
    /// see the `events` module docs for per-event semantics. Dropping the
    /// returned `Drain` before full iteration discards the remaining
    /// events of the batch.
    pub fn drain_events(&mut self) -> std::vec::Drain<'_, Event> {
        self.machine.drain_events()
    }

    /// Borrowed view of the current event batch — the events emitted by the
    /// most recent `feed`, valid until the next `feed` / `reset` /
    /// `finish`. Memory stays flat by construction: each feed owns exactly
    /// one batch, no draining required.
    pub fn event_refs(&self) -> EventRefs<'_> {
        self.machine.event_refs()
    }

    /// Why parsing stopped normally (`Some("depth" | "syntax" | "multiple" |
    /// "trailing")`), or `None` while the stream is still parseable. The
    /// durable counterpart of the transient `Event::Truncated` — use this
    /// to query at any time, e.g. to mirror the error `finish` will report.
    pub fn stop_reason(&self) -> Option<&'static str> {
        self.machine.truncated()
    }

    /// Best-effort complete value for everything fed so far. Open strings
    /// and containers are closed; pairs whose value never completed are
    /// dropped. Never panics; `O(open content)` per call.
    pub fn snapshot(&self) -> Value {
        snapshot(&self.machine)
    }

    /// Like [`Parser::snapshot`], plus diagnostics: the dot-paths of object
    /// pairs dropped for incompleteness, whether the depth cap fired, and
    /// the path of any keyless scalar still mid-parse. See
    /// [`SnapshotDiagnostics`] for the exact contract.
    pub fn snapshot_with_diagnostics(&self) -> (Value, SnapshotDiagnostics) {
        snapshot_with_diagnostics(&self.machine)
    }

    /// End the stream: flush any pending scalar and strictly validate that
    /// exactly one complete JSON document was received.
    pub fn finish(mut self) -> Result<Value, FinishError> {
        self.machine.flush();
        match self.machine.truncated() {
            Some("multiple") => return Err(FinishError::MultipleTopLevel),
            Some("depth") => return Err(FinishError::DepthLimitExceeded),
            Some("syntax") => {
                return Err(FinishError::InvalidSyntax(
                    "structural syntax error while streaming".to_string(),
                ))
            }
            Some("trailing") => {
                return Err(FinishError::TrailingCharacters(
                    "invalid content after the top-level value".to_string(),
                ))
            }
            _ => {}
        }
        if !self.machine.is_top_done() {
            return Err(FinishError::UnexpectedEnd);
        }
        // Incomplete UTF-8 bytes still buffered are trailing garbage.
        let tail = self.buffer.take();
        if !tail.is_empty() {
            return Err(FinishError::TrailingCharacters(tail));
        }
        self.machine
            .top_value()
            .cloned()
            .ok_or(FinishError::UnexpectedEnd)
    }

    /// Reset for reuse with the same depth limit. Discards the current
    /// event batch (undrained `drain_events`/`event_refs` content is
    /// dropped) and all parse state.
    pub fn reset(&mut self) {
        self.buffer = Buffer::new();
        self.machine = Machine::new(self.max_depth);
    }
}
