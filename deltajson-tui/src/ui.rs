//! ratatui rendering for the debugger. Rendering is smoke-tested with
//! `TestBackend`; logic lives in `model`.

use ratatui::backend::TestBackend;
use ratatui::widgets::{Block, List, ListItem, Paragraph};
use ratatui::Terminal;

use crate::model::App;

/// Render one frame headless (smoke test support).
pub fn draw_to_test(terminal: &mut Terminal<TestBackend>, app: &App) {
    terminal
        .draw(|f| draw(f, app))
        .expect("test backend render");
}

pub fn draw(f: &mut ratatui::Frame, app: &App) {
    let chunks = ratatui::layout::Layout::default()
        .direction(ratatui::layout::Direction::Vertical)
        .constraints([
            ratatui::layout::Constraint::Length(8), // event batch
            ratatui::layout::Constraint::Min(10),   // snapshot
            ratatui::layout::Constraint::Length(3), // status
        ])
        .split(f.area());

    let items: Vec<ListItem> = app
        .batch
        .iter()
        .map(|e| ListItem::new(format!("{e:?}")))
        .collect();
    let list = List::new(items).block(
        Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .title(format!("event batch ({}) ", app.batch.len())),
    );
    f.render_widget(list, chunks[0]);

    let mut snap_text = app.snapshot.clone();
    for d in &app.diagnostics.dropped_pairs {
        snap_text.push_str(&format!("\n⚠ dropped pair: {d}"));
    }
    if app.diagnostics.depth_capped {
        snap_text.push_str("\n▣ depth-capped");
    }
    if let Some(p) = &app.diagnostics.pending_scalar {
        snap_text.push_str(&format!("\n… pending scalar: {p}"));
    }
    let para = Paragraph::new(snap_text).block(
        Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .title("snapshot"),
    );
    f.render_widget(para, chunks[1]);

    let stop = app.parser.stop_reason().unwrap_or("none");
    let status = format!(
        "chunk {}/{} │ playing: {} │ complete: {} │ stop: {stop} │ finish: {} │ [n]ext [N]ext10 [space]play [r]eset [q]uit",
        app.cursor(),
        app.total_chunks(),
        app.playing,
        app.parser_finished(),
        app.finish_text.as_deref().unwrap_or("-"),
    );
    let para = Paragraph::new(status).block(
        Block::default()
            .borders(ratatui::widgets::Borders::ALL)
            .title("status"),
    );
    f.render_widget(para, chunks[2]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::App;

    #[test]
    fn one_frame_smoke() {
        let app = App::load(r#"{"a": [1, "x"]}"#, 8);
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal.draw(|f| draw(f, &app)).expect("render one frame");
    }
}
