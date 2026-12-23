use crate::app::App;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Span,
    widgets::Paragraph,
    Frame,
};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let path_str = if let Some(unit) = app.power {
        unit.title().to_owned()
    } else if app.process_memory {
        if app.history.is_empty() {
            format!(
                "Process memory | {}s average RSS",
                app.sample_window.as_secs()
            )
        } else {
            format!(
                "Process memory / {}",
                app.get_current_tree()
                    .map(|tree| tree.name())
                    .unwrap_or_default()
            )
        }
    } else {
        let source = app
            .scan_source
            .map(|s| format!(" | {}", s.label()))
            .unwrap_or_default();
        let prefix = format!("{:?}{} | ", app.size_mode, source);
        let remaining = usize::from(area.width).saturating_sub(prefix.len());
        format!(
            "{prefix}{}",
            crate::ui::fit_label(&app.current_dir.to_string_lossy(), remaining)
        )
    };
    let text = Span::styled(
        crate::ui::fit_label(&path_str, area.width.into()),
        Style::default().fg(Color::Cyan),
    );
    let paragraph = Paragraph::new(text);
    f.render_widget(paragraph, area);
}
