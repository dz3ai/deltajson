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
use crate::state::{Frame, Machine};
use serde_json::Value;

/// Why a stream stopped parsing normally (0.6 diagnostics). Depth-cap
/// truncation is not a poison: it is reported via `depth_capped` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoisonKind {
    /// A second top-level value appeared after the first completed one.
    MultipleTopLevel,
    /// Non-whitespace content followed the completed top-level value.
    Trailing,
    /// A structural syntax error occurred mid-stream; the parser froze
    /// at the last valid state.
    Syntax,
}

impl PoisonKind {
    pub(crate) fn from_reason(reason: &str) -> Option<PoisonKind> {
        match reason {
            "multiple" => Some(PoisonKind::MultipleTopLevel),
            "trailing" => Some(PoisonKind::Trailing),
            "syntax" => Some(PoisonKind::Syntax),
            _ => None, // "depth" is reported via `depth_capped` instead
        }
    }
}

/// Why-parts of the snapshot: what the parser confirmed, what it dropped,
/// and what is still mid-flight. See `snapshot_with_diagnostics`.
///
/// # Example
///
/// A structural syntax error mid-stream: the held pair is reported as
/// dropped, the pending fragment is excluded, and `poison` says why:
///
/// ```
/// use deltajson::{Parser, PoisonKind};
///
/// let mut p = Parser::new();
/// p.feed(br#"{"a": 1, "b": x}"#);
/// let (value, diag) = p.snapshot_with_diagnostics();
/// assert_eq!(value, serde_json::json!({"a": 1}));
/// assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);
/// assert_eq!(diag.poison, Some(PoisonKind::Syntax));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SnapshotDiagnostics {
    /// Dot-paths (e.g. `"$.b"`, `"$.a.list[2]"`) of object members whose
    /// key arrived but whose value never completed. Paths are display/
    /// matching aids: keys containing `.`/`[` are joined verbatim (no
    /// escaping), so ambiguity is possible by design (Q2 ruling).
    pub dropped_pairs: Vec<String>,
    /// True when the nesting depth cap truncated the stream.
    pub depth_capped: bool,
    /// Path of a *keyless* scalar still mid-parse at snapshot time
    /// (top-level `"$"` or array element `"$[i]"`). Scalars owned by an
    /// object key are reported via `dropped_pairs` instead (Q1 ruling).
    pub pending_scalar: Option<String>,
    /// Why the stream is no longer parsing normally, if it is not a depth
    /// cap (that is reported via `depth_capped`). `Some` means content
    /// after the poison point was consumed and discarded; snapshot
    /// returns the reconstruction of the valid prefix.
    pub poison: Option<PoisonKind>,
}

/// Best-effort complete value for the bytes seen so far. Never fails,
/// never panics, O(open-frame content) per call.
pub(crate) fn snapshot(machine: &Machine) -> Value {
    snapshot_with_diagnostics(machine).0
}

/// Best-effort value plus diagnostics. Never fails, never panics.
pub(crate) fn snapshot_with_diagnostics(machine: &Machine) -> (Value, SnapshotDiagnostics) {
    let mut diag = SnapshotDiagnostics::default();
    if machine.truncated() == Some("depth") {
        diag.depth_capped = true;
    }
    if let Some(reason) = machine.truncated() {
        diag.poison = PoisonKind::from_reason(reason);
    }
    diag.pending_scalar = machine.pending_scalar_path();

    let frames = machine.snapshot_frames();
    let value = if frames.is_empty() {
        machine.top_value().cloned().unwrap_or(Value::Null)
    } else {
        close_chain(frames, "$", &mut diag)
    };
    (value, diag)
}

/// Recursively close `frames` (outermost first) under `prefix`, recording
/// dropped pairs along the way.
fn close_chain(frames: &[Frame], prefix: &str, diag: &mut SnapshotDiagnostics) -> Value {
    let (frame, rest) = match frames.split_first() {
        Some(x) => x,
        None => return Value::Null,
    };
    match frame {
        Frame::Obj { pairs, open_key } => {
            let mut map = serde_json::Map::new();
            for (k, v) in pairs {
                map.insert(k.clone(), v.clone());
            }
            if !rest.is_empty() {
                if let Some(k) = open_key {
                    let inner = close_chain(rest, &format!("{prefix}.{k}"), diag);
                    map.insert(k.clone(), inner);
                } else {
                    // A container opened in key position cannot happen.
                    let _ = close_chain(rest, prefix, diag);
                }
            } else if let Some(k) = open_key {
                // Held key with no inner value: the pair never completed.
                diag.dropped_pairs.push(format!("{prefix}.{k}"));
            }
            Value::Object(map)
        }
        Frame::Arr { items } => {
            let mut arr = items.clone();
            if !rest.is_empty() {
                let inner = close_chain(rest, &format!("{prefix}[{}]", arr.len()), diag);
                arr.push(inner);
            }
            Value::Array(arr)
        }
    }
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

#[cfg(test)]
mod diagnostics_tests {
    use super::*;
    use crate::state::Machine;

    fn snap_diag(chunks: &[&str]) -> (Value, SnapshotDiagnostics) {
        let mut m = Machine::new(512);
        for c in chunks {
            m.feed_str(c);
        }
        snapshot_with_diagnostics(&m)
    }

    #[test]
    fn dropped_pair_has_dot_path_without_pending() {
        let (v, d) = snap_diag(&["{\"a\":1,\"b\":\"tw"]);
        assert_eq!(v, serde_json::json!({"a": 1}));
        assert_eq!(d.dropped_pairs, vec!["$.b".to_string()]);
        assert_eq!(
            d.pending_scalar, None,
            "pair-owned pending belongs to dropped, not pending"
        );
        assert!(!d.depth_capped);
    }

    #[test]
    fn array_pending_scalar_uses_index_path() {
        let (_, d) = snap_diag(&["[tru"]);
        assert_eq!(d.pending_scalar, Some("$[0]".to_string()));
        assert!(d.dropped_pairs.is_empty());
    }

    #[test]
    fn top_level_pending_scalar_is_dollar() {
        let (_, d) = snap_diag(&["12e"]);
        assert_eq!(d.pending_scalar, Some("$".to_string()));
    }

    #[test]
    fn depth_cap_is_reported() {
        let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
        let (v, d) = snap_diag(&[&over]);
        assert!(d.depth_capped);
        assert!(d.dropped_pairs.is_empty());
        assert!(v.is_array());
    }

    #[test]
    fn nested_incomplete_string_reports_element_path() {
        let (_, d) = snap_diag(&["{\"a\":{\"b\":[1,\"x"]);
        assert_eq!(d.pending_scalar, Some("$.a.b[1]".to_string()));
        assert!(d.dropped_pairs.is_empty());
    }

    #[test]
    fn complete_document_has_empty_diagnostics() {
        let (_, d) = snap_diag(&[r#"{"a": [1, {"b": null}], "c": true}"#]);
        assert_eq!(
            d,
            SnapshotDiagnostics {
                dropped_pairs: vec![],
                depth_capped: false,
                pending_scalar: None,
                poison: None,
            }
        );
    }

    #[test]
    fn q1_ruling_lock_tests() {
        // Non-zero top-level array index.
        let (_, d) = snap_diag(&["[1,tru"]);
        assert_eq!(d.pending_scalar, Some("$[1]".to_string()));
        // Poison mid-value: held key survives as dropped, pending excluded.
        let (_, d) = snap_diag(&["{\"a\":1,\"b\":x}"]);
        assert_eq!(d.dropped_pairs, vec!["$.b".to_string()]);
        assert_eq!(d.pending_scalar, None);
        // Duplicate key where the dropped second pair collides with first.
        let (_, d) = snap_diag(&["{\"a\":1,\"a\":\"tw"]);
        assert_eq!(d.dropped_pairs, vec!["$.a".to_string()]);
        // Empty key joins verbatim: the key owns the pending value, so the
        // pair is dropped and pending is excluded (Q1 ruling).
        let (_, d) = snap_diag(&["{\"\":tru"]);
        assert_eq!(d.dropped_pairs, vec!["$.".to_string()]);
        assert_eq!(d.pending_scalar, None);
        // After a depth cap, the mode is Poisoned → no pending scalar.
        let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
        let (_, d) = snap_diag(&[&over]);
        assert_eq!(d.pending_scalar, None);
    }

    #[test]
    fn special_keys_are_joined_verbatim_no_escaping() {
        // Documented: dot-paths are display/matching aids; special keys are
        // joined verbatim (potential ambiguity is accepted, Q2 ruling).
        let (_, d) = snap_diag(&["{\"a.b\":"]);
        assert_eq!(d.dropped_pairs, vec!["$.a.b".to_string()]);
    }

    // ---- poison kind (0.6 diagnostics) ----

    #[test]
    fn syntax_poison_is_reported() {
        let (_, d) = snap_diag(&["{\"a\":1,\"b\":x}"]);
        assert_eq!(d.poison, Some(crate::PoisonKind::Syntax));
        assert!(!d.depth_capped);
    }

    #[test]
    fn multiple_top_level_poison_is_reported() {
        let (_, d) = snap_diag(&["{\"a\":1} {\"b\":2}"]);
        assert_eq!(d.poison, Some(crate::PoisonKind::MultipleTopLevel));
    }

    #[test]
    fn trailing_poison_is_reported() {
        let (_, d) = snap_diag(&["{\"a\":1} xx"]);
        assert_eq!(d.poison, Some(crate::PoisonKind::Trailing));
    }

    #[test]
    fn clean_stream_has_no_poison() {
        let (_, d) = snap_diag(&[r#"{"a": [1, {"b": null}], "c": true}"#]);
        assert_eq!(d.poison, None);
    }

    #[test]
    fn depth_cap_is_not_poison() {
        let over = format!("{}1{}", "[".repeat(513), "]".repeat(513));
        let (_, d) = snap_diag(&[&over]);
        assert!(d.depth_capped);
        assert_eq!(d.poison, None);
    }
}
