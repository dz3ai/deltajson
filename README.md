# deltajson

**The streaming JSON parser for LLM tool calls — never fails.**

LLM tool-call arguments arrive as **streaming deltas**: at any instant the
JSON you've seen is syntactically incomplete — unclosed strings, unbalanced
brackets, a number that might grow a fraction. Conventional parsers reject
that. deltajson parses it.

```rust
use deltajson::Parser;

let mut p = Parser::new();
// Chunks may split anywhere: mid-character, mid-`\uXXXX`, mid-number.
p.feed(b"{\"files\": [\"a.rs\", \"b.rs\"");
// Live snapshot mid-stream — open containers auto-close, in-progress
// scalars are dropped (they could still grow):
assert_eq!(
    p.snapshot(),
    serde_json::json!({"files": ["a.rs", "b.rs"]})
);
p.feed(b"]}");
assert!(p.is_complete());
// Strict at the end: exactly one complete, valid JSON document.
assert_eq!(
    p.finish().unwrap(),
    serde_json::json!({"files": ["a.rs", "b.rs"]})
);
```

## Why

Agent harnesses need three things at the model→tool boundary, and no
existing crate combines them:

1. **Incremental** — feed byte chunks, no re-parsing (O(n) per document,
   not O(n²) in chunk count).
2. **Never fails** — `feed` cannot error and cannot panic on any input
   (`#![forbid(unsafe_code)]`); only `finish` can return an error.
3. **serde-compatible** — snapshots and finished values are
   `serde_json::Value`.

## API (v0.1)

| Method | What it does |
|---|---|
| `Parser::new()` / `with_max_depth(n)` | depth limit defaults to 512 |
| `feed(&[u8])` | consume the next chunk; never fails |
| `snapshot() -> Value` | best-effort complete value so far |
| `is_complete() -> bool` | a full top-level value has arrived |
| `finish() -> Result<Value, FinishError>` | strict end-of-stream check |
| `reset()` | discard a half-stream and reuse the parser |
| `drain_events() -> Drain<'_, Event>` | borrow-drain the parsing event stream |

Snapshot rules: open containers close with the content seen so far; a pair
whose value never completed is dropped (no placeholders); duplicate keys:
last wins (serde_json semantics).

## Events

`Parser::drain_events` exposes the parse event stream (stable API since
0.2.0): `ObjectStart/ObjectKey/ObjectEnd/ArrayStart/ArrayEnd/StringChunk/
StringDone/NumberDone/BoolDone/NullDone/Truncated`.

```rust
use deltajson::{Event, Parser};

let mut p = Parser::new();
for chunk in br#"{\"command\": \"rg\"}"#.chunks(6) {
    p.feed(chunk);
    for event in p.drain_events() {
        if let Event::StringDone(v) = event {
            println!("value complete: {v:?}"); // fire tools here, live
        }
    }
}
```

Semantics that matter to consumers:

- `StringDone == concat(StringChunk)` always — chunks are decoded (escapes,
  WHATWG surrogate pairing, lone surrogates → `U+FFFD`).
- `NumberDone` carries the raw text; a number still *pending* when
  `finish()` is called is carried by the returned `Value`, not by events.
- `Truncated` fires exactly once when parsing stops normally
  (`"depth"/"syntax"/"multiple"/"trailing"`); **no events follow it**.
- Memory contract: events accumulate between drains — call
  `drain_events()` after each feed on large streams. `reset()` drops
  undrained events.

See `examples/speculative.rs` for the dispatch-before-stream-end pattern.

## Performance

Against the naive "accumulate + re-parse per chunk" baseline
(`BENCHMARKS.md`): **19.7×** faster at 7-byte chunks, **11.7×** at 32 KiB
chunks (~7 GiB/s single-core steady state).

## Correctness

- Property tests: any valid JSON × any chunk split ≡ `serde_json`
  (1M+ cases in release checks).
- Differential tests: mid-stream snapshots ≡ an independent
  close-the-prefix oracle.
- Fuzzing: arbitrary bytes → feed/snapshot/finish, no panic/hang/OOM.
- JSONTestSuite: all `y_*` accepted (≡ serde_json), all `n_*` rejected.

## Roadmap

- **v0.2** — stable public event stream (`ObjectKey`, `StringChunk`, …)
  for token-level UI rendering and speculative tool dispatch.
- **v0.3** — provider adapters (`async-openai`, MCP `rmcp`, Anthropic
  delta formats) as separate crates.
- Later — PyO3 bindings (the Python agent ecosystem deserves this too).

## License

MIT OR Apache-2.0.
