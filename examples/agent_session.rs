//! Agent session demo — what an LLM-agent harness sees at the model→tool
//! boundary, rendered live in your terminal.
//!
//! Three scenes over one simulated model stream (tiny chunks, human pacing):
//! 1. a live tool call — arguments appear token by token, and the tool is
//!    dispatched speculatively the moment its `path` key completes (the
//!    stream is still open!);
//! 2. a stream cut off mid-arguments (max_tokens-style) — the snapshot
//!    salvages confirmed fields (incomplete scalars are dropped, per
//!    contract) and `finish()` reports `UnexpectedEnd`;
//! 3. a poisoned stream (two top-level documents) — `stop_reason()` answers
//!    "why did parsing stop?" at any time, and the frozen snapshot keeps the
//!    first document.
//!
//! Uses only the 0.3.0 APIs: `event_refs()` (borrowed, zero-copy),
//! `stop_reason()`, `snapshot()`, `finish()`. Zero dependencies beyond
//! deltajson. ANSI escape codes render the panel (Unix terminals).
//!
//! Run: `cargo run --example agent_session` (add `--fast` to skip pacing).

use deltajson::{EventRef, Parser};
use std::time::{Duration, Instant};

// ----------------------------------------------------------- rendering

struct Panel {
    /// Lines printed last frame (how far to cursor-up for the next redraw).
    printed: usize,
}

impl Panel {
    fn new() -> Self {
        println!();
        Self { printed: 0 }
    }

    fn row(content: &str) -> String {
        let width = 48usize.saturating_sub(content.chars().count());
        format!("│ {content}{}", " ".repeat(width))
    }

    /// Redraw the panel: cursor-up over the previous frame, clear, print.
    fn render(&mut self, fields: &[(String, String)], log: &[String], status: &str) {
        let mut lines: Vec<String> = Vec::new();
        lines.push(format!("┌─ agent session {}", "─".repeat(32)));
        if fields.is_empty() {
            lines.push(Self::row("(waiting for the model…)"));
        }
        for (k, v) in fields {
            lines.push(Self::row(&format!("{k:<8} {v}")));
        }
        lines.push(format!("├─ log {}", "─".repeat(40)));
        for l in log.iter().rev().take(3).rev() {
            lines.push(Self::row(l));
        }
        lines.push(Self::row(status));
        lines.push(format!("└{}", "─".repeat(47)));

        if self.printed > 0 {
            print!("\x1b[{}A", self.printed);
        }
        let mut out = String::new();
        for line in &lines {
            out.push_str("\r\x1b[2K");
            out.push_str(line);
            out.push('\n');
        }
        print!("{out}");
        self.printed = lines.len();
    }
}

fn sleep(pace: Duration) {
    if pace > Duration::ZERO {
        std::thread::sleep(pace);
    }
}

fn header(title: &str) {
    println!("\n═══ {title} {}", "═".repeat(40));
}

// ------------------------------------------------------- session state

/// Demo-local view state, derived from the borrowed event view. The
/// `Parser` itself is owned by the scene (it is consumed by `finish`).
struct Session {
    fields: Vec<(String, String)>,
    log: Vec<String>,
    dispatched: bool,
}

impl Session {
    fn new() -> Self {
        Self {
            fields: Vec::new(),
            log: Vec::new(),
            dispatched: false,
        }
    }

    /// Feed one chunk and fold its `event_refs()` (borrowed, zero-copy)
    /// into the live view.
    fn feed_chunk(&mut self, parser: &mut Parser, chunk: &[u8]) {
        parser.feed(chunk);
        for r in parser.event_refs() {
            match r {
                EventRef::ObjectKey(k) => {
                    self.fields.push((k.to_string(), "…".to_string()));
                }
                EventRef::StringDone(v) | EventRef::NumberDone(v) => {
                    if let Some(f) = self.fields.iter_mut().rev().find(|f| f.1 == "…") {
                        f.1 = v.to_string();
                    }
                }
                EventRef::Truncated(reason) => {
                    self.log.push(format!("⛔ stopped: {reason}"));
                }
                _ => {}
            }
        }
    }

    fn render(&self, panel: &mut Panel, status: &str) {
        panel.render(&self.fields, &self.log, status);
    }
}

fn status_for(parser: &Parser, started: Instant) -> String {
    if parser.is_complete() {
        format!("t={:.1}s — complete", started.elapsed().as_secs_f32())
    } else {
        format!(
            "t={:.1}s — streaming… (stop_reason: {:?})",
            started.elapsed().as_secs_f32(),
            parser.stop_reason()
        )
    }
}

// -------------------------------------------------------------- scenes

fn scene_one_live_call(pace: Duration) {
    header("Scene 1 — live tool call with speculative dispatch");
    let mut panel = Panel::new();
    let doc = r#"{"tool": "read_file", "path": "src/main.rs", "lines": 120}"#;
    let started = Instant::now();
    let mut parser = Parser::new();
    let mut s = Session::new();

    for chunk in doc.as_bytes().chunks(4) {
        s.feed_chunk(&mut parser, chunk);
        // Speculative dispatch: the moment `path` completes, execute —
        // while the stream is still open.
        if !s.dispatched && s.fields.iter().any(|f| f.0 == "path" && f.1 != "…") {
            s.dispatched = true;
            let path = &s.fields.iter().find(|f| f.0 == "path").unwrap().1;
            s.log.push(format!(
                "⚡ dispatched read_file({path:?}) — stream still open"
            ));
        }
        s.render(&mut panel, &status_for(&parser, started));
        sleep(pace);
    }
    let value = parser.finish().expect("scene 1 must finish cleanly");
    s.log.push(format!("✓ finish: {value}"));
    s.render(&mut panel, "done");
    sleep(pace.max(Duration::from_millis(400)));
}

fn scene_two_truncation_salvage(pace: Duration) {
    header("Scene 2 — stream cut off mid-args (max_tokens style): salvage");
    let mut panel = Panel::new();
    let doc = r#"{"tool": "write_file", "path": "out.txt", "content": "hello world"}"#;
    // Simulate the model stopping early: feed ~65% of the document.
    let cut = doc.len() * 13 / 20;
    let started = Instant::now();
    let mut parser = Parser::new();
    let mut s = Session::new();

    for chunk in doc.as_bytes()[..cut].chunks(4) {
        s.feed_chunk(&mut parser, chunk);
        s.render(&mut panel, &status_for(&parser, started));
        sleep(pace);
    }

    // Salvage BEFORE finish (finish consumes the parser): the snapshot is
    // the best-effort value — the incomplete `content` pair is dropped,
    // the confirmed `tool`/`path` survive.
    let salvage = parser.snapshot().to_string();
    let finish_result = match parser.finish() {
        Ok(_) => "Ok(..)".to_string(),
        Err(e) => format!("Err({e})"),
    };
    s.log
        .push(format!("♻ salvaged {salvage} — finish: {finish_result}"));
    s.render(&mut panel, "truncated");
    sleep(pace.max(Duration::from_millis(400)));
}

fn scene_three_poisoned(pace: Duration) {
    header("Scene 3 — poisoned stream: stop_reason and the frozen snapshot");
    let mut panel = Panel::new();
    // Two top-level documents: the second one poisons the stream.
    let doc = r#"{"tool": "rm", "dry_run": true} {"tool": "evil"}"#;
    let started = Instant::now();
    let mut parser = Parser::new();
    let mut s = Session::new();

    for chunk in doc.as_bytes().chunks(4) {
        s.feed_chunk(&mut parser, chunk);
        s.render(&mut panel, &status_for(&parser, started));
        sleep(pace);
    }

    let stop = parser.stop_reason();
    // Snapshot reads the frozen state: the FIRST document survives.
    let first_doc = parser.snapshot().to_string();
    let finish_result = match parser.finish() {
        Ok(_) => "Ok(..)".to_string(),
        Err(e) => format!("Err({e})"),
    };
    s.log.push(format!(
        "⛔ frozen snapshot keeps doc #1: {first_doc} — finish: {finish_result}"
    ));
    s.render(
        &mut panel,
        &format!(
            "stopped: {} (durable via stop_reason())",
            stop.unwrap_or("?")
        ),
    );
    sleep(pace.max(Duration::from_millis(400)));
}

fn main() {
    let fast = std::env::args().any(|a| a == "--fast");
    let pace = if fast {
        Duration::ZERO
    } else {
        Duration::from_millis(28)
    };

    scene_one_live_call(pace);
    scene_two_truncation_salvage(pace);
    scene_three_poisoned(pace);
}
