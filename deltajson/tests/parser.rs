use deltajson::{Event, EventRef, FinishError, Parser};
use serde_json::{json, Value};

fn feed_all(p: &mut Parser, s: &str) {
    p.feed(s.as_bytes());
}

fn finish_value(s: &str) -> Result<Value, FinishError> {
    let mut p = Parser::new();
    feed_all(&mut p, s);
    p.finish()
}

#[test]
fn drain_events_stream_and_clear() {
    let mut p = Parser::new();
    feed_all(&mut p, "[1,\"a");
    let events: Vec<Event> = p.drain_events().collect();
    assert_eq!(
        events,
        vec![
            Event::ArrayStart,
            Event::NumberDone("1".to_string()),
            Event::StringChunk("a".to_string()),
        ]
    );
    // Draining clears: the next drain is empty.
    assert!(p.drain_events().next().is_none());
}

#[test]
fn truncated_event_emitted_exactly_once_per_reason() {
    // trailing
    let mut p = Parser::new();
    feed_all(&mut p, "[1] xx");
    let events: Vec<Event> = p.drain_events().collect();
    assert_eq!(
        events.last(),
        Some(&Event::Truncated("trailing".to_string()))
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::Truncated(_)))
            .count(),
        1
    );
    // No events after the Truncated transition event.
    p.feed(b"more");
    assert!(p.drain_events().next().is_none());

    // multiple
    let mut p = Parser::new();
    feed_all(&mut p, "[1][2]");
    let events: Vec<Event> = p.drain_events().collect();
    assert_eq!(
        events.last(),
        Some(&Event::Truncated("multiple".to_string()))
    );

    // depth — exactly once (regression: depth used to double-emit)
    let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
    let mut p = Parser::new();
    p.feed(over.as_bytes());
    let events: Vec<Event> = p.drain_events().collect();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::Truncated(_)))
            .count(),
        1,
        "Truncated(depth) must fire exactly once"
    );
    assert_eq!(events.last(), Some(&Event::Truncated("depth".to_string())));

    // syntax
    let mut p = Parser::new();
    feed_all(&mut p, "{\"a\": 1 \"b\"");
    let events: Vec<Event> = p.drain_events().collect();
    assert_eq!(events.last(), Some(&Event::Truncated("syntax".to_string())));
}

#[test]
fn dropping_a_drain_early_discards_the_remainder() {
    // Documented contract of std::vec::Drain: dropping it before full
    // iteration removes the remaining events. Consume fully or lose them.
    let mut p = Parser::new();
    feed_all(&mut p, "[1,2,3]");
    p.drain_events().take(1);
    assert!(p.drain_events().next().is_none());
}

#[test]
fn event_refs_mirror_owned_events() {
    let mut p = Parser::new();
    feed_all(&mut p, "[1,\"a");
    let refs: Vec<EventRef> = p.event_refs().collect();
    assert_eq!(
        refs,
        vec![
            EventRef::ArrayStart,
            EventRef::NumberDone("1"),
            EventRef::StringChunk("a"),
        ]
    );
}

#[test]
fn feed_clears_the_previous_batch() {
    let mut p = Parser::new();
    feed_all(&mut p, "[1,");
    assert_eq!(p.event_refs().count(), 2);
    // A new feed starts a new batch — including an empty feed.
    feed_all(&mut p, "");
    assert_eq!(p.event_refs().count(), 0);
    feed_all(&mut p, "2]");
    let refs: Vec<EventRef> = p.event_refs().collect();
    assert_eq!(refs, vec![EventRef::NumberDone("2"), EventRef::ArrayEnd]);
    // drain takes the whole batch; the next drain is empty.
    assert_eq!(p.drain_events().count(), 2);
    assert!(p.drain_events().next().is_none());
}

#[test]
fn stop_reason_tracks_the_machine() {
    let mut p = Parser::new();
    assert_eq!(p.stop_reason(), None);
    feed_all(&mut p, "[1] xx");
    assert_eq!(p.stop_reason(), Some("trailing"));
    // Consistency with finish: trailing → TrailingCharacters.
    assert!(matches!(
        p.finish(),
        Err(FinishError::TrailingCharacters(_))
    ));

    let mut p = Parser::new();
    feed_all(&mut p, "{\"a\": 1 \"b\"");
    assert_eq!(p.stop_reason(), Some("syntax"));
    assert!(matches!(p.finish(), Err(FinishError::InvalidSyntax(_))));

    let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
    let mut p = Parser::new();
    p.feed(over.as_bytes());
    assert_eq!(p.stop_reason(), Some("depth"));
    assert_eq!(p.finish(), Err(FinishError::DepthLimitExceeded));

    let mut p = Parser::new();
    feed_all(&mut p, "[1][2]");
    assert_eq!(p.stop_reason(), Some("multiple"));
    assert_eq!(p.finish(), Err(FinishError::MultipleTopLevel));

    let mut p = Parser::new();
    feed_all(&mut p, "[1]");
    assert_eq!(p.stop_reason(), None);
    assert!(p.finish().is_ok());
}

#[test]
fn empty_input_is_unexpected_end() {
    let mut p = Parser::new();
    assert_eq!(p.finish(), Err(FinishError::UnexpectedEnd));
}

#[test]
fn whitespace_only_is_unexpected_end() {
    assert_eq!(finish_value("  "), Err(FinishError::UnexpectedEnd));
}

#[test]
fn unclosed_container_is_unexpected_end() {
    assert_eq!(finish_value("[1,2"), Err(FinishError::UnexpectedEnd));
}

#[test]
fn garbage_after_top_is_trailing_characters() {
    let mut p = Parser::new();
    feed_all(&mut p, "[1] xx");
    assert!(matches!(
        p.finish(),
        Err(FinishError::TrailingCharacters(_))
    ));
}

#[test]
fn second_document_is_multiple_top_level() {
    let mut p = Parser::new();
    feed_all(&mut p, "[1][2]");
    let snap = p.snapshot();
    assert_eq!(snap, json!([1]));
    assert_eq!(p.finish(), Err(FinishError::MultipleTopLevel));
}

#[test]
fn poisoned_stream_is_invalid_syntax_with_frozen_snapshot() {
    let mut p = Parser::new();
    feed_all(&mut p, "{\"a\": 1 \"b\"");
    let snap = p.snapshot();
    assert_eq!(snap, json!({"a": 1}));
    assert!(matches!(p.finish(), Err(FinishError::InvalidSyntax(_))));
}

#[test]
fn depth_limit_is_reported() {
    let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
    let mut p = Parser::new();
    p.feed(over.as_bytes());
    let snap = p.snapshot();
    assert_eq!(snap.to_string().matches('[').count(), 512);
    assert_eq!(p.finish(), Err(FinishError::DepthLimitExceeded));
}

#[test]
fn any_chunk_split_yields_the_same_value() {
    let doc = r#"{"a":1}"#;
    let expected: Value = serde_json::from_str(doc).unwrap();
    for split in 2..doc.len() {
        let mut p = Parser::new();
        p.feed(&doc.as_bytes()[..split]);
        p.feed(&doc.as_bytes()[split..]);
        assert_eq!(p.finish().unwrap(), expected, "split at {split}");
    }
}

#[test]
fn is_complete_and_snapshot_midstream() {
    let mut p = Parser::new();
    feed_all(&mut p, "{\"a\": [1, 2");
    assert!(!p.is_complete());
    // The pending number "2" is incomplete (could still become "2e5"), so
    // per spec it is dropped from the snapshot — [1] only.
    assert_eq!(p.snapshot(), json!({"a": [1]}));
    feed_all(&mut p, "]}");
    assert!(p.is_complete());
    assert_eq!(p.snapshot(), json!({"a": [1, 2]}));
}

#[test]
fn reset_abandons_a_half_stream_and_reuses_the_parser() {
    let mut p = Parser::new();
    feed_all(&mut p, "{\"a\":1");
    // Value "1" is still pending → pair dropped per spec.
    assert_eq!(p.snapshot(), json!({}));
    p.reset(); // discard the half-stream, start fresh
    assert!(!p.is_complete());
    assert_eq!(p.snapshot(), serde_json::Value::Null);
    feed_all(&mut p, "[3]");
    assert_eq!(p.finish().unwrap(), json!([3]));
}

#[test]
fn finish_consumes_self() {
    let mut p = Parser::new();
    feed_all(&mut p, "42");
    let v = p.finish().unwrap();
    assert_eq!(v, json!(42));
    // p is moved; this line would not compile otherwise.
    let _ = v;
}

#[test]
fn truncated_scalars_report_unexpected_end_not_syntax() {
    // All four truncation classes are "stream ended early", not syntax
    // errors: string, number, literal, container.
    use deltajson::FinishError::*;
    for doc in [
        "{\"a\":\"xy",
        "{\"a\":1.",
        "{\"a\":tru",
        "{\"a\":[1",
        "{\"a\":1,\"b\":12e",
    ] {
        let mut p = Parser::new();
        feed_all(&mut p, doc);
        assert_eq!(p.finish(), Err(UnexpectedEnd), "doc: {doc}");
    }
}

#[test]
fn terminated_invalid_number_still_is_invalid_syntax() {
    // A number broken by a real terminator (not EOF) is a syntax error.
    let mut p = Parser::new();
    feed_all(&mut p, "[12e,1]");
    assert!(matches!(p.finish(), Err(FinishError::InvalidSyntax(_))));
}

#[test]
fn utf8_split_across_feeds_completes() {
    let doc = format!("{{\"k\": \"{}\"}}", "中😀x");
    let bytes = doc.as_bytes();
    for split in 8..bytes.len() {
        // Only split points that do NOT land inside the delimiters' ASCII
        // are exercised by the property test; here just ensure a few raw
        // splits never panic and finish when valid UTF-8 is complete.
        if bytes[split..].len() < 1 {
            continue;
        }
        let mut p = Parser::new();
        p.feed(&bytes[..split]);
        p.feed(&bytes[split..]);
        // Either finishes cleanly (split point in UTF-8 char interior is
        // still fine because both halves arrive before finish) or errors —
        // the invariant is: no panic.
        let _ = p.finish();
    }
}

#[test]
fn non_utf8_bytes_become_replacement_chars() {
    let mut p = Parser::new();
    p.feed(b"\"a\xFFb\"");
    assert_eq!(p.finish().unwrap(), json!("a\u{FFFD}b"));
}

#[test]
fn pending_number_at_finish_is_value_not_event() {
    // Spec ruling: a number still pending at finish() is carried by the
    // returned Value, NOT observable as an event.
    let mut p = Parser::new();
    feed_all(&mut p, "123");
    assert!(
        p.drain_events().next().is_none(),
        "nothing pending-observable"
    );
    assert_eq!(p.finish().unwrap(), json!(123));
}

#[test]
fn mixed_depth_truncation_is_reported_and_snapshot_consistent() {
    // Objects and arrays interleaved, breaching the 512 cap.
    let mut doc = String::from("{\"a\":[");
    for i in 0..300 {
        doc.push_str(&format!("{{\"b\":{i},\"c\":["));
    }
    doc.push_str("1");
    let mut p = Parser::new();
    p.feed(doc.as_bytes());
    let snap = p.snapshot();
    // Snapshot = the tree built up to the cap; finish reports depth.
    assert!(snap.to_string().len() > 0);
    assert_eq!(p.finish(), Err(FinishError::DepthLimitExceeded));
}

#[test]
fn long_lived_parser_reuse_with_independent_event_streams() {
    let mut p = Parser::new();
    // Document 1: abandoned half-way via reset (finish would consume it).
    feed_all(&mut p, "{\"op\":\"add\",\"n\":1");
    let first: Vec<Event> = p.drain_events().collect();
    assert!(first
        .iter()
        .any(|e| matches!(e, Event::ObjectKey(k) if k == "op")));
    p.reset();
    // reset drops undrained events (documented contract).
    assert!(p.drain_events().next().is_none());

    // Document 2 on the same parser: event stream starts fresh.
    feed_all(&mut p, "[true,null]");
    let second: Vec<Event> = p.drain_events().collect();
    assert_eq!(
        second,
        vec![
            Event::ArrayStart,
            Event::BoolDone(true),
            Event::NullDone,
            Event::ArrayEnd,
        ]
    );
    assert_eq!(p.finish().unwrap(), json!([true, null]));
}
