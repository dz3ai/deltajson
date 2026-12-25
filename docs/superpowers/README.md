# Design Records (ADR)

This folder holds the semantic decision records for deltajson — the "why"
behind parsing behaviors that are frozen by semver (e.g. surrogate pairing
rules, poisoned-stream semantics, `Truncated` exactly-once,
`StringDone == concat(chunks)`).

Implementation plans and task choreography are intentionally not kept here;
the git history is the record. Current records:

- [`2026-12-21-partial-json-stream-design.md`](specs/2026-12-21-partial-json-stream-design.md) — v0.1 core semantics
- [`2026-12-24-v0.2-events-design.md`](specs/2026-12-24-v0.2-events-design.md) — v0.2 public event stream
