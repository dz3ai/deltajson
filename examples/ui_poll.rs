//! UI pattern: poll `snapshot()` on a timer, NOT per chunk — each call
//! rebuilds the open content (O(open size)). A 30 Hz timer is plenty.

use deltajson::Parser;
use std::time::{Duration, Instant};

fn main() {
    let doc = br#"{"files": ["a.rs", "b.rs"], "total": 2}"#;
    let mut p = Parser::new();
    let start = Instant::now();
    let mut last_frame = String::new();
    for chunk in doc.chunks(5) {
        p.feed(chunk);
        if start.elapsed() >= Duration::from_millis(20) {
            let frame = p.snapshot().to_string();
            if frame != last_frame {
                println!("[ui] {frame}");
                last_frame = frame;
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    println!("[ui] final: {}", p.finish().unwrap());
}
