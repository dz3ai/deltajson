//! Anthropic SSE wire types adapter for [`deltajson`]: stream `tool_use`
//! input fragments block by block.
//!
//! The crate owns minimal serde wire types for the Anthropic streaming
//! events ([`AnthropicEvent`]) — no Anthropic SDK dependency. Deserialize the
//! `data:` payload of each SSE event and feed it:
//!
//! ```rust
//! use deltajson::calls::ToolCallStream;
//! use deltajson_anthropic::{AnthropicEvent, ToolCallStreamExt};
//!
//! let mut calls = ToolCallStream::new();
//! for data in [
//!     r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_01","name":"get_weather","input":{}}}"#,
//!     r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"location\":\"Paris\"}"}}"#,
//!     r#"{"type":"content_block_stop","index":1}"#,
//! ] {
//!     let event = AnthropicEvent::from_json(data).unwrap();
//!     calls.feed_anthropic_event(&event);
//! }
//! let all = calls.finish_all();
//! assert_eq!(all[0].1, Ok(serde_json::json!({"location": "Paris"})));
//! ```
//!
//! Mapping rules:
//! - `content_block_start` with a `tool_use` block → registers the call
//!   (`id`, `name`); the block index is passed through unchanged;
//! - `content_block_delta` with `delta.type == "input_json_delta"` →
//!   `partial_json` is fed as an arguments fragment;
//! - `content_block_stop` → finalizes that call (`finish_call(index)`; its
//!   outcome stays cached and is included by `finish_all()`);
//! - text/thinking blocks and other event types (`message_start`,
//!   `message_delta`, `message_stop`, `ping`, …) are ignored;
//! - a `content_block_stop` for an index that never started a tool call is
//!   ignored (nothing to finalize).

pub use deltajson::calls::{CallView, ToolCallDelta, ToolCallStream};
pub use deltajson::{FinishError, SnapshotDiagnostics};
use serde::Deserialize;

/// One Anthropic streaming SSE event (the `data:` JSON payload).
///
/// Unrecognized event types deserialize to [`AnthropicEvent::Other`].
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnthropicEvent {
    /// `content_block_start`: a content block opened (`tool_use` blocks carry
    /// the call id/name; text/thinking blocks are ignored).
    ContentBlockStart {
        /// Content block index.
        index: u32,
        /// The opening content block.
        content_block: ContentBlock,
    },
    /// `content_block_delta`: a fragment of a block (`input_json_delta`
    /// carries `partial_json`).
    ContentBlockDelta {
        /// Content block index.
        index: u32,
        /// The delta payload.
        delta: Delta,
    },
    /// `content_block_stop`: the block at `index` is complete.
    ContentBlockStop {
        /// Content block index.
        index: u32,
    },
    /// Any other event type (ignored).
    #[serde(other)]
    Other,
}

/// The `content_block` object of a `content_block_start` event.
#[derive(Debug, Clone, Deserialize)]
pub struct ContentBlock {
    /// Block type (`"tool_use"`, `"text"`, `"thinking"`, …).
    #[serde(rename = "type")]
    pub kind: String,
    /// Tool id (present for `tool_use` blocks).
    pub id: Option<String>,
    /// Tool name (present for `tool_use` blocks).
    pub name: Option<String>,
}

/// The `delta` object of a `content_block_delta` event.
#[derive(Debug, Clone, Deserialize)]
pub struct Delta {
    /// Delta type (`"input_json_delta"`, `"text_delta"`, …).
    #[serde(rename = "type")]
    pub kind: String,
    /// Partial JSON text (present for `input_json_delta`).
    pub partial_json: Option<String>,
}

impl AnthropicEvent {
    /// Parse the `data:` JSON payload of one SSE event.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

/// Adapter methods on [`ToolCallStream`] for Anthropic streaming events.
pub trait ToolCallStreamExt {
    /// Feed one Anthropic streaming event.
    fn feed_anthropic_event(&mut self, event: &AnthropicEvent);
}

impl ToolCallStreamExt for ToolCallStream {
    fn feed_anthropic_event(&mut self, event: &AnthropicEvent) {
        match event {
            AnthropicEvent::ContentBlockStart {
                index,
                content_block,
            } => {
                if content_block.kind == "tool_use" {
                    self.feed_delta(ToolCallDelta {
                        index: *index,
                        id: content_block.id.as_deref(),
                        name: content_block.name.as_deref(),
                        arguments: None,
                    });
                }
            }
            AnthropicEvent::ContentBlockDelta { index, delta } => {
                if delta.kind == "input_json_delta" {
                    if let Some(partial_json) = delta.partial_json.as_deref() {
                        self.feed_delta(ToolCallDelta {
                            index: *index,
                            id: None,
                            name: None,
                            arguments: Some(partial_json),
                        });
                    }
                }
            }
            AnthropicEvent::ContentBlockStop { index } => {
                // Outcome is cached inside the stream; finish_all picks it up.
                self.finish_call(*index);
            }
            AnthropicEvent::Other => {}
        }
    }
}
