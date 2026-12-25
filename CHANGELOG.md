# Changelog

## 0.2.0 — 2026-12-24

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

## 0.1.0 — 2026-12-23

Initial release: never-fail streaming partial-JSON parsing
(`feed`/`snapshot`/`finish`/`reset`), incremental UTF-8 buffering, WHATWG
surrogate semantics, depth cap, strict finish, 1M-case property differential
vs serde_json, JSONTestSuite 283 fixtures, fuzz-clean, 19.7× faster than
naive accumulate-and-reparse at small chunk sizes.
