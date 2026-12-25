# Benchmarks

`cargo bench` (criterion, local run 2026-12-23, Ryzen AI Max+ 395, release).
Baseline = naive streaming: accumulate the whole string and re-run
`serde_json::from_str` after every chunk — the pattern most hand-rolled
agent harnesses use today.

| Scenario | naive reparse | deltajson | speed-up |
|---|---|---|---|
| A: 1.1 KB doc, 7-byte chunks (~160 chunks) | 3.29 ms (776 KiB/s) | 0.167 ms (14.9 MiB/s) | **19.7×** |
| B: 1 MB doc, 32 KiB chunks (32 chunks) | 3.63 ms (617 MiB/s) | 0.311 ms (**7.0 GiB/s**) | **11.7×** |

Scenario A shows the asymptotic gap: naive cost grows O(n²) with chunk
count (re-parses the whole prefix each time), deltajson is single-pass
O(n). Scenario B shows steady-state throughput at realistic chunk sizes.

Run `cargo bench` to reproduce; numbers vary by machine but the ratio holds.

## Allocation profile (v0.3 probe)

Counting-allocator probe (`cargo test --test allocs`, 1.1 KB doc × 16-byte
chunks, ~190 chunks): both consumption paths allocate **identically — 974
calls / 72 KB**. Allocations scale with *event count* (each event owns a
small `String`), not with stream bytes. The borrowed `event_refs` view adds
zero extra allocations on top.

Consequence for the arena design (A2): a byte-arena would collapse ~5
allocs/chunk into near-zero, but wall-clock parity between `event_refs` and
`drain_events` (47 µs vs 48 µs on the consumption bench) suggests the gain
is in allocator pressure, not steady-state throughput. Deferred until a
workload demonstrates allocator pressure as a bottleneck.
