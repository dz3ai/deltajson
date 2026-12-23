//! Async adapter: deltajson's core is synchronous; wrap any byte stream
//! by feeding `AsyncRead` chunks from a tokio task. The library stays
//! dependency-clean — the async glue lives at the call site.

use deltajson::Parser;
use tokio::io::AsyncReadExt;

#[tokio::main]
async fn main() {
    let doc: &[u8] = br#"{"model": "x", "args": {"n": 1}}"#;
    let mut reader = std::io::Cursor::new(doc);
    let mut p = Parser::new();
    let mut buf = [0u8; 11]; // awkward chunk size on purpose
    loop {
        let read = reader.read(&mut buf).await.unwrap();
        if read == 0 {
            break;
        }
        p.feed(&buf[..read]);
        println!("snapshot: {}", p.snapshot());
    }
    println!("finish: {}", p.finish().unwrap());
}
