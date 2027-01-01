# Changelog

## deltajson 0.6.2 — 2027-01-01

### Packaging
- The crate now ships a README (`deltajson/README.md`, declared via
  `readme`): the crates.io page had been empty since 0.1.0 because the
  workspace-level README lives outside the published package root.
- No API changes.

## deltajson-tui 0.1.4 / deltajson-openai 0.1.2 / deltajson-anthropic 0.1.2 — 2027-01-01

### Packaging
- Same README fix for the adapter and tui crates: each now ships its own
  README (`readme = "README.md"`), so the crates.io pages render usage,
  examples, and links. No API changes; they still target `deltajson 0.6`.

## deltajson 0.6.1 — 2027-01-01

### Documentation
- Doc examples for the parts that needed them: crate root (feed →
  snapshot → finish), `ToolCallStream` (interleaved multi-call fragments),
  `SnapshotDiagnostics` (dropped pairs + `PoisonKind`). Doctests run in CI,
  so the examples stay honest. Adapters already had crate-level examples.
- No API changes; 0.6.1 is a docs-only release.

## deltajson-tui 0.1.3 — 2027-01-01

### Fixed
- `djdb --help` / `-h` printed a usage page; `--version` / `-V` prints the
  version. Previously any unrecognized argument was treated as a filename
  and panicked (`cannot read --help: No such file or directory`).
- Running with no input argument now exits 2 with a one-line hint instead
  of panicking.

### Other
- Depends on `deltajson 0.6` (unchanged from 0.1.2; version bump only to
  ship the CLI fix).

## deltajson 0.6.0 — 2027-01-01

**Poison kind in snapshot diagnostics.**

### Added
- `deltajson::PoisonKind` — `MultipleTopLevel` / `Trailing` / `Syntax`.
  Depth-cap truncation is not a poison: it stays on
  `SnapshotDiagnostics::depth_capped`.
- `SnapshotDiagnostics::poison: Option<PoisonKind>` — why the stream is no
  longer parsing normally (if it is not a depth cap). Available on every
  snapshot, including the frozen per-call diagnostics of
  `ToolCallStream::snapshot_with_diagnostics`.

### Breaking
- `SnapshotDiagnostics` gains a field: exhaustive struct literals outside
  the crate need `poison: None` (or `..Default::default()`). Bumped 0.5
  → 0.6.0; `deltajson-tui 0.1.2` and both adapters (`0.1.1`) now depend
  on `deltajson 0.6`.

## deltajson 0.5.0 — 2026-12-26

**Streaming tool-call accumulator + provider adapters.**

### Added
- `deltajson::calls::ToolCallStream` — provider-agnostic accumulator that
  routes tool-call fragments by index to a per-call `Parser`:
  `feed_delta(ToolCallDelta { index, id, name, arguments })`,
  `calls()/call(index)` views, `snapshot(index)`,
  `snapshot_with_diagnostics(index)`, `finish_call(index)` (idempotent,
  caches outcomes), `finish_all()` (all known calls, index order, including
  already-finalized ones), `is_finished(index)`.
  `id`/`name` fragments concatenate; a call that never streamed non-empty
  arguments finalizes as `{}`; feeding a finished call is ignored.
- `deltajson-openai 0.1.0` — `ToolCallStreamExt::feed_openai_delta` for
  `async-openai` 0.43 `ChatCompletionStreamResponseDelta` (`tool_calls`
  chunks by index + legacy `function_call` → index 0).
- `deltajson-anthropic 0.1.0` — `AnthropicEvent` serde wire types
  (`content_block_start/delta/stop`, `#[serde(other)] Other`) and
  `feed_anthropic_event`: `tool_use` start registers id/name,
  `input_json_delta.partial_json` feeds arguments, `content_block_stop`
  auto-finalizes the call.

### Unchanged
- Core deps stay at `serde_json` only; existing APIs of deltajson 0.4 are
  unchanged. deltajson-tui now depends on deltajson 0.5.0.

## deltajson 0.4.0 — 2026-12-25

**Snapshot diagnostics + workspace split.**

### Added
- `deltajson::SnapshotDiagnostics` + `Parser::snapshot_with_diagnostics()` —
  dot-paths of object pairs dropped for incompleteness (`"$.b"`), whether the
  depth cap fired, and the path of any keyless scalar still mid-parse
  (`"$[i]"`). Paths are display aids, joined verbatim without escaping.
- Repository is now a Cargo workspace; `deltajson-tui` (see below) is a
  member.

### Changed
- Nothing behavioral: `snapshot()` keeps its exact 0.3 semantics.

## deltajson-tui 0.1.1 (`djdb`) — 2026-12-26

- Dependency fix: `deltajson` requirement bumped to `^0.5.0` (0.1.0 still
  pinned `^0.4.0`, so `cargo install deltajson-tui` kept pulling the older
  core). No code changes.

## deltajson-tui 0.1.0 (`djdb`) — 2026-12-25

**Interactive debugger for deltajson streaming parses** — ratatui TUI,
three panes (event batch / snapshot with diagnostics markers / status),
stepping controls (`n`, `N`, `space` auto-play, `r` reset, `q` quit),
input from file / stdin / built-in sample, `--chunk-size` control.
See the README in `deltajson-tui/`.

## deltajson 0.3.0 — 2026-12-25

**Borrowed event view — memory flat by construction.**

### Added
- `deltajson::EventRef<'a>` — borrowed projection of `Event` (`&str` items),
  with `Event::as_ref()`.
- `Parser::event_refs(&self) -> EventRefs<'_>` — zero-copy view of the
  current event batch.
- `Parser::stop_reason(&self) -> Option<&'static str>` — durable query for
  why parsing stopped (`"depth"/"syntax"/"multiple"/"trailing"`), any time.
- Allocation-counting probe (`tests/allocs.rs`): borrowed view allocates
  identically to owned drain; allocations scale with event count (see
  BENCHMARKS.md — the arena follow-up stays deferred with data).

### Changed — batch semantics
- **Each `feed()` starts a fresh event batch** (the previous batch is
  cleared). "Events belong to the most recent feed": memory is flat without
  draining; `drain_events()` now returns the *current* batch and "drain
  after every feed" is optional rather than required. Consumers who
  accumulated across feeds should collect per batch.
- `examples/ui_poll.rs` switched to `event_refs`.

### Fixed
- Key-path lone high surrogates now decode to `U+FFFD` in `ObjectKey`
  (previously silently dropped) and the final chunk of a string now always
  carries inserted `U+FFFD`s — `StringDone == concat(chunks)` holds under
  observer semantics.

## deltajson 0.2.0 — 2026-12-24

**The event stream goes public.**

### Added
- `deltajson::Event` — the parsing event stream is now a public, semver-guaranteed
  API: `ObjectStart/ObjectKey/ObjectEnd/ArrayStart/ArrayEnd/StringChunk/StringDone/
  NumberDone/BoolDone/NullDone/Truncated`.
- `Parser::drain_events(&mut self) -> std::vec::Drain<'_, Event>` — borrow-drain:
  iterating yields each event once and removes it, keeping memory flat between
  drains. Recommended pattern on large streams: drain after every feed.
- `examples/speculative.rs` — the speculative-dispatch consumer pattern
  (fire a tool as soon as its required keys complete, don't wait for the stream).
- README "Events" section with full semantics.

### Fixed
- Lone high surrogates in object **keys** now decode to `U+FFFD` (they were
  silently dropped before).
- `StringDone == concat(StringChunk)` now holds unconditionally — including
  `U+FFFD` insertions, decoded escapes, and chunk boundaries. (Previously the
  final chunk could miss an inserted `U+FFFD`.)

### Changed
- Events are now collected by default (they are the API); drain regularly —
  `reset()` drops undrained events.

## deltajson 0.1.0 — 2026-12-23

Initial release: never-fail streaming partial-JSON parsing
(`feed`/`snapshot`/`finish`/`reset`), incremental UTF-8 buffering, WHATWG
surrogate semantics, depth cap, strict finish, 1M-case property differential
vs serde_json, JSONTestSuite 283 fixtures, fuzz-clean, 19.7× faster than
naive accumulate-and-reparse at small chunk sizes.
