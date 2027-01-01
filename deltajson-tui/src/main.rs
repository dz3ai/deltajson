//! djdb — interactive debugger for deltajson streaming parses.
//!
//! Usage: `djdb <file>` | `--stdin` | `--sample` [--chunk-size N]

use deltajson_tui::model::App;
use deltajson_tui::ui;

const SAMPLE: &str = r#"{"tool": "read_file", "path": "src/main.rs", "lines": 120}"#;

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn help_flag_prints_usage() {
        match parse_cli(&args(&["--help"])) {
            CliOutcome::Print(text) => assert!(text.contains("Usage")),
            CliOutcome::Run(_) => panic!("--help must print, not run"),
        }
    }

    #[test]
    fn short_help_flag_prints_usage() {
        assert!(matches!(parse_cli(&args(&["-h"])), CliOutcome::Print(_)));
    }

    #[test]
    fn version_flag_prints_version() {
        match parse_cli(&args(&["--version"])) {
            CliOutcome::Print(text) => {
                assert!(text.contains("djdb"));
                assert!(text.contains(env!("CARGO_PKG_VERSION")));
            }
            CliOutcome::Run(_) => panic!("--version must print, not run"),
        }
    }

    #[test]
    fn sample_with_chunk_size_parses() {
        match parse_cli(&args(&["--sample", "--chunk-size", "6"])) {
            CliOutcome::Run(cli) => {
                assert!(matches!(cli.source, InputSource::Sample));
                assert_eq!(cli.chunk_size, 6);
            }
            CliOutcome::Print(_) => panic!("sample should run"),
        }
    }

    #[test]
    fn file_arg_becomes_file_source() {
        match parse_cli(&args(&["doc.json"])) {
            CliOutcome::Run(cli) => {
                assert!(matches!(cli.source, InputSource::File(_)));
                assert_eq!(cli.chunk_size, 16);
            }
            CliOutcome::Print(_) => panic!("file should run"),
        }
    }

    #[test]
    fn stdin_flag_becomes_stdin_source() {
        assert!(matches!(
            parse_cli(&args(&["--stdin"])),
            CliOutcome::Run(Cli {
                source: InputSource::Stdin,
                ..
            })
        ));
    }

    #[test]
    fn help_wins_over_other_args() {
        assert!(matches!(
            parse_cli(&args(&["--sample", "--help"])),
            CliOutcome::Print(_)
        ));
    }

    #[test]
    fn no_args_is_run_with_no_source() {
        match parse_cli(&args(&[])) {
            CliOutcome::Run(cli) => assert!(matches!(cli.source, InputSource::None)),
            CliOutcome::Print(_) => panic!("no args should reach the run path"),
        }
    }
}

/// Where the JSON to debug comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum InputSource {
    /// No source given yet (main reports usage on stderr).
    None,
    /// A file path.
    File(String),
    /// Read the JSON from stdin.
    Stdin,
    /// The built-in sample document.
    Sample,
}

/// A parsed, ready-to-run CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cli {
    source: InputSource,
    chunk_size: usize,
}

/// What the process should do with the command line it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CliOutcome {
    /// Start the debugger.
    Run(Cli),
    /// Print this text to stdout and exit successfully.
    Print(String),
}

fn usage() -> String {
    format!(
        "djdb {} — interactive debugger for deltajson streaming parses\n\
         \n\
         Usage:\n\
         \x20 djdb <file>              debug a JSON file\n\
         \x20 djdb --stdin             read JSON from stdin\n\
         \x20 djdb --sample            debug the built-in sample\n\
         \x20 --chunk-size N           bytes per replay chunk (default 16)\n\
         \x20 djdb --help | --version\n\
         \n\
         Keys: n step · N step 10 · space play/pause · r reset · q quit",
        env!("CARGO_PKG_VERSION")
    )
}

/// Parse the CLI. `--help`/`-h` and `--version`/`-V` win over everything
/// else (no more panicking on `--help` because it looked like a filename).
fn parse_cli(args: &[String]) -> CliOutcome {
    if args.iter().any(|a| matches!(a.as_str(), "--help" | "-h")) {
        return CliOutcome::Print(usage());
    }
    if args
        .iter()
        .any(|a| matches!(a.as_str(), "--version" | "-V"))
    {
        return CliOutcome::Print(format!("djdb {}", env!("CARGO_PKG_VERSION")));
    }
    let mut source = InputSource::None;
    let mut chunk_size = 16usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--chunk-size" => {
                i += 1;
                chunk_size = args
                    .get(i)
                    .and_then(|v| v.parse().ok())
                    .expect("--chunk-size needs a number");
            }
            "--stdin" => source = InputSource::Stdin,
            "--sample" => source = InputSource::Sample,
            other => source = InputSource::File(other.to_string()),
        }
        i += 1;
    }
    CliOutcome::Run(Cli { source, chunk_size })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_cli(&args) {
        CliOutcome::Print(text) => {
            println!("{text}");
            return;
        }
        CliOutcome::Run(cli) => cli,
    };
    let doc = match cli.source {
        InputSource::Stdin => {
            use std::io::Read;
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).expect("read stdin");
            s
        }
        InputSource::Sample => SAMPLE.to_string(),
        InputSource::File(path) => {
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
        }
        InputSource::None => {
            eprintln!("pass a file, --stdin or --sample (see --help)");
            std::process::exit(2);
        }
    };

    let mut app = App::load(&doc, cli.chunk_size);
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut app);
    ratatui::restore();
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        terminal.draw(|f| ui::draw(f, app))?;
        // Handle input with a short poll so auto-play advances smoothly.
        if crossterm::event::poll(std::time::Duration::from_millis(100))? {
            if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
                if key.kind == crossterm::event::KeyEventKind::Press {
                    use crossterm::event::KeyCode;
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                        KeyCode::Char('n') => app.step(1),
                        KeyCode::Char('N') => app.step(10),
                        KeyCode::Char(' ') => app.toggle_play(),
                        KeyCode::Char('r') => app.reset(),
                        _ => {}
                    }
                }
            }
        }
        if app.playing {
            // Auto-play stops when the stream end has been processed.
            if app.cursor() < app.total_chunks() || !app.finished {
                app.step(1);
            }
            if app.finished {
                app.playing = false;
            }
        }
    }
}
