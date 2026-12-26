//! Tests use realistic wire-shaped JSON for a streamed tool call, deserialized
//! into async-openai's real types.

use async_openai::types::chat::ChatCompletionStreamResponseDelta;
use deltajson::calls::ToolCallStream;
use deltajson_openai::ToolCallStreamExt;
use serde_json::json;

fn parse(json: &str) -> ChatCompletionStreamResponseDelta {
    serde_json::from_str(json).expect("valid wire shape")
}

#[test]
fn parallel_tool_calls_interleaved() {
    let mut calls = ToolCallStream::new();
    // Two interleaved streamed calls, fragments split mid-JSON.
    for j in [
        r#"{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"read_file","arguments":"{\"path\":"}}]}"#,
        r#"{"tool_calls":[{"index":1,"id":"call_b","type":"function","function":{"name":"write_file","arguments":"{\"n\":"}}]}"#,
        r#"{"tool_calls":[{"index":0,"function":{"arguments":"\"src/main.rs\"}"}}]}"#,
        r#"{"tool_calls":[{"index":1,"function":{"arguments":"2}"}}]}"#,
    ] {
        calls.feed_openai_delta(&parse(j));
    }
    let all = calls.finish_all();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].0, 0);
    assert_eq!(all[0].1, Ok(json!({"path": "src/main.rs"})));
    assert_eq!(all[1].0, 1);
    assert_eq!(all[1].1, Ok(json!({"n": 2})));
    assert_eq!(calls.call(0).unwrap().name, "read_file");
    assert_eq!(calls.call(1).unwrap().id, "call_b");
}

#[test]
fn legacy_function_call_maps_to_index_zero() {
    let mut calls = ToolCallStream::new();
    calls.feed_openai_delta(&parse(
        r#"{"function_call":{"name":"read_file","arguments":"{\"path\":"}}"#,
    ));
    calls.feed_openai_delta(&parse(r#"{"function_call":{"arguments":"\"a\"}"}}"#));
    let all = calls.finish_all();
    assert_eq!(all, vec![(0, Ok(json!({"path": "a"})))]);
    assert_eq!(calls.call(0).unwrap().name, "read_file");
    assert!(calls.call(0).unwrap().id.is_empty());
}

#[test]
fn mid_stream_snapshot() {
    let mut calls = ToolCallStream::new();
    calls.feed_openai_delta(&parse(
        r#"{"tool_calls":[{"index":0,"id":"c","function":{"name":"t","arguments":"{\"files\":"}}]}"#,
    ));
    calls.feed_openai_delta(&parse(
        r#"{"tool_calls":[{"index":0,"function":{"arguments":"[\"a.rs\"]"}}]}"#,
    ));
    assert_eq!(calls.snapshot(0), Some(json!({"files": ["a.rs"]})));
    assert!(!calls.is_finished(0));
}

#[test]
fn content_and_role_fields_are_ignored() {
    let mut calls = ToolCallStream::new();
    calls.feed_openai_delta(&parse(r#"{"role":"assistant","content":"hello"}"#));
    calls.feed_openai_delta(&parse(r#"{"content":" world"}"#));
    assert_eq!(calls.calls().count(), 0);
}
