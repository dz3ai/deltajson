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
