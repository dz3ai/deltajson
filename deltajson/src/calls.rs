//! Streaming tool-call accumulator: routes provider fragments by index to a
//! per-call [`Parser`].

use crate::{FinishError, Parser, SnapshotDiagnostics};
use serde_json::Value;
use std::collections::BTreeMap;

/// A fragment of one streamed tool call, normalized across providers.
///
/// `id` and `name` fragments concatenate; `arguments` fragments are fed to
/// that call's [`Parser`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolCallDelta<'a> {
    /// Which tool call this fragment belongs to (provider call index).
    pub index: u32,
    /// A fragment of the call id (usually sent whole in the first chunk).
    pub id: Option<&'a str>,
    /// A fragment of the tool name (usually sent whole in the first chunk).
    pub name: Option<&'a str>,
    /// A fragment of the JSON arguments.
    pub arguments: Option<&'a str>,
}

struct CallState {
    id: String,
    name: String,
    parser: Option<Parser>,
    arg_bytes_seen: bool,
    outcome: Option<Result<Value, FinishError>>,
    frozen: Option<(Value, SnapshotDiagnostics)>,
}

impl CallState {
    fn new() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            parser: Some(Parser::new()),
            arg_bytes_seen: false,
            outcome: None,
            frozen: None,
        }
    }

    fn snapshot(&self) -> Value {
        if self.outcome.is_some() {
            return self
                .frozen
                .as_ref()
                .map(|(v, _)| v.clone())
                .unwrap_or(Value::Null);
        }
        self.parser
            .as_ref()
            .map(|p| p.snapshot())
            .unwrap_or(Value::Null)
    }

    fn snapshot_with_diagnostics(&self) -> (Value, SnapshotDiagnostics) {
        if self.outcome.is_some() {
            return self
                .frozen
                .clone()
                .unwrap_or((Value::Null, SnapshotDiagnostics::default()));
        }
        self.parser
            .as_ref()
            .map(|p| p.snapshot_with_diagnostics())
            .unwrap_or((Value::Null, SnapshotDiagnostics::default()))
    }
}

/// A view of one accumulated tool call.
pub struct CallView<'a> {
    /// The provider call index.
    pub index: u32,
    /// Call id accumulated so far.
    pub id: &'a str,
    /// Tool name accumulated so far.
    pub name: &'a str,
    state: &'a CallState,
}

impl CallView<'_> {
    /// Best-effort arguments value for this call (see [`Parser::snapshot`]).
    pub fn snapshot(&self) -> Value {
        self.state.snapshot()
    }

    /// Best-effort arguments value plus diagnostics (see
    /// [`Parser::snapshot_with_diagnostics`]).
    pub fn snapshot_with_diagnostics(&self) -> (Value, SnapshotDiagnostics) {
        self.state.snapshot_with_diagnostics()
    }

    /// Whether [`ToolCallStream::finish_call`] has finalized this call.
    pub fn is_finished(&self) -> bool {
        self.state.outcome.is_some()
    }
}

/// Accumulates streamed tool calls: fragments are routed by provider call
/// Streaming tool-call accumulator: routes provider fragments by call
/// `index`, each call getting its own [`Parser`].
///
/// - `id` / `name` fragments concatenate.
/// - An arguments fragment stream that never contains any non-empty text
///   finalizes as an empty object (`{}`) — the natural reading of a
///   call-forwarded no-argument tool call.
/// - Feeding a call after it was finished is ignored.
///
/// # Example
///
/// Two interleaved streamed calls, fragments split mid-JSON — exactly what
/// a provider stream looks like:
///
/// ```
/// use deltajson::calls::{ToolCallDelta, ToolCallStream};
///
/// let mut calls = ToolCallStream::new();
/// for (index, id, name, fragment) in [
///     (0, Some("call_a"), Some("read_file"), Some(r#"{"path":"#)),
///     (1, Some("call_b"), Some("write_file"), Some(r#"{"n": "#)),
///     (0, None, None, Some(r#""src/main.rs"}"#)),
///     (1, None, None, Some("2}")),
/// ] {
///     calls.feed_delta(ToolCallDelta { index, id, name, arguments: fragment });
/// }
/// assert_eq!(calls.call(0).unwrap().name, "read_file");
/// assert_eq!(calls.call(1).unwrap().id, "call_b");
/// let results = calls.finish_all();
/// assert_eq!(results[0], (0, Ok(serde_json::json!({"path": "src/main.rs"}))));
/// assert_eq!(results[1], (1, Ok(serde_json::json!({"n": 2}))));
/// ```
#[derive(Default)]
pub struct ToolCallStream {
    calls: BTreeMap<u32, CallState>,
}

impl ToolCallStream {
    /// An empty accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one normalized fragment.
    ///
    /// A delta carrying no information at all (`id`, `name`, `arguments` all
    /// `None`) is ignored and does not register a call — providers sometimes
    /// emit bare-index placeholder chunks.
    pub fn feed_delta(&mut self, delta: ToolCallDelta<'_>) {
        if delta.id.is_none() && delta.name.is_none() && delta.arguments.is_none() {
            return;
        }
        let state = self.calls.entry(delta.index).or_insert_with(CallState::new);
        if state.outcome.is_some() {
            return; // call already finished: ignore late fragments
        }
        if let Some(id) = delta.id {
            state.id.push_str(id);
        }
        if let Some(name) = delta.name {
            state.name.push_str(name);
        }
        if let Some(args) = delta.arguments {
            if !args.is_empty() {
                state.arg_bytes_seen = true;
                if let Some(p) = state.parser.as_mut() {
                    p.feed(args.as_bytes());
                }
            }
        }
    }

    /// Iterate known calls in ascending index order.
    pub fn calls(&self) -> impl Iterator<Item = CallView<'_>> {
        self.calls.iter().map(|(&index, state)| CallView {
            index,
            id: &state.id,
            name: &state.name,
            state,
        })
    }

    /// Look up one call by index.
    pub fn call(&self, index: u32) -> Option<CallView<'_>> {
        self.calls.get(&index).map(|state| CallView {
            index,
            id: &state.id,
            name: &state.name,
            state,
        })
    }

    /// Best-effort arguments value for one call; `None` for unknown indexes.
    pub fn snapshot(&self, index: u32) -> Option<Value> {
        self.calls.get(&index).map(CallState::snapshot)
    }

    /// Best-effort arguments value plus diagnostics for one call.
    pub fn snapshot_with_diagnostics(&self, index: u32) -> Option<(Value, SnapshotDiagnostics)> {
        self.calls
            .get(&index)
            .map(CallState::snapshot_with_diagnostics)
    }

    /// Whether the call has been finalized.
    pub fn is_finished(&self, index: u32) -> bool {
        self.calls.get(&index).is_some_and(|s| s.outcome.is_some())
    }

    /// Finalize one call: consumes its parser (if still running) and caches
    /// the outcome. Returns `None` for unknown indexes; idempotent for
    /// already-finished calls.
    pub fn finish_call(&mut self, index: u32) -> Option<Result<Value, FinishError>> {
        let state = self.calls.get_mut(&index)?;
        if let Some(outcome) = &state.outcome {
            return Some(outcome.clone());
        }
        let outcome = if !state.arg_bytes_seen {
            // No arguments were ever streamed: a no-argument tool call.
            state.frozen = Some((serde_json::json!({}), SnapshotDiagnostics::default()));
            Ok(serde_json::json!({}))
        } else {
            let parser = state
                .parser
                .take()
                .expect("unfinished call keeps its parser");
            let frozen = parser.snapshot_with_diagnostics();
            let outcome = parser.finish();
            state.frozen = Some(frozen);
            outcome
        };
        state.outcome = Some(outcome);
        state.outcome.clone()
    }

    /// Finalize every known call and return all outcomes in index order.
    /// Calls that were already finalized are included from cache.
    pub fn finish_all(&mut self) -> Vec<(u32, Result<Value, FinishError>)> {
        let indexes: Vec<u32> = self.calls.keys().copied().collect();
        indexes
            .into_iter()
            .map(|i| (i, self.finish_call(i).expect("known index")))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{ToolCallDelta, ToolCallStream};
    use crate::FinishError;
    use serde_json::json;

    fn delta<'a>(
        index: u32,
        id: Option<&'a str>,
        name: Option<&'a str>,
        arguments: Option<&'a str>,
    ) -> ToolCallDelta<'a> {
        ToolCallDelta {
            index,
            id,
            name,
            arguments,
        }
    }

    #[test]
    fn parallel_calls_interleaved() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, Some("call_a"), Some("read_file"), Some("{\"p")));
        s.feed_delta(delta(1, Some("call_b"), Some("write_file"), Some("[1,")));
        s.feed_delta(delta(0, None, None, Some("ath\":\"x\"}")));
        s.feed_delta(delta(1, None, None, Some("2]")));

        let all = s.finish_all();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, 0);
        assert_eq!(all[0].1, Ok(json!({"path": "x"})));
        assert_eq!(all[1].0, 1);
        assert_eq!(all[1].1, Ok(json!([1, 2])));
    }

    #[test]
    fn id_and_name_fragments_concatenate() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, Some("call_"), Some("read"), Some("{}")));
        s.feed_delta(delta(0, Some("a"), Some("_file"), None));
        let v = s.call(0).expect("call 0 exists");
        assert_eq!(v.id, "call_a");
        assert_eq!(v.name, "read_file");
    }

    #[test]
    fn arguments_split_at_every_char_boundary() {
        let args = r#"{"a":"中😀"}"#;
        let expected: serde_json::Value = serde_json::from_str(args).unwrap();
        let bounds: Vec<usize> = args
            .char_indices()
            .map(|(i, _)| i)
            .chain([args.len()])
            .collect();
        for &split in &bounds {
            let mut s = ToolCallStream::new();
            s.feed_delta(delta(0, Some("id"), Some("t"), Some(&args[..split])));
            s.feed_delta(delta(0, None, None, Some(&args[split..])));
            assert_eq!(
                s.finish_call(0).unwrap().unwrap(),
                expected,
                "split at {split}"
            );
        }
    }

    #[test]
    fn finish_call_is_idempotent() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("t"), Some("{\"a\":1}")));
        let first = s.finish_call(0).unwrap().unwrap();
        let second = s.finish_call(0).unwrap().unwrap();
        assert_eq!(first, second);
        assert!(s.is_finished(0));
    }

    #[test]
    fn finish_all_includes_previously_finished_calls() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("a"), Some("1")));
        s.feed_delta(delta(1, None, Some("b"), Some("2")));
        assert_eq!(s.finish_call(0).unwrap().unwrap(), json!(1));
        let all = s.finish_all();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0], (0, Ok(json!(1))));
        assert_eq!(all[1], (1, Ok(json!(2))));
    }

    #[test]
    fn feed_after_finish_is_ignored() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("t"), Some("{\"a\":1}")));
        assert_eq!(s.finish_call(0).unwrap().unwrap(), json!({"a": 1}));
        s.feed_delta(delta(0, None, None, Some("GARBAGE")));
        assert_eq!(s.snapshot(0), Some(json!({"a": 1})));
        assert_eq!(s.finish_call(0), Some(Ok(json!({"a": 1}))));
    }

    #[test]
    fn unknown_index_queries_return_none() {
        let s = ToolCallStream::new();
        assert_eq!(s.snapshot(7), None);
        assert_eq!(s.snapshot_with_diagnostics(7), None);
        assert!(s.call(7).is_none());
        let mut s = ToolCallStream::new();
        assert_eq!(s.finish_call(7), None);
    }

    #[test]
    fn no_argument_call_finishes_as_empty_object() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, Some("call_1"), Some("list_tools"), None));
        assert_eq!(s.finish_call(0).unwrap().unwrap(), json!({}));
    }

    #[test]
    fn empty_string_arguments_finish_as_empty_object() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, Some("call_1"), Some("list_tools"), Some("")));
        assert_eq!(s.finish_call(0).unwrap().unwrap(), json!({}));
    }

    #[test]
    fn poisoned_arguments_surface_diagnostics_and_error() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("t"), Some("{\"a\": 1, \"b\": x}")));
        let (snap, diag) = s.snapshot_with_diagnostics(0).expect("known index");
        assert_eq!(snap, json!({"a": 1}));
        assert_eq!(diag.dropped_pairs, vec!["$.b".to_string()]);
        assert!(matches!(
            s.finish_call(0),
            Some(Err(FinishError::InvalidSyntax(_)))
        ));
    }

    #[test]
    fn snapshot_mid_stream_is_available() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("t"), Some("{\"files\": [\"a.rs\"")));
        assert_eq!(s.snapshot(0), Some(json!({"files": ["a.rs"]})));
        assert!(!s.is_finished(0));
    }

    #[test]
    fn bare_index_delta_does_not_register_a_call() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, None, None));
        assert_eq!(s.calls().count(), 0);
        assert!(s.finish_all().is_empty());
        // A later real fragment for the same index still works.
        s.feed_delta(delta(0, Some("id"), Some("t"), Some("{}")));
        assert_eq!(s.finish_call(0), Some(Ok(json!({}))));
    }

    #[test]
    fn finish_call_is_idempotent_on_error() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(0, None, Some("t"), Some("{\"a\": 1, \"b\": x}")));
        let first = s.finish_call(0).unwrap();
        let second = s.finish_call(0).unwrap();
        assert_eq!(first, second);
        assert!(matches!(first, Err(FinishError::InvalidSyntax(_))));
    }

    #[test]
    fn calls_iterates_in_index_order() {
        let mut s = ToolCallStream::new();
        s.feed_delta(delta(2, None, Some("c"), Some("{}")));
        s.feed_delta(delta(0, None, Some("a"), Some("{}")));
        let idx: Vec<u32> = s.calls().map(|c| c.index).collect();
        assert_eq!(idx, vec![0, 2]);
    }
}
