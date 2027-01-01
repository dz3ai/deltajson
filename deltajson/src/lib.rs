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
//! # Example
//!
//! ```
//! use deltajson::Parser;
//!
//! let mut p = Parser::new();
//! p.feed(br#"{"path": "src/main.rs", "li"#);
//! // Mid-stream snapshot: completed members are visible, the member still
//! // being written is dropped rather than guessed:
//! assert_eq!(p.snapshot(), serde_json::json!({"path": "src/main.rs"}));
//! p.feed(br#"nes": 120}"#);
//! assert_eq!(
//!     p.finish().unwrap(),
//!     serde_json::json!({"path": "src/main.rs", "lines": 120})
//! );
//! ```
//!
//! Higher-level building blocks:
//!
//! - [`calls::ToolCallStream`] accumulates streamed tool calls routed by
//!   provider call index, with [`snapshot::SnapshotDiagnostics`] (including
//!   [`snapshot::PoisonKind`] — *why* a stream stopped parsing normally)
//!   attached to every snapshot.
//! - [`events`] exposes the raw token-level event stream for UI rendering
//!   and speculative dispatch.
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
