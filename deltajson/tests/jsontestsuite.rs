//! JSONTestSuite corpus: y_* must be accepted (value identical to
//! serde_json), n_* must be rejected. `cargo test` after running
//! scripts/fetch-jsontestsuite.sh once.

use deltajson::Parser;
use std::fs;
use std::path::PathBuf;

fn fixtures() -> Vec<(String, PathBuf)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/jsontestsuite");
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("y_") || name.starts_with("n_") {
                out.push((name, e.path()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn jsontestsuite_corpus() {
    let fixtures = fixtures();
    assert!(
        !fixtures.is_empty(),
        "no fixtures: run scripts/fetch-jsontestsuite.sh first"
    );
    let mut failures = Vec::new();
    for (name, path) in fixtures {
        let bytes = fs::read(&path).expect("read fixture");
        let mut p = Parser::new();
        p.feed(&bytes);
        let result = p.finish();
        let accepted = result.is_ok();
        let matches_serde = serde_json::from_slice::<serde_json::Value>(&bytes);
        if name.starts_with("y_") {
            match (&result, &matches_serde) {
                (Ok(ours), Ok(serde)) if ours == serde => {}
                _ => failures.push(format!(
                    "{name}: y_ must be accepted and equal serde_json (ours={result:?} serde={:?})",
                    matches_serde.as_ref().ok().map(|v| v.to_string())
                )),
            }
        } else if accepted {
            failures.push(format!(
                "{name}: n_ must be rejected but finish() accepted: {}",
                result.unwrap()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} corpus failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
