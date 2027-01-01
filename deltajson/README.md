# deltajson

**The streaming JSON parser for LLM tool calls — never fails.**

LLM tool-call arguments arrive as streaming deltas: at any instant the JSON
seen so far is syntactically incomplete (unclosed strings, unbalanced
brackets). Conventional parsers reject that; deltajson parses it.

```rust
use deltajson::Parser;

let mut p = Parser::new();
p.feed(br#"{"path": "src/main.rs", "li"#);
// Mid-stream snapshot: completed members are visible, the member still
// being written is dropped rather than guessed:
assert_eq!(p.snapshot(), serde_json::json!({"path": "src/main.rs"}));
p.feed(br#"nes": 120}"#);
assert_eq!(
    p.finish().unwrap(),
    serde_json::json!({"path": "src/main.rs", "lines": 120})
);
```

## Highlights

- **`feed(&[u8])` never fails and never panics**
  (`#![forbid(unsafe_code)]`) — chunk boundaries may split multi-byte
  UTF-8 characters, `\uXXXX` escapes, or surrogate pairs.
- **`snapshot()`** — best-effort complete value for any prefix; open
  containers are closed, incomplete members are dropped, never invented.
  `snapshot_with_diagnostics()` adds `dropped_pairs`, `pending_scalar`,
  `depth_capped`, and `poison` (`PoisonKind`: `Syntax` / `MultipleTopLevel`
  / `Trailing`) — *why* the stream stopped parsing normally.
- **`finish()`** — strict validation of exactly one complete document.
- **`ToolCallStream`** (`calls` module) — provider-agnostic accumulator
  that routes streamed tool-call fragments by call index; see the
  [`deltajson-openai`](https://crates.io/crates/deltajson-openai) and
  [`deltajson-anthropic`](https://crates.io/crates/deltajson-anthropic)
  adapters, or [`deltajson-tui`](https://crates.io/crates/deltajson-tui)
  (`djdb`) to debug parses interactively.
- **Event stream** (`events` module) — token-level events for UI rendering
  and speculative tool dispatch.

Dependencies: `serde_json` only.

## Install

```toml
[dependencies]
deltajson = "0.6"
```

MSRV: Rust 1.88.

## Links

- [docs.rs/deltajson](https://docs.rs/deltajson)
- [GitHub](https://github.com/dz3ai/deltajson) ·
  [Gitee mirror](https://gitee.com/devdz/deltajson)
- [Changelog](https://github.com/dz3ai/deltajson/blob/main/CHANGELOG.md)
- Blog: [v0.5 provider adapters](https://dz3ai.github.io/blog/2026/12/26/) ·
  [v0.6 poison diagnostics](https://dz3ai.github.io/blog/2027/01/01/)

MIT OR Apache-2.0.
