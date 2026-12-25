//! Allocation-counting probe: borrowed `event_refs` vs owned `drain_events`.
//!
//! This test binary installs a counting global allocator, so it is
//! intentionally its own crate target. Numbers feed the A2 (arena)
//! go/no-go decision recorded in BENCHMARKS.md.

use deltajson::Parser;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

static ALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(new_size.saturating_sub(layout.size()), Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static A: Counting = Counting;

fn sample_doc() -> String {
    let mut doc = String::from("{\"files\":[");
    for i in 0..40 {
        doc.push_str(&format!(
            "{{\"path\":\"src/module_{i}/lib.rs\",\"lines\":{i}}},"
        ));
    }
    doc.pop();
    doc.push_str("],\"total\":40}");
    doc
}

fn snapshot_counts<T>(f: impl FnOnce() -> T) -> (usize, usize, T) {
    ALLOC_CALLS.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
    let t = f();
    (
        ALLOC_CALLS.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
        t,
    )
}

#[test]
fn borrowed_view_allocates_no_more_than_drain() {
    let doc = sample_doc();
    let bytes = doc.as_bytes();

    let (refs_calls, refs_bytes, ()) = snapshot_counts(|| {
        let mut p = Parser::new();
        for chunk in bytes.chunks(16) {
            p.feed(chunk);
            for r in p.event_refs() {
                std::hint::black_box(r);
            }
        }
        let _ = p.finish();
    });
    let (drain_calls, drain_bytes, ()) = snapshot_counts(|| {
        let mut p = Parser::new();
        for chunk in bytes.chunks(16) {
            p.feed(chunk);
            for e in p.drain_events() {
                std::hint::black_box(e);
            }
        }
        let _ = p.finish();
    });

    println!("event_refs: {refs_calls} allocs / {refs_bytes} bytes");
    println!("drain_events: {drain_calls} allocs / {drain_bytes} bytes");
    // Both paths parse identically; the borrowed view must not allocate
    // MORE than the owned drain. (Loose bound on purpose — the point is
    // the recorded numbers, not a hard ratio across platforms.)
    assert!(
        refs_calls <= drain_calls,
        "borrowed view must not allocate more calls than drain"
    );
    assert!(
        refs_bytes <= drain_bytes,
        "borrowed view must not allocate more bytes than drain"
    );
}
