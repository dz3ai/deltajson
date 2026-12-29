# Parsing half-finished JSON: the gnarly details of streaming LLM tool calls

*Draft — target venue: r/rust (text post, Rust-centered with a library as context). Not a release announcement.*

When an LLM agent calls a tool, the arguments don't arrive as JSON. They
arrive as a stream of deltas from a tokenizer: five, six, ten characters at
a time, split at arbitrary byte boundaries. At any instant mid-stream, what
your harness holds looks like this:

```
{"path": "src/ma
```

An unclosed string. Unbalanced brackets. A number that might still grow a
fraction. Semantically it's "a JSON object, 60% materialized" — but
syntactically it is garbage, and every conventional parser will tell you so
before throwing the whole thing away.

The pattern most harnesses fall back on is: accumulate the whole string,
try to parse after every chunk, swallow the error, retry. It works. It's
also quadratic in chunk count, and it means the user staring at your agent
UI sees nothing until the model stops talking.

Over the past week I built a small Rust library to handle this input
properly, and the interesting part wasn't the parsing — it was deciding
what "incomplete" should *mean*, dozens of times, for dozens of input
classes. This post is about those decisions. The library
([deltajson](https://github.com/dz3ai/deltajson)) is the context; the
problems are the point.

## Contract first

Before touching a parser, write the contract:

1. **`feed(&[u8])` cannot fail and cannot panic.** Not "doesn't error on
   well-formed input" — cannot fail, on any bytes, ever. Malformed input
   gets defined semantics, not an error.
2. **`snapshot() -> Value`** returns the best-effort complete value for
   everything seen so far. Open containers close themselves. A pair whose
   value never arrived is *dropped* — never fabricated with a placeholder.
3. **`finish()`** is the only fallible operation: it demands exactly one
   complete, valid JSON document.

Rule 1 sounds like marketing until you try to honor it. It means every
malformed input needs *defined* semantics, because "undefined behavior on
bad input" and "panic on adversarial input" are just failures you haven't
fuzzed yet.

## Gnarly detail #1: chunks split *everything*

A 4-byte emoji can arrive as `[F0, 9F]` ... `[98, 80]`. A `\uXXXX` escape
can arrive as `\`, `u0`, `0 4`, `2 d`. A number can arrive as `1`, `2e`,
`-5`. Each of these needs its own sub-state machine — multi-byte UTF-8
buffering, escape accumulation, surrogate-pair pending — and the states
compose: you can be *inside a string, inside an escape, inside a number*,
while three levels of brackets are open.

The save for UTF-8 is that Rust's `Utf8Error` already implements the
Unicode "maximal subpart" rule: `valid_up_to()` tells you how much is
valid, `error_len()` distinguishes "invalid, skip one replacement char"
from "incomplete, keep buffering". One subtlety: for `E0 80`, std reports
*two* separate invalid sequences — `E0` (its continuation range is
`A0..BF`, and `0x80` is below it) and then the stray `0x80`. Two
replacement chars is the WHATWG-correct answer even though it *feels* like
one broken sequence. When in doubt, match the browsers.

## Gnarly detail #2: what does "incomplete" mean for each scalar?

The snapshot contract says: open containers close themselves, incomplete
scalars are dropped, nothing is fabricated. That sentence hides a dozen
decisions:

- `{"a": 1, "b": "tw` → `{"a": 1}`. The value of `b` is mid-string: the
  whole pair drops. Fabricating `{"a":1,"b":""}` would be a *lie* — the
  model never committed to an empty string.
- `{"a": 1.` → `{}`. The number `1.` might become `1.5`. Drop the pair.
- `{"ke` → `{}`. Even the key was never finished.
- A lone high surrogate at string close → one `U+FFFD` at the end. The
  *value* is still dropped if the string was unclosed; the FFFD only shows
  up in completed content.

The consistent principle: **the parser never guesses what the model was
about to say.** Every "incomplete" means "show what's confirmed, hide the
rest." For a UI that renders tool arguments live, this is the difference
between showing `src/ma` (as confirmed prefix, via events) and showing a
fabricated `src/ma` that mutates into `src/main.rs` (as a fake completed
value).

## Gnarly detail #3: structural errors freeze the stream

Prefix truncation (stream just... stops) and *structural garbage* (the
model emitted `{"a": 1 "b"` — missing comma) are different failures and
need different semantics:

- **Truncation** is recoverable context: the harness may retry, the user
  may regenerate. `finish()` reports `UnexpectedEnd`.
- **Structural errors** poison the stream: the parser freezes at its last
  valid state, consumes and discards everything after, and `finish()`
  reports `InvalidSyntax`. The snapshot stays available — it's the frozen
  last-good state.

And when parsing stops for *any* reason, the event stream emits exactly one
`Truncated(reason)` event — `depth`, `syntax`, `multiple`, or `trailing` —
and nothing after it. "Exactly once" seems obvious until you implement a
state machine where three different code paths can poison the same stream:
it took a code review to catch that the depth-cap path double-emitted.

## Gnarly detail #4: the invariant you can actually promise

The event stream yields `StringChunk`s as string content decodes and a
`StringDone` when the string closes. The promised invariant is:

> `StringDone == concat(StringChunk)` — unconditionally.

That means every insertion — decoded escapes, paired surrogates, FFFD for
lone ones — must land in *both* the accumulator and the pending-chunk
buffer. We found three separate code paths where it landed in only one
(they had different lifetimes). The fix pattern was mechanical, but the
invariant is what makes the API trustworthy: a UI that renders chunks and
a harness that reads `StringDone` cannot disagree about what the model
said.

One honest caveat, documented rather than hidden: batch semantics (each
`feed` starts a fresh event batch) means the invariant holds for a
consumer that *processes every batch*. If you skip batches, you skipped
chunks — that's on you, and `StringDone` still carries the authoritative
full string.

## Gnarly detail #5: adversarial input is a resource problem

"Never panics on any input" plus "arbitrary nesting" is a stack-overflow
generator. The fix is a depth cap (default 512, configurable): content
beyond the cap is consumed and *discarded*, one `Truncated("depth")` event
fires, and `finish()` reports `DepthLimitExceeded`. The parsing loop is
iterative with an explicit stack — no recursion anywhere.

## How we convinced ourselves it's correct

- **2M+ property-test cases** (two properties, 1M cases each): generate any JSON document, split it at any
  char boundaries into any number of chunks, feed, and assert `finish()`
  equals `serde_json::from_str` on the original. Every failure is a real
  differential bug.
- **An independent oracle for snapshots**: a second, deliberately different
  implementation of the close-the-prefix rules; property tests assert the
  library's mid-stream snapshot equals the oracle's on every prefix.
- **JSONTestSuite**: all 283 vendored fixtures — every `y_*` accepted with
  a value identical to serde_json, every `n_*` rejected.
- **Fuzzing**: arbitrary bytes into feed/snapshot/finish; no panic, no
  hang, no OOM.
- **Allocation probes**: a counting global allocator measured where the
  allocations actually live (spoiler: they scale with event count, which
  justified deferring the byte-arena optimization).

The oracle matters more than it sounds. Property tests against serde_json
only cover *valid* documents; the mid-stream snapshot contract is a
separate spec, and testing it against your own implementation is
circular. The second implementation caught two semantic bugs the first
week.

## Numbers

| | |
|---|---|
| vs naive accumulate-and-reparse | 11.7× (32 KiB chunks), 19.7× (7-byte chunks) |
| Steady-state throughput | ~7 GiB/s single-core |
| Property differential | 2M+ cases green (two properties × 1M) |
| JSONTestSuite | 283 fixtures, y_≡serde_json, n_ all rejected |
| Fuzzing | 400k+ execs, no panic/hang/OOM |
| Unsafe code | `#![forbid(unsafe_code)]` |

## If you're building an agent harness

The library is [deltajson on crates.io](https://crates.io/crates/deltajson)
(docs at [docs.rs](https://docs.rs/deltajson), source and design records on
[GitHub](https://github.com/dz3ai/deltajson)). The three-API surface is
small: `feed`, `snapshot`, `finish` — plus an event stream if you want to
render arguments live or dispatch tools before the model stops.

Even if you don't use it: the discipline of writing the contract *before*
the parser — deciding, for every input class, what "incomplete" means —
will transfer to whatever you end up using.
EOF
git add blog && git commit -q -m "blog(draft): parsing half-finished JSON — gnarly details article (r/rust, next week)" && git push origin main 2>&1 | tail -1