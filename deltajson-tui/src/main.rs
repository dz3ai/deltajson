//! djdb — interactive debugger for deltajson streaming parses.
//!
//! Usage: `djdb <file>` | `--stdin` | `--sample` [--chunk-size N]

use deltajson_tui::model::App;
use deltajson_tui::ui;

const SAMPLE: &str = r#"{"tool": "read_file", "path": "src/main.rs", "lines": 120}"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut chunk_size = 16usize;
    let mut input: Option<String> = None;
    let mut use_stdin = false;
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
            "--stdin" => use_stdin = true,
            "--sample" => input = Some(SAMPLE.to_string()),
            other => {
                input = Some(
                    std::fs::read_to_string(other)
                        .unwrap_or_else(|e| panic!("cannot read {other}: {e}")),
                )
            }
        }
        i += 1;
    }
    let doc = if use_stdin {
        use std::io::Read;
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).expect("read stdin");
        s
    } else {
        input.expect("pass a file, --stdin or --sample")
    };

    let mut app = App::load(&doc, chunk_size);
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
