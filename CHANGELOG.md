# Changelog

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
