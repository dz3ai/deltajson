#![no_main]

use libfuzzer_sys::fuzz_target;

/// Arbitrary bytes → feed in pseudo-random small chunks (mimicking LLM
/// deltas), interleave snapshots, finish. Invariant: never panics, never
/// hangs, never OOMs. Depth cap keeps pathological nesting bounded.
fuzz_target!(|data: &[u8]| {
    let mut p = deltajson::Parser::new();
    let mut chunk = 3usize;
    for part in data.chunks(chunk.max(1)) {
        p.feed(part);
        chunk = chunk % 9 + 3;
        if chunk % 2 == 0 {
            let _ = p.snapshot();
        }
    }
    let _ = p.finish();
});
