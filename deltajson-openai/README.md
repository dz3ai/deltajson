# deltajson-openai

**async-openai adapter for [deltajson](https://crates.io/crates/deltajson):
stream tool-call arguments fragment by fragment.**

Bring `ToolCallStreamExt` into scope and feed each streamed delta of a
chat-completions response:

```rust
use async_openai::types::chat::ChatCompletionStreamResponseDelta;
use deltajson::calls::ToolCallStream;
use deltajson_openai::ToolCallStreamExt;

let mut calls = ToolCallStream::new();
let delta: ChatCompletionStreamResponseDelta = serde_json::from_str(
    r#"{"tool_calls":[{"index":0,"id":"call_1","type":"function",
        "function":{"name":"read_file","arguments":"{\"path\":\"a.rs\"}"}}]}"#,
)
.unwrap();
calls.feed_openai_delta(&delta);
assert_eq!(calls.finish_all()[0].1, Ok(serde_json::json!({"path": "a.rs"})));
```

## Mapping rules

- Each `delta.tool_calls[i]` chunk → `ToolCallDelta { index, id,
  function.name, function.arguments }`; `id`/`name`/`arguments` fragments
  concatenate.
- The legacy single-call `delta.function_call` maps to index `0` (no id;
  in real streams it never appears alongside `tool_calls`) — still emitted
  by OpenAI-compatible providers, supported deliberately.
- `content`, `role`, `refusal`, `audio` are ignored.

OpenAI has no per-call completion marker: call `finish_all()` when the
stream ends (`finish_reason`), or `finish_call(index)` per call.

Only the `chat-completion-types` feature of `async-openai` is enabled —
no HTTP stack is pulled in.

## Install

```toml
[dependencies]
deltajson-openai = "0.1"
```

Works with any `deltajson 0.6`. MSRV: Rust 1.88.

[docs.rs](https://docs.rs/deltajson-openai) ·
[GitHub](https://github.com/dz3ai/deltajson) · MIT OR Apache-2.0.
