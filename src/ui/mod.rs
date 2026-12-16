mod format;
use format::fit_label;
pub mod colors;
pub mod components;

use crate::app::App;
use ratatui::{
    layout::{Constraint, Direction, Layout},
    Frame,
};

pub fn render_ui(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Breadcrumb
            Constraint::Min(0),    // Main content
            Constraint::Length(1 + components::status_bar::help_height(app, f.area().width)), // Status bar
        ])
        .split(f.area());

    components::breadcrumb::render(f, chunks[0], app);
    if let crate::app::AppState::Processes { rows, cursor } = &app.state {
        components::explorer::render_processes(f, chunks[1], rows, *cursor, app.power);
        components::status_bar::render(f, chunks[2], app);
        return;
    }
    if let crate::app::AppState::Files {
        folder,
        indices,
        cursor,
    } = &app.state
    {
        if let Some(source) = app.get_selected_entry().or_else(|| app.get_current_tree()) {
            components::explorer::render_files(
                f,
                chunks[1],
                folder,
                source.children.as_deref().unwrap_or_default(),
                indices,
                *cursor,
            );
        }
        components::status_bar::render(f, chunks[2], app);
        if app.inspecting {
            components::inspector::render(f, app);
        }
        return;
    }
    app.tiles = app
        .get_current_tree()
        .and_then(|tree| tree.children.as_ref())
        .map(|children| {
            crate::algorithms::treemap::tiles(
                children
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.is_dir || app.process_memory)
                    .map(|(i, e)| (i, e.total_size)),
                chunks[1],
                app.process_memory,
            )
        })
        .unwrap_or_default();
    if let Some(children) = app
        .get_current_tree()
        .and_then(|tree| tree.children.as_ref())
    {
        let selected = app
            .tiles
            .iter()
            .find(|(i, _)| app.selection.is_selected(&children[*i].path))
            .or(app.tiles.first())
            .map(|(i, _)| (*i, children[*i].path.clone()));
        if let Some((index, path)) = selected {
            app.selection.select(path, index);
        } else {
            app.selection.clear();
        }
    }
    components::explorer::render(f, chunks[1], app);
    components::status_bar::render(f, chunks[2], app);

    // Render overlays
    if app.inspecting {
        components::inspector::render(f, app);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ui.rs"]
mod tests;

pub fn render_measurement(
    frame: &mut Frame,
    elapsed: std::time::Duration,
    window: std::time::Duration,
    power: bool,
) {
    use ratatui::{
        layout::Alignment,
        style::{Color, Style},
        widgets::{Gauge, Paragraph},
    };

    let area = frame.area();
    let width = area.width.min(46);
    let bar = ratatui::layout::Rect::new(
        area.x + (area.width - width) / 2,
        area.y + area.height.saturating_sub(4) / 2,
        width,
        area.height.min(4),
    );
    let rows = Layout::vertical([Constraint::Length(1); 4]).split(bar);
    frame.render_widget(
        Paragraph::new(if power {
            "POWER IN MOTION"
        } else {
            "MEMORY IN MOTION"
        })
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Cyan)),
        rows[0],
    );
    let remaining = window.saturating_sub(elapsed).as_secs_f64().ceil() as u64;
    frame.render_widget(
        Gauge::default()
            .gauge_style(Style::default().fg(Color::Cyan))
            .ratio((elapsed.as_secs_f64() / window.as_secs_f64()).min(1.0))
            .label(format!("{remaining}s remaining")),
        rows[2],
    );
    frame.render_widget(
        Paragraph::new(if power {
            "Sampling CPU activity  ·  Q quit"
        } else {
            "Sampling process RSS  ·  Q quit"
        })
        .alignment(Alignment::Center),
        rows[3],
    );
}
