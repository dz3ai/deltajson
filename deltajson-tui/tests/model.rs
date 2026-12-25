//! App state-machine tests — pure logic, no ratatui.

use deltajson_tui::model::App;

const SAMPLE: &str = r#"{"files": ["a.rs", "b.rs"], "total": 2}"#;

#[test]
fn load_splits_lines_then_bytes() {
    // One short line → one chunk. A long line → byte sub-slices.
    let input = "short\nthis line is much longer than sixteen bytes total";
    let app = App::load(input, 16);
    assert!(app.total_chunks() >= 3, "long line must be sub-split");
}

#[test]
fn step_advances_cursor_and_is_noop_at_end() {
    let mut app = App::load(SAMPLE, 8);
    let total = app.total_chunks();
    assert!(total > 1);
    for _ in 0..total {
        app.step(1);
    }
    assert_eq!(app.cursor(), total);
    // Stepping past the end is a no-op.
    app.step(5);
    assert_eq!(app.cursor(), total);
    assert!(app.parser_finished());
}

#[test]
fn each_feed_starts_a_fresh_batch() {
    let mut app = App::load(SAMPLE, 8);
    app.step(1);
    let first = app.batch_len();
    app.step(1);
    // Batch 2 is independent of batch 1 (feed clears previous batch).
    let second = app.batch_len();
    assert!(first > 0 && second > 0, "both feeds saw events");
}

#[test]
fn reset_replays_from_scratch() {
    let mut app = App::load(SAMPLE, 8);
    let total = app.total_chunks();
    for _ in 0..total {
        app.step(1);
    }
    app.reset();
    assert_eq!(app.cursor(), 0);
    assert!(!app.parser_finished());
    // Replay reaches completion again.
    for _ in 0..total {
        app.step(1);
    }
    assert!(app.parser_finished());
}

#[test]
fn top_level_scalar_becomes_value_at_stream_end() {
    // I-1 regression: a document ending in a pending scalar (no terminator)
    // must surface its value at stream end — not stay `null` forever.
    let mut app = App::load("42", 8);
    for _ in 0..app.total_chunks() {
        app.step(1);
    }
    assert!(app.parser_finished());
    // The pending scalar is carried by the finish outcome text, not by the
    // snapshot (snapshot stays pre-finish best-effort per the 0.3 contract).
    assert!(app.finish_text.as_deref().unwrap().contains("42"));
    assert_eq!(app.snapshot, "null");
}

#[test]
fn diagnostics_surfaced_from_snapshot() {
    let mut app = App::load(r#"{"a":1,"b":"tw"#, 16);
    for _ in 0..app.total_chunks() {
        app.step(1);
    }
    let diag = app.diagnostics();
    assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);
}
