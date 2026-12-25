# deltajson v0.2: the event stream goes public — parsing half-finished JSON from LLM tool calls

*2026-12-24 · deltajson 0.2.0 · [crates.io](https://crates.io/crates/deltajson) · [docs](https://docs.rs/deltajson) · [GitHub](https://github.com/dz3ai/deltajson)*

## The problem: LLM tool calls stream broken JSON

When an LLM agent calls a tool, the arguments don't arrive as JSON — they
arrive as a **stream of deltas**. At any instant, what you hold looks like
this:

```json
{"path": "src/ma
```

Unclosed string. Unbalanced bracket. A number that might still grow a
fraction. Every conventional parser rejects this — so most agent harnesses
accumulate the whole string and re-parse it after every chunk. That's O(n²)
in chunk count, and it still can't show the user anything until the stream
ends.

## deltajson in one paragraph

`deltajson` is a streaming JSON parser built for exactly this input:

- **Never fails**: `feed(&[u8])` accepts arbitrary chunks — boundaries may
  split multi-byte UTF-8 characters, `\uXXXX` escapes, even the middle of a
  number. It cannot error and cannot panic (`#![forbid(unsafe_code)]`).
- **`snapshot()`**: the best-effort complete value for anything seen so far.
  Open containers close themselves; pairs whose value never arrived are
  dropped, not fabricated.
- **`finish()`**: strict end-of-stream check — exactly one complete, valid
  JSON document, or a typed error (`UnexpectedEnd`, `InvalidSyntax`,
  `DepthLimitExceeded`, …).

Verified against serde_json with 1M+ property-test cases (any document × any
chunk split), the full JSONTestSuite corpus, and fuzzing. On a 1 MB document
in 32 KiB chunks it runs at ~7 GiB/s, **11.7× faster** than the
accumulate-and-reparse baseline; at 7-byte chunks it's **19.7×**.

## What's new in 0.2: the event stream

v0.1 could tell you "the best value so far". v0.2 lets you **watch the parse
happen**:

```rust
use deltajson::{Event, Parser};

let mut p = Parser::new();
for chunk in tool_call_args_bytes.chunks(64) {
    p.feed(chunk);
    for event in p.drain_events() {
        match event {
            Event::StringChunk(s) => ui.append_arg_text(&s),
            Event::ObjectKey(k) => ui.new_field(&k),
            Event::Truncated(reason) => ui.show_stop_reason(&reason),
            _ => {}
        }
    }
}
```

`drain_events(&mut self) -> std::vec::Drain<'_, Event>` is a borrow-drain:
iterating consumes events in place, so memory stays flat — the recommended
pattern is draining after every feed.

The semantics that took the most care:

**`StringDone == concat(StringChunk)` — always.** Chunks are decoded as they
arrive: escapes resolved, surrogate pairs paired per the WHATWG decoder, lone
surrogates replaced with `U+FFFD`. That invariant survives chunk boundaries
and every FFFD insertion point, and it's locked by tests that iterate
adversarial string inputs.

**`Truncated` fires exactly once.** When parsing stops normally — depth cap,
structural syntax error, a second top-level document, or garbage after the
first — you get precisely one `Truncated(reason)` event, and nothing follows
it. (Yes, this is the bug our reviewer caught *twice* in review — the depth
path double-emitted. Exactly-once is now a named test.)

**Speculative dispatch.** The point of events isn't just pretty UIs — it's
starting work early. If the `"command"` key completes, you can fire the tool
while the model is still streaming the other arguments:

```rust
// from examples/speculative.rs
Event::StringDone(v) if last_key.as_deref() == Some("command") => {
    dispatch_now(&v); // don't wait for the stream to end
}
```

## Numbers & guarantees

| | |
|---|---|
| Throughput (1 MB, 32 KiB chunks) | ~7 GiB/s single-core |
| vs naive reparse | 11.7× (32 KiB chunks), 19.7× (7-byte chunks) |
| Property differential vs serde_json | 1M+ cases green |
| JSONTestSuite | all `y_*` accepted (≡ serde_json), all `n_*` rejected |
| Fuzzing | 400k+ execs, no panic / hang / OOM |
| Unsafe code | zero — `#![forbid(unsafe_code)]` |

One honest limitation, documented rather than hidden: a number still pending
when you call `finish()` is carried by the returned `Value`, not by events —
`finish` consumes the parser, so that final `NumberDone` has nowhere to go.

## Getting started

```toml
[dependencies]
deltajson = "0.2"
```

Docs at [docs.rs/deltajson](https://docs.rs/deltajson), examples in the repo
(`chunked.rs`, `ui_poll.rs`, `speculative.rs`), and the full design notes in
`docs/superpowers/specs/` if you want to see how the sausage is made.

Next up (v0.3 candidates): borrowed/zero-copy events, provider adapters for
`async-openai` and MCP, PyO3 bindings. Issues and PRs welcome — especially
"my agent harness does X, can deltajson cover it".
