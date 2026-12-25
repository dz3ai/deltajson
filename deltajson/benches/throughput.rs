//! Criterion benches: streaming parse vs the naive "accumulate the whole
//! string and re-parse after every chunk" strategy.
//!
//! Scenario A (many small chunks) shows the asymptotic difference: the
//! naive strategy is O(n²) in chunk count, deltajson is single-pass O(n).
//! Scenario B (large document, fewer chunks) shows steady-state throughput.

use criterion::{criterion_group, criterion_main, Criterion};
use deltajson::{EventRef, Parser};
use serde_json::Value;

/// A realistic mid-size tool-call-args document (~1.1 KB).
fn sample_doc() -> String {
    let mut doc = String::from("{\"files\":[");
    for i in 0..40 {
        doc.push_str(&format!(
            "{{\"path\":\"src/module_{i}/lib.rs\",\"lines\":{i},\"head\":\"fn main() {{}}\"}},"
        ));
    }
    doc.pop(); // trailing comma
    doc.push_str("},\"total\":40,\"ok\":true}");
    doc
}

/// Naive baseline: reparse the accumulated prefix after every chunk.
fn naive(doc: &str, chunk_size: usize) {
    let bytes = doc.as_bytes();
    let mut acc = String::new();
    for chunk in bytes.chunks(chunk_size) {
        acc.push_str(&String::from_utf8_lossy(chunk));
        let _ = serde_json::from_str::<Value>(&acc); // retry on every chunk
    }
}

fn streaming(doc: &str, chunk_size: usize) {
    let mut p = Parser::new();
    for chunk in doc.as_bytes().chunks(chunk_size) {
        p.feed(chunk);
    }
    let _ = p.finish();
}

fn bench(c: &mut Criterion) {
    let doc = sample_doc();

    let mut group = c.benchmark_group("event-consumption-1KB-doc");
    group.throughput(criterion::Throughput::Bytes(doc.len() as u64));
    group.bench_function("owned-drain", |b| {
        b.iter(|| {
            let mut p = Parser::new();
            for chunk in doc.as_bytes().chunks(16) {
                p.feed(chunk);
                for e in p.drain_events() {
                    std::hint::black_box(e);
                }
            }
            let _ = p.finish();
        })
    });
    group.bench_function("borrowed-refs", |b| {
        b.iter(|| {
            let mut p = Parser::new();
            for chunk in doc.as_bytes().chunks(16) {
                p.feed(chunk);
                for r in p.event_refs() {
                    let EventRef::StringChunk(s) = r else {
                        continue;
                    };
                    std::hint::black_box(s);
                }
            }
            let _ = p.finish();
        })
    });
    group.finish();

    let mut group = c.benchmark_group("scenario-A-1KB-doc-many-chunks");
    group.throughput(criterion::Throughput::Bytes(doc.len() as u64));
    group.bench_function("naive-reparse-chunk7", |b| b.iter(|| naive(&doc, 7)));
    group.bench_function("deltajson-chunk7", |b| b.iter(|| streaming(&doc, 7)));
    group.finish();

    let big = doc.repeat(900); // ~1 MB
    let mut group = c.benchmark_group("scenario-B-1MB-doc-chunk32k");
    group.throughput(criterion::Throughput::Bytes(big.len() as u64));
    group.bench_function("naive-reparse-chunk32k", |b| b.iter(|| naive(&big, 32768)));
    group.bench_function("deltajson-chunk32k", |b| b.iter(|| streaming(&big, 32768)));
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
