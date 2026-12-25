//! Speculative dispatch: start executing a tool the moment its required
//! keys complete — no waiting for the full stream (or the model to stop).
//!
//! Pattern: watch events; when the key you need is followed by its value,
//! fire. Here "executing" = printing, but the shape is exactly what a
//! real harness does.

use deltajson::{Event, Parser};

fn main() {
    let doc = br#"{"command": "rg", "pattern": "TODO", "path": "src"}"#;
    let mut p = Parser::new();
    let mut last_key = None;
    for chunk in doc.chunks(6) {
        p.feed(chunk);
        for event in p.drain_events() {
            match event {
                Event::ObjectKey(k) => last_key = Some(k),
                Event::StringDone(v) if last_key.as_deref() == Some("command") => {
                    // The command is complete: dispatch it now, while the
                    // model is still streaming the rest of the arguments.
                    println!("[dispatch] command ready: {v:?}");
                    last_key = None;
                }
                Event::Truncated(reason) => {
                    println!("[stop] stream truncated: {reason}");
                }
                _ => {}
            }
        }
    }
    println!("[final] {}", p.finish().unwrap());
}
