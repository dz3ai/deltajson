//! Feed a document in tiny chunks and watch the snapshot evolve —
//! this is the "live tool-call args" view an agent UI renders.

use deltajson::Parser;

fn main() {
    let doc = br#"{"path": "src/main.rs", "content": "fn main() {}"}"#;
    let mut p = Parser::new();
    let mut n = 0;
    for chunk in doc.chunks(7) {
        p.feed(chunk);
        n += 1;
        println!("chunk {n:3}: {}", p.snapshot());
    }
    println!("finish: {}", p.finish().unwrap());
}
