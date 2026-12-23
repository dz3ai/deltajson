//! Snapshot reconstruction from the machine's frame stack.
//!
//! Rules (spec, builder-check rulings):
//! - A completed top-level value is returned as-is.
//! - Open containers are closed with the content accumulated so far.
//! - A pair whose value never completed (unclosed string/number/literal,
//!   or key without value) is dropped entirely — no placeholder values.
//! - Duplicate keys: last wins (serde_json `Map` insert semantics).
//! - Nothing here can panic: any prefix has a defined snapshot.
//!
//! Consumed by `Parser` (Task 7); dead until then.
#![allow(dead_code)]

use crate::state::{Frame, Machine};
use serde_json::Value;

/// Best-effort complete value for the bytes seen so far. Never fails,
/// never panics, O(open-frame content) per call.
pub(crate) fn snapshot(machine: &Machine) -> Value {
    if let Some(v) = machine.top_value() {
        return v.clone();
    }
    // Fold open frames innermost → outermost, attaching each closed inner
    // container into its parent's pending slot.
    let mut inner: Option<Value> = None;
    for frame in machine.snapshot_frames().iter().rev() {
        inner = Some(match frame {
            Frame::Obj { pairs, open_key } => {
                let mut map = serde_json::Map::new();
                for (k, v) in pairs {
                    map.insert(k.clone(), v.clone());
                }
                // A held key with an inner value means the inner container
                // was that key's value; a held key without one means the
                // value never arrived — the pair is dropped (rule above).
                if let (Some(k), Some(v)) = (open_key, &inner) {
                    map.insert(k.clone(), v.clone());
                }
                Value::Object(map)
            }
            Frame::Arr { items } => {
                let mut arr = items.clone();
                if let Some(v) = &inner {
                    arr.push(v.clone());
                }
                Value::Array(arr)
            }
        });
    }
    inner.unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::snapshot;
    use crate::state::Machine;
    use serde_json::json;

    fn snap(chunks: &[&str]) -> serde_json::Value {
        let mut m = Machine::new(512);
        for c in chunks {
            m.feed_str(c);
        }
        m.flush();
        snapshot(&m)
    }

    #[test]
    fn unclosed_string_value_drops_pair() {
        assert_eq!(snap(&["{\"a\":1,\"b\":\"tw"]), json!({"a": 1}));
    }

    #[test]
    fn trailing_comma_items_missing_dropped() {
        assert_eq!(snap(&["[1,2,"]), json!([1, 2]));
    }

    #[test]
    fn truncated_unicode_escape_in_value_drops_pair() {
        assert_eq!(snap(&["{\"a\":\"x\\u0"]), json!({}));
    }

    #[test]
    fn truncated_number_drops_pair() {
        assert_eq!(snap(&["{\"a\":1."]), json!({}));
    }

    #[test]
    fn incomplete_literal_in_array_dropped() {
        assert_eq!(snap(&["[tru"]), json!([]));
    }

    #[test]
    fn complete_document_equals_serde_parse() {
        let doc =
            r#"{"a": [1, {"b": null, "c": [true, false]}], "d": {"e": -1.5e3}, "f": "x中😀"}"#;
        assert_eq!(
            snap(&[doc]),
            serde_json::from_str::<serde_json::Value>(doc).unwrap()
        );
    }

    #[test]
    fn whitespace_only_is_null() {
        assert_eq!(snap(&["  "]), serde_json::Value::Null);
    }

    #[test]
    fn empty_input_is_null() {
        assert_eq!(snap(&[]), serde_json::Value::Null);
    }

    #[test]
    fn unclosed_object_key_drops_pair() {
        assert_eq!(snap(&["{\"ke"]), json!({}));
    }

    #[test]
    fn key_without_value_drops_pair() {
        assert_eq!(snap(&["{\"a\":1,\"b\""]), json!({"a": 1}));
    }

    #[test]
    fn duplicate_keys_last_wins_like_serde() {
        assert_eq!(snap(&["{\"a\":1,\"a\":2}"]), json!({"a": 2}));
    }

    #[test]
    fn open_container_after_depth_limit_is_prefix_tree() {
        let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
        let mut m = Machine::new(512);
        m.feed_str(&over);
        let v = snapshot(&m);
        let mut depth = 0;
        let mut cur = &v;
        loop {
            match cur {
                serde_json::Value::Array(a) if !a.is_empty() => {
                    depth += 1;
                    cur = &a[0];
                }
                _ => break,
            }
        }
        // 512 open frames, each empty → 511 nested single-item arrays with
        // an empty array at the center: the "1" arrived after the cap and
        // was discarded (ruling #4).
        assert_eq!(depth, 511);
        assert_eq!(cur, &json!([]));
    }

    #[test]
    fn snapshot_never_panics_on_garbage() {
        for garbage in ["{", "[[[", "\"abc", "nul", "{\"a\":{\"b\":[1,", "}", "]"] {
            let _ = snap(&[garbage]);
        }
    }
}
