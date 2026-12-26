# deltajson v0.4: snapshot diagnostics + djdb, a TUI debugger for streaming JSON

*2026-12-25 · deltajson 0.4.0 · [crates.io](https://crates.io/crates/deltajson) · [docs.rs](https://docs.rs/deltajson) · [GitHub](https://github.com/dz3ai/deltajson)*

Two releases in two days: **v0.3.0** made the borrowed event view public
(`event_refs()`, batch semantics), and **v0.4.0** closes the loop with two
things: *diagnostics* for the parts of a half-finished document that
`snapshot()` intentionally hides, and a debugger to watch all of it happen.

## Snapshot diagnostics

`snapshot()` gives the best-effort complete value — and by design it is
quiet about what it dropped. v0.4 adds the loud version:

```rust
let (value, diag) = p.snapshot_with_diagnostics();
// diag.dropped_pairs == ["$.b"]      <- object pairs whose value never arrived
// diag.depth_capped == true          <- nesting cap fired
// diag.pending_scalar == Some("$[1]") <- a keyless scalar still mid-parse
```

The dot-paths are display aids (joined verbatim, no escaping) — the TUI
recomputes markers from its own fold rather than reverse-parsing strings.

## djdb — step through a stream, chunk by chunk

```bash
cargo install deltajson-tui
djdb --sample
```

Three panes: the **event batch** (what the last `feed` emitted), the
**snapshot tree with diagnostics markers**, and a status bar (`stop_reason`,
progress, completion). Controls: `n` next chunk, `N` next ten, `space`
auto-play (stops at stream end), `r` reset and replay, `q` quit.

The interesting design constraint: `finish()` consumes the parser, so the
debugger *auto-finishes* once at the end of the stream — pending scalars
surface in the finish outcome text, while the snapshot pane stays at its
pre-finish best-effort view. Both truths, visible.

## Allocation data, honestly

A counting-allocator probe showed the borrowed `event_refs` view allocates
*identically* to owned `drain_events`, and that allocations scale with
event count rather than stream bytes — exactly the evidence needed to
defer the byte-arena optimization instead of building it on vibes.

## Try it

```toml
[dependencies]
deltajson = "0.4"
```

```bash
cargo install deltajson-tui
djdb --sample
```
