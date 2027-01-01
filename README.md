# deltajson

English | [简体中文](README.zh-CN.md)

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
| `drain_events() -> Drain<'_, Event>` | take the current event batch as owned values |
| `event_refs() -> EventRefs<'_, _>` | borrow the current batch, zero-copy (`EventRef<'_>` items) |
| `stop_reason() -> Option<&'static str>` | why parsing stopped (`"depth"/"syntax"/"multiple"/"trailing"`), any time |

Snapshot rules: open containers close with the content seen so far; a pair
whose value never completed is dropped (no placeholders); duplicate keys:
last wins (serde_json semantics).

## Workspace

This repository is a Cargo workspace:

- **`deltajson/`** — the core crate (this README's subject)
- **`deltajson-tui/`** — `djdb`, an interactive TUI debugger: step through a
  stream chunk by chunk, watch the event batch and the live snapshot (with
  diagnostics markers for dropped pairs / depth caps / pending scalars)

```bash
cargo install deltajson-tui
djdb --sample            # built-in sample document
djdb stream.jsonl --chunk-size 32
```

Keys: `n` next chunk · `N` next 10 · `space` auto-play · `r` reset · `q` quit.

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

**Batch semantics (0.3.0):** events belong to the most recent feed — each
`feed()` starts a fresh batch, so memory is flat *by construction*. Two
views of the same batch:

- `event_refs()` — borrowed, zero-copy (`EventRef<'_>`, `&str` items)
- `drain_events()` — owned (`Event`, moved out)

`StringDone` always carries the complete decoded value; `StringChunk`s are
the newly-seen text per feed. A consumer that processes every batch observes
`concat(chunks) == StringDone` (escapes decoded, WHATWG surrogate pairing,
lone surrogates → `U+FFFD`). A number still *pending* when `finish()` is
called is carried by the returned `Value`, not by events. `Truncated` fires
exactly once when parsing stops normally (`"depth"/"syntax"/"multiple"/
"trailing"`); no events follow it — query `stop_reason()` at any time
instead. `reset()` drops the current batch.

More examples: `speculative.rs` (dispatch-before-stream-end),
`agent_session.rs` (a three-scene animated agent-session demo covering the
whole API), `ui_poll.rs`, `chunked.rs`, `async_tokio.rs`.

## Provider adapters

Two thin crates bridge popular LLM streaming APIs into the accumulator —
no glue code, no HTTP stack:

```toml
# OpenAI (async-openai)
deltajson-openai = "0.1"
# Anthropic SSE events (serde wire types, no SDK dependency)
deltajson-anthropic = "0.1"
```

**OpenAI** — feed each streamed delta; `id`/`name`/`arguments` fragments
route by call `index` (plus the legacy `function_call` field):

```rust
use deltajson::calls::ToolCallStream;
use deltajson_openai::ToolCallStreamExt;

let mut calls = ToolCallStream::new();
for chunk in stream {
    for choice in &chunk.choices {
        calls.feed_openai_delta(&choice.delta);
    }
}
// OpenAI has no per-call completion marker — finalize at stream end:
let results = calls.finish_all(); // Vec<(u32, Result<Value, FinishError>)>
```

**Anthropic** — deserialize each SSE `data:` payload into `AnthropicEvent`
and feed it; `content_block_stop` finalizes the call automatically:

```rust
use deltajson::calls::ToolCallStream;
use deltajson_anthropic::{AnthropicEvent, ToolCallStreamExt};

let mut calls = ToolCallStream::new();
for data in sse_data_payloads {
    let event = AnthropicEvent::from_json(data)?;
    calls.feed_anthropic_event(&event);
    // live: calls.snapshot(index) / calls.snapshot_with_diagnostics(index)
}
let results = calls.finish_all();
```

Speculative dispatch works mid-stream: `calls.snapshot(index)` returns the
best-effort arguments value for a call at any point, and
`snapshot_with_diagnostics` reports dropped pairs / pending scalars /
depth caps per call. A tool call that never streamed any non-empty
arguments finalizes as `{}` (no-argument tool call).

## Blog

Release notes and engineering write-ups live on my site:
**[dz3ai.github.io → deltajson posts](https://dz3ai.github.io/blog/)** (or
browse the markdown in [`blog/`](blog/)). Releases are posted there with
the `deltajson` project tag.

## Performance

Against the naive "accumulate + re-parse per chunk" baseline
(`BENCHMARKS.md`): **19.7×** faster at 7-byte chunks, **11.7×** at 32 KiB
chunks (~7 GiB/s single-core steady state).

## Correctness

- Property tests: any valid JSON × any chunk split ≡ `serde_json`
  (two properties, 1M cases each in release checks — 2M+ cases).
- Differential tests: mid-stream snapshots ≡ an independent
  close-the-prefix oracle.
- Fuzzing: arbitrary bytes → feed/snapshot/finish, no panic/hang/OOM.
- JSONTestSuite: all `y_*` accepted (≡ serde_json), all `n_*` rejected.

## Roadmap

Shipped:

- **0.1** — never-fail streaming parser: `feed`/`snapshot`/`finish`,
  incremental UTF-8 buffering, WHATWG surrogate semantics, depth cap.
- **0.2** — stable public event stream (`ObjectKey`, `StringChunk`, …) for
  token-level UI rendering and speculative tool dispatch.
- **0.3** — borrowed event view (`event_refs`, `EventRef`), batch semantics
  (each `feed` starts a fresh batch), `stop_reason()`.
- **0.4** — `snapshot_with_diagnostics()` (`dropped_pairs`, `depth_capped`,
  `pending_scalar`), Cargo workspace, and `djdb` — the ratatui TUI debugger
  in `deltajson-tui` (`cargo install deltajson-tui`).
- **0.5** — `deltajson::calls::ToolCallStream` (indexed multi-call
  accumulator) + adapters: `deltajson-openai` (async-openai) and
  `deltajson-anthropic` (Anthropic SSE wire types).
- **0.6** — `SnapshotDiagnostics::poison` (`PoisonKind`: syntax /
  multiple top-level / trailing) — snapshots now say *why* a stream is
  no longer parsing normally.

Next (candidates, not yet committed):

- **rmcp adapter** — MCP bridge, only when a real request lands.
- **djdb phase 2** — replay files (`.jsonl` chunks), watch/breakpoints.
- **PyO3 bindings** — a Python package for the Python agent ecosystem.
- **arena** — byte-arena zero-copy events, only if allocator-pressure
  measurements justify it (see BENCHMARKS.md).

## Releasing

Release steps are in [RELEASING.md](RELEASING.md). Hard gate: **CI must be
green on the commit being tagged before any `v0.x` tag is created or pushed**
(`scripts/release-check.sh` enforces this locally).

## License

MIT OR Apache-2.0.
