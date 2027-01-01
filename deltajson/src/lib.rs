//! deltajson — the streaming JSON parser for LLM tool calls — never fails.
//!
//! LLM tool-call arguments arrive as streaming deltas: at any instant the
//! JSON seen so far is syntactically incomplete (unclosed strings, unbalanced
//! brackets). Conventional parsers reject that; deltajson parses it.
//!
//! - [`Parser::feed`] consumes arbitrary byte chunks (chunk boundaries may
//!   split multi-byte UTF-8 characters or `\uXXXX` escapes) and never fails.
//! - [`Parser::snapshot`] returns the best-effort complete value for any
//!   prefix (open containers and strings are closed).
//! - [`Parser::finish`] ends the stream and strictly validates it.
//!
//! See the spec in `docs/superpowers/specs/` for the full design.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod buffer;
pub mod calls;
pub mod error;
pub mod events;
pub mod parser;
pub mod snapshot;
pub mod state;

pub use error::FinishError;
pub use events::{Event, EventRef};
pub use parser::Parser;
pub use snapshot::{PoisonKind, SnapshotDiagnostics};
