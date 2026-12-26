//! Tests use realistic Anthropic SSE event JSON (`data:` payloads),
//! deserialized through our own minimal wire types.

use deltajson::calls::ToolCallStream;
use deltajson_anthropic::{AnthropicEvent, ToolCallStreamExt};
use serde_json::json;

fn ev(json: &str) -> AnthropicEvent {
    AnthropicEvent::from_json(json).expect("valid event shape")
}

#[test]
fn text_block_is_ignored() {
    let mut calls = ToolCallStream::new();
    for j in [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
    ] {
        calls.feed_anthropic_event(&ev(j));
    }
    assert_eq!(calls.calls().count(), 0);
}

#[test]
fn tool_use_fragments_finish_on_stop() {
    let mut calls = ToolCallStream::new();
    for j in [
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_01","name":"get_weather","input":{}}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"loc"}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"ation\": \"Paris\"}"}}"#,
        r#"{"type":"content_block_stop","index":1}"#,
    ] {
        calls.feed_anthropic_event(&ev(j));
    }
    assert!(calls.is_finished(1), "stop auto-finishes the call");
    let all = calls.finish_all();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].0, 1);
    assert_eq!(all[0].1, Ok(json!({"location": "Paris"})));
    assert_eq!(calls.call(1).unwrap().id, "toolu_01");
    assert_eq!(calls.call(1).unwrap().name, "get_weather");
}

#[test]
fn two_tool_use_blocks_interleaved() {
    let mut calls = ToolCallStream::new();
    for j in [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t0","name":"a","input":{}}}"#,
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"b","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"x\":"}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"[1,"}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"1}"}}"#,
        r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"2]"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"content_block_stop","index":1}"#,
    ] {
        calls.feed_anthropic_event(&ev(j));
    }
    let all = calls.finish_all();
    assert_eq!(all[0], (0, Ok(json!({"x": 1}))));
    assert_eq!(all[1], (1, Ok(json!([1, 2]))));
}

#[test]
fn block_index_is_passed_through() {
    let mut calls = ToolCallStream::new();
    for j in [
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
        r#"{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"b","input":{}}}"#,
        r#"{"type":"content_block_stop","index":1}"#,
    ] {
        calls.feed_anthropic_event(&ev(j));
    }
    let all = calls.finish_all();
    assert_eq!(all, vec![(1, Ok(json!({})))]);
}

#[test]
fn no_argument_tool_use_finishes_as_empty_object() {
    let mut calls = ToolCallStream::new();
    calls.feed_anthropic_event(&ev(
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"list","input":{}}}"#,
    ));
    calls.feed_anthropic_event(&ev(r#"{"type":"content_block_stop","index":0}"#));
    assert_eq!(calls.finish_all(), vec![(0, Ok(json!({})))]);
}

#[test]
fn other_events_parse_as_other_and_are_ignored() {
    for j in [
        r#"{"type":"message_start","message":{"id":"msg_1"}}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":1}}"#,
        r#"{"type":"message_stop"}"#,
        r#"{"type":"ping"}"#,
    ] {
        let e = ev(j);
        assert!(matches!(e, AnthropicEvent::Other), "event: {j}");
    }
    let mut calls = ToolCallStream::new();
    calls.feed_anthropic_event(&ev(r#"{"type":"ping"}"#));
    assert_eq!(calls.calls().count(), 0);
}

#[test]
fn mid_stream_snapshot_flags_poisoned_fragment() {
    let mut calls = ToolCallStream::new();
    calls.feed_anthropic_event(&ev(
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"w","input":{}}}"#,
    ));
    calls.feed_anthropic_event(&ev(
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"a\": 1, \"b\": x}"}}"#,
    ));
    let (snap, diag) = calls.snapshot_with_diagnostics(0).unwrap();
    assert_eq!(snap, json!({"a": 1}));
    assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);
    calls.feed_anthropic_event(&ev(r#"{"type":"content_block_stop","index":0}"#));
    assert!(matches!(
        calls.finish_call(0),
        Some(Err(deltajson::FinishError::InvalidSyntax(_)))
    ));
}
