use super::*;
use crate::{events::Message, models::DirEntry};
use ratatui::{backend::TestBackend, Terminal};

#[test]
fn file_preview_only_changes_spare_cells_inside_its_folder() {
    let mut app = App::new(Default::default(), "/root".into());
    let render = |app: &mut App, filename: &str| {
        let mut root = DirEntry::new(app.current_dir.clone(), true);
        let mut folder = DirEntry::new(root.path.join("photos"), true);
        folder.add_child(DirEntry::new(folder.path.join(filename), false).with_size(512, false));
        root.add_child(folder);
        root.add_child(DirEntry::new(root.path.join("music"), true).with_size(256, false));
        app.update(Message::ScanComplete(root));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| render_ui(frame, app)).unwrap();
        terminal.backend().buffer().clone()
    };

    let hidden = render(&mut app, &"a".repeat(100));
    let tiles = app.tiles.clone();
    let visible = render(&mut app, "photo.jpg");
    assert_eq!(app.tiles, tiles);
    assert_eq!(tiles.len(), 2);

    let folder = tiles[0].1;
    let preview_y = folder.y + 4; // Top border, folder name, size, blank row.
    let mut preview = String::new();
    for y in 0..visible.area.height {
        for x in 0..visible.area.width {
            if y == preview_y && x > folder.x && x < folder.right() - 1 {
                preview.push_str(visible[(x, y)].symbol());
            } else {
                assert_eq!(visible[(x, y)], hidden[(x, y)], "changed cell ({x}, {y})");
            }
        }
    }
    assert!(preview.starts_with("  photo.jpg"));
    assert!(preview.ends_with("512B"));
}

#[test]
fn memory_process_list_is_scoped_to_selected_family() {
    use crate::models::dir_entry::ProcessMemory;
    let mut app = App::new(Default::default(), "processes".into());
    app.process_memory = true;
    let mut root = DirEntry::new("processes".into(), true);
    let make = |pid, name: &str, family| {
        let mut node = DirEntry::new(format!("processes/{pid}").into(), family);
        node.process = Some(Box::new(ProcessMemory {
            pid,
            name: name.into(),
            power: None,
            rss: 4096,
            swap: None,
        }));
        node
    };
    let mut family = make(42, "parent", true);
    family.add_child(make(43, "child", false));
    root.add_child(family);
    root.add_child(make(44, "unrelated", false));
    app.update(Message::ScanComplete(root));
    app.update(Message::ToggleFiles);
    assert!(
        matches!(&app.state, crate::app::AppState::Processes { rows, .. } if rows.len() == 2 && rows[1].0 == 1 && rows[1].1.pid == 43)
    );
    let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
    terminal.draw(|frame| render_ui(frame, &mut app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    for label in ["PID", "RSS", "Swap", "parent", "child", "4.00KB", "—"] {
        assert!(text.contains(label));
    }
    assert!(!text.contains("unrelated"));
}

#[test]
fn switching_size_reorders_files_and_tiles_without_losing_focus() {
    use crate::app::AppState;
    let mut app = App::new(Default::default(), "/virtual".into());
    let mut root = DirEntry::new(app.current_dir.clone(), true);
    let mut vm = DirEntry::new(root.path.join("vm"), true);
    let mut image = DirEntry::new(vm.path.join("disk.raw"), false).with_size(0, false);
    image.usage.logical = 10 << 30;
    vm.add_child(image);
    vm.add_child(DirEntry::new(vm.path.join("data"), false).with_size(1 << 20, false));
    vm.finalize();
    let path = vm.path.clone();
    root.add_child(vm);
    let mut media = DirEntry::new(root.path.join("media"), true);
    media.add_child(DirEntry::new(media.path.join("movie"), false).with_size(4 << 20, false));
    root.add_child(media);
    root.finalize();
    app.update(Message::ScanComplete(root));
    app.selection.select(path.clone(), 1);
    let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
    let mut render = |app: &mut App| {
        terminal.draw(|frame| render_ui(frame, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>()
    };
    assert!(render(&mut app).contains("Allocated"));
    assert!(app.tiles[0].1.area() > app.tiles[1].1.area());
    app.update(Message::ToggleFiles);
    assert!(render(&mut app).contains("[SPARSE]"));
    assert_eq!(app.focused_entry().unwrap().name(), "data");
    app.update(Message::ToggleSize);
    assert!(matches!(app.state, AppState::Files { cursor: 1, .. }));
    assert_eq!(app.focused_entry().unwrap().name(), "data");
    app.update(Message::Navigate(crate::models::selection::Direction::Up));
    app.update(Message::Inspect);
    let text = render(&mut app);
    for label in [
        "Allocated:",
        "Logical:",
        "Allocation ratio: 0.0%",
        "[SPARSE]",
    ] {
        assert!(text.contains(label), "{text}");
    }
    app.update(Message::GoUp);
    app.update(Message::ToggleFiles);
    assert!(render(&mut app).contains("Logical"));
    assert_eq!(app.get_selected_entry().unwrap().path, path);
    assert_eq!(app.tiles[0].0, 0);
    assert_eq!(
        app.get_current_tree().unwrap().children.as_ref().unwrap()[0].path,
        path
    );
    assert!(app.tiles[0].1.area() > app.tiles[1].1.area());
}

#[test]
fn refresh_preserves_logical_file_focus_and_back_navigation() {
    use crate::app::{AppState, Command};
    use crate::scanner::ScanSource;
    let mut app = App::new(Default::default(), "/root".into());
    let mut root = DirEntry::new(app.current_dir.clone(), true);
    let mut folder = DirEntry::new(root.path.join("sub"), true);
    let file = folder.path.join("old");
    folder.add_child(DirEntry::new(file.clone(), false).with_size(1, false));
    root.add_child(folder.clone());
    app.update(Message::ScanComplete(root));
    app.update(Message::EnterDirectory);
    app.update(Message::ToggleSize);
    app.update(Message::ToggleFiles);
    assert_eq!(app.focused_entry().unwrap().path, file);
    assert!(matches!(app.update(Message::Refresh), Command::Refresh));
    let mut new = DirEntry::new(folder.path.join("new"), false).with_size(0, false);
    new.usage.logical = 100;
    folder.add_child(new);
    let dir = folder.path.clone();
    app.update(Message::ScanComplete(folder));
    app.restore_disk_selection(None, Some((dir, Some(file.clone()))));
    assert!(matches!(app.state, AppState::Files { cursor: 1, .. }));
    assert_eq!(app.focused_entry().unwrap().path, file);
    assert_eq!(app.get_current_tree().unwrap().total_size, 101);
    app.scan_source = Some(ScanSource::Cached(0));
    let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
    terminal.draw(|frame| render_ui(frame, &mut app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(text.contains("Logical | Cached"));
    app.update(Message::GoUp);
    assert!(matches!(app.update(Message::GoUp), Command::Refresh));
    assert_eq!(app.current_dir, std::path::Path::new("/root"));
}
