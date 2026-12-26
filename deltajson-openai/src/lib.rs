//! `async-openai` adapter for [`deltajson`]: stream tool-call arguments
//! fragment by fragment.
//!
//! Bring [`ToolCallStreamExt`] into scope and feed each streamed delta of a
//! chat-completions response:
//!
//! ```rust
//! use async_openai::types::chat::ChatCompletionStreamResponseDelta;
//! use deltajson::calls::ToolCallStream;
//! use deltajson_openai::ToolCallStreamExt;
//!
//! let mut calls = ToolCallStream::new();
//! let delta: ChatCompletionStreamResponseDelta = serde_json::from_str(
//!     r#"{"tool_calls":[{"index":0,"id":"call_1","type":"function",
//!         "function":{"name":"read_file","arguments":"{\"path\":\"a.rs\"}"}}]}"#,
//! )
//! .unwrap();
//! calls.feed_openai_delta(&delta);
//! assert_eq!(calls.finish_all()[0].1, Ok(serde_json::json!({"path": "a.rs"})));
//! ```
//!
//! OpenAI has no per-call completion marker: call `ToolCallStream::finish_all`
//! when the stream ends (`finish_reason`), or `finish_call(index)` per call.
//!
//! Mapping rules:
//! - each `delta.tool_calls[i]` chunk → `ToolCallDelta { index, id,
//!   function.name, function.arguments }` (`id`/`name`/`arguments` are
//!   fragments and concatenate);
//! - the legacy single-call `delta.function_call` maps to index `0` (no id;
//!   in real streams it never appears alongside `tool_calls`);
//! - `content`, `role`, `refusal`, `audio` are ignored.
//!
//! Only the `chat-completion-types` feature of `async-openai` is enabled — no
//! HTTP stack is pulled in.

pub use deltajson::calls::{CallView, ToolCallDelta, ToolCallStream};
pub use deltajson::{FinishError, SnapshotDiagnostics};

use async_openai::types::chat::ChatCompletionStreamResponseDelta;

/// Adapter methods on [`ToolCallStream`] for OpenAI chat-completion deltas.
pub trait ToolCallStreamExt {
    /// Feed one streamed delta (`choices[..].delta`).
    fn feed_openai_delta(&mut self, delta: &ChatCompletionStreamResponseDelta);
}

impl ToolCallStreamExt for ToolCallStream {
    fn feed_openai_delta(&mut self, delta: &ChatCompletionStreamResponseDelta) {
        if let Some(tool_calls) = &delta.tool_calls {
            for tc in tool_calls {
                let function = tc.function.as_ref();
                self.feed_delta(ToolCallDelta {
                    index: tc.index,
                    id: tc.id.as_deref(),
                    name: function.and_then(|f| f.name.as_deref()),
                    arguments: function.and_then(|f| f.arguments.as_deref()),
                });
            }
        }
        // Legacy single-call field: deprecated upstream in favour of
        // `tool_calls`, but still emitted by OpenAI-compatible providers —
        // supported deliberately.
        #[allow(deprecated)]
        if let Some(fc) = &delta.function_call {
            self.feed_delta(ToolCallDelta {
                index: 0,
                id: None,
                name: fc.name.as_deref(),
                arguments: fc.arguments.as_deref(),
            });
        }
    }
}
