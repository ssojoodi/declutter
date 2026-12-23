use crate::app::{App, AppState};
use crate::ui::format::format_size;
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

fn hints(app: &App) -> &[&str] {
    if app.inspecting {
        return &["S size", "Esc close", "Q quit"];
    }
    match app.state {
        AppState::Exploring if app.process_memory => &[
            "↑↓←→ move",
            "Enter family",
            "Backspace up",
            "F list",
            "R refresh",
            "Q quit",
        ],
        AppState::Processes { .. } => &["↑↓ select", "F/Esc close", "R refresh", "Q quit"],
        AppState::Files { .. } => &[
            "↑↓ select",
            "R refresh",
            "S size",
            "I inspect",
            "F/Esc close",
            "Backspace back",
            "Q quit",
        ],
        AppState::Exploring => &[
            "↑↓←→ move",
            "Space open",
            "Esc/Backspace up",
            "Q quit",
            "F files",
            "R refresh",
            "S size",
            "c open shell",
            "I inspect",
        ],
        AppState::Error(_) => &["R retry", "Esc back", "Q quit"],
        _ => &["Q quit"],
    }
}

fn legend(app: &App, width: u16) -> Vec<String> {
    let mut rows = vec![String::new()];
    for hint in hints(app) {
        let row = rows.last_mut().unwrap();
        if row.is_empty() {
            row.push_str(hint);
        } else if row.chars().count() + 3 + hint.chars().count() <= usize::from(width) {
            row.push_str("   ");
            row.push_str(hint);
        } else {
            rows.push(hint.to_string());
        }
    }
    rows
}

pub fn help_height(app: &App, width: u16) -> u16 {
    legend(app, width).len() as u16
}

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let status = match &app.state {
        AppState::Loading { .. } => "Scanning directory…".to_owned(),
        AppState::Error(msg) => msg.clone(),
        AppState::Processes { rows, cursor } => {
            format!(
                "Process {} of {} · {}s averages",
                cursor + 1,
                rows.len(),
                app.sample_window.as_secs()
            )
        }
        AppState::Exploring if app.power.is_some() => app
            .get_selected_entry()
            .map(|e| format!("{} | {}", e.name(), app.power.unwrap().format(e.total_size)))
            .unwrap_or_else(|| "No active processes".into()),
        AppState::Exploring if app.process_memory => app
            .get_selected_entry()
            .map(|e| format!("{} | {} avg RSS", e.name(), format_size(e.total_size)))
            .unwrap_or_else(|| "No selection".to_owned()),
        AppState::Files {
            indices, cursor, ..
        } if !indices.is_empty() => {
            format!("File {} of {} • largest first", cursor + 1, indices.len())
        }
        AppState::Files { .. } => "0 files".to_owned(),
        AppState::Exploring => app
            .get_selected_entry()
            .map(|e| {
                format!(
                    "{} | {} | {:?}",
                    e.name(),
                    format_size(e.total_size),
                    e.file_type
                )
            })
            .unwrap_or_else(|| "No selection".to_owned()),
    };
    let mut lines = vec![Line::from(Span::styled(
        crate::ui::fit_label(&status, area.width.into()),
        Style::default().fg(Color::Yellow),
    ))];
    lines.extend(legend(app, area.width).into_iter().map(Line::from));
    f.render_widget(Paragraph::new(lines), area);
}
