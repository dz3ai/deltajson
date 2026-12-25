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
    pub parser: Parser,
    pub batch: Vec<deltajson::Event>,
    pub snapshot: String,
    pub diagnostics: deltajson::SnapshotDiagnostics,
    pub finish_text: Option<String>,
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

    pub fn parser_finished(&self) -> bool {
        self.parser.is_complete()
    }

    pub fn batch_len(&self) -> usize {
        self.batch.len()
    }

    pub fn diagnostics(&self) -> &SnapshotDiagnostics {
        &self.diagnostics
    }

    /// Feed the next `n` chunks (no-op past the end).
    pub fn step(&mut self, n: usize) {
        for _ in 0..n {
            if self.cursor >= self.chunks.len() {
                break;
            }
            self.parser.feed(&self.chunks[self.cursor].clone());
            self.cursor += 1;
            self.batch = self.parser.drain_events().collect();
            let (snap, diag) = self.parser.snapshot_with_diagnostics();
            self.snapshot = snap.to_string();
            self.diagnostics = diag;
        }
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
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
    }
}
