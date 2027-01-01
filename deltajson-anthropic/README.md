# deltajson-anthropic

**Anthropic SSE wire types adapter for
[deltajson](https://crates.io/crates/deltajson): stream `tool_use` input
fragments block by block.**

The crate owns minimal serde wire types for the Anthropic streaming events
(`AnthropicEvent`) — no Anthropic SDK dependency. Deserialize the `data:`
payload of each SSE event and feed it:

```rust
use deltajson::calls::ToolCallStream;
use deltajson_anthropic::{AnthropicEvent, ToolCallStreamExt};

let mut calls = ToolCallStream::new();
calls.feed_anthropic_event(&AnthropicEvent::from_json(
    r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_01","name":"get_weather","input":{}}}"#,
).unwrap());
calls.feed_anthropic_event(&AnthropicEvent::from_json(
    r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"location\": \"Par"}}"#,
).unwrap());
calls.feed_anthropic_event(&AnthropicEvent::from_json(
    r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"is\"}"}}"#,
).unwrap());
calls.feed_anthropic_event(&AnthropicEvent::from_json(
    r#"{"type":"content_block_stop","index":1}"#,
).unwrap());
// content_block_stop auto-finishes the call:
assert_eq!(calls.finish_all()[0].1, Ok(serde_json::json!({"location": "Paris"})));
```

## Mapping rules

- `content_block_start` with a `tool_use` block registers the call
  (`id` + `name`).
- `input_json_delta.partial_json` fragments feed that block's arguments.
- `content_block_stop` auto-finalizes the call.
- Text blocks and unknown event types are ignored
  (`#[serde(other)]` keeps forward compatibility).

Unlike OpenAI, Anthropic marks each call's end: a fed `tool_use` block is
typically finished by the time the SSE stream ends.

## Install

```toml
[dependencies]
deltajson-anthropic = "0.1"
```

Works with any `deltajson 0.6`. MSRV: Rust 1.88.

[docs.rs](https://docs.rs/deltajson-anthropic) ·
[GitHub](https://github.com/dz3ai/deltajson) · MIT OR Apache-2.0.
