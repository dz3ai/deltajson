//! App state machine — pure logic, no ratatui. Fully unit-testable.

use deltajson::{Parser, SnapshotDiagnostics};

/// What the input is split into: one chunk per `step()`. Lines shorter
/// than `chunk_size` become one chunk each; longer lines are sub-split
/// into `chunk_size` byte slices (spec Q3 ruling).
pub fn split_chunks(input: &str, chunk_size: usize) -> Vec<Vec<u8>> {
    let chunk_size = chunk_size.max(1);
    let mut chunks = Vec::new();
    for line in input.lines() {
        let bytes = line.as_bytes();
        if bytes.len() <= chunk_size {
            if !bytes.is_empty() {
                chunks.push(bytes.to_vec());
            }
        } else {
            for c in bytes.chunks(chunk_size) {
                chunks.push(c.to_vec());
            }
        }
    }
    chunks
}

/// Debugger state: the parser, the replay cursor, and the rendered views.
pub struct App {
    chunks: Vec<Vec<u8>>,
    cursor: usize,
    parser: Parser,
    pub batch: Vec<deltajson::Event>,
    pub snapshot: String,
    pub diagnostics: deltajson::SnapshotDiagnostics,
    /// Set once the stream end has been processed (auto-finish at the last
    /// chunk): the human-readable `finish()` outcome, including the final
    /// value for cleanly-ended documents.
    pub finish_text: Option<String>,
    pub finished: bool,
    pub playing: bool,
    pub doc: String,
    pub chunk_size: usize,
}

impl App {
    /// Load an input document with the given chunk size.
    pub fn load(input: &str, chunk_size: usize) -> Self {
        let chunks = split_chunks(input, chunk_size);
        Self {
            chunks,
            cursor: 0,
            parser: Parser::new(),
            batch: Vec::new(),
            snapshot: "null".to_string(),
            diagnostics: Default::default(),
            finish_text: None,
            finished: false,
            playing: false,
            doc: input.to_string(),
            chunk_size,
        }
    }

    pub fn total_chunks(&self) -> usize {
        self.chunks.len()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// True once the stream end has been processed (auto-finish) or the
    /// parser has seen a complete top-level value.
    pub fn parser_finished(&self) -> bool {
        self.finished || self.parser.is_complete()
    }

    pub fn batch_len(&self) -> usize {
        self.batch.len()
    }

    /// Durable "why did parsing stop" query (see `Parser::stop_reason`).
    pub fn stop_reason(&self) -> Option<&'static str> {
        self.parser.stop_reason()
    }

    pub fn diagnostics(&self) -> &SnapshotDiagnostics {
        &self.diagnostics
    }

    /// Feed the next `n` chunks. At the end of the stream this
    /// auto-finishes once: pending scalars surface in the outcome text
    /// (`finish()` consumes the parser, so the final event batch is not
    /// emitted). Past the end, `step` is a no-op.
    pub fn step(&mut self, n: usize) {
        for _ in 0..n {
            if self.cursor >= self.chunks.len() {
                break;
            }
            self.parser.feed(&self.chunks[self.cursor]);
            self.cursor += 1;
            self.batch = self.parser.drain_events().collect();
            let (snap, diag) = self.parser.snapshot_with_diagnostics();
            self.snapshot = snap.to_string();
            self.diagnostics = diag;
        }
        // Reaching the end of the stream auto-finishes exactly once
        // (idempotent on further steps).
        if self.cursor >= self.chunks.len() {
            self.auto_finish();
        }
    }

    /// Consume the parser at stream end and record the outcome. The parser
    /// is replaced with a fresh one so `reset()`/`step()` remain usable.
    fn auto_finish(&mut self) {
        if self.finished {
            return;
        }
        let parser = std::mem::replace(&mut self.parser, Parser::new());
        match parser.finish() {
            Ok(value) => {
                self.finish_text = Some(format!("Ok({value})"));
            }
            Err(e) => {
                self.finish_text = Some(format!("Err({e})"));
            }
        }
        self.finished = true;
    }

    /// Discard everything and replay from the start. Undrained events of
    /// the current batch are dropped (documented contract).
    pub fn reset(&mut self) {
        self.parser = Parser::new();
        self.cursor = 0;
        self.batch.clear();
        self.snapshot = "null".to_string();
        self.diagnostics = Default::default();
        self.finish_text = None;
        self.finished = false;
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
    }
}
