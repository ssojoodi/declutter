use crate::models::dir_entry::SizeMode;
use std::path::PathBuf;

use crate::config::Config;
use crate::events::Message;
use crate::models::selection::Direction;
use crate::models::{DirEntry, Selection};

#[derive(Debug)]
pub enum AppState {
    Loading {
        folder: PathBuf,
        tick: usize,
    },
    Exploring,
    Processes {
        rows: Vec<(usize, crate::models::dir_entry::ProcessMemory)>,
        cursor: usize,
    },
    Files {
        folder: PathBuf,
        indices: Vec<usize>,
        cursor: usize,
    },
    Error(String),
}

#[derive(Clone, Copy)]
pub enum PowerUnit {
    Watts,
    CpuShare,
}

impl PowerUnit {
    pub fn format(self, value: u64) -> String {
        match self {
            Self::Watts => format!("{:.3} W", value as f64 / 1_000_000.0),
            Self::CpuShare => format!("{:.2}%", value as f64 / 100.0),
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Watts => "Est. CPU package power",
            Self::CpuShare => "CPU-time share (watts unavailable)",
        }
    }
}

pub struct App {
    pub power: Option<PowerUnit>,
    pub sample_window: std::time::Duration,
    pub(crate) tiles: Vec<(usize, ratatui::layout::Rect)>,
    pub state: AppState,
    pub inspecting: bool,
    pub size_mode: SizeMode,
    pub process_memory: bool,
    pub scan_source: Option<crate::scanner::ScanSource>,
    pub config: Config,
    pub current_dir: PathBuf,
    pub dir_tree: Option<DirEntry>,
    pub selection: Selection,
    pub history: Vec<PathBuf>,
}

pub enum Command {
    None,
    Refresh,
    OpenShell(PathBuf),
    Quit,
}

impl App {
    pub fn new(config: Config, start_dir: PathBuf) -> Self {
        Self {
            state: AppState::Loading {
                folder: start_dir.clone(),
                tick: 0,
            },
            tiles: Vec::new(),
            inspecting: false,
            size_mode: SizeMode::Allocated,
            process_memory: false,
            scan_source: None,
            power: None,
            sample_window: std::time::Duration::ZERO,
            config,
            current_dir: start_dir.clone(),
            dir_tree: None,
            selection: Selection::new(),
            history: vec![],
        }
    }

    fn folder(&self) -> Option<&DirEntry> {
        self.get_selected_entry()
            .or_else(|| self.get_current_tree())
    }

    pub fn focused_entry(&self) -> Option<&DirEntry> {
        let folder = self.folder()?;
        match &self.state {
            AppState::Files {
                indices, cursor, ..
            } => folder.children.as_ref()?.get(*indices.get(*cursor)?),
            AppState::Exploring => Some(folder),
            _ => None,
        }
    }

    fn open_files(&mut self, focus: Option<PathBuf>) {
        if let Some(folder) = self.folder() {
            let children = folder.children.as_deref().unwrap_or_default();
            let indices: Vec<_> = children
                .iter()
                .enumerate()
                .filter_map(|(i, e)| (!e.is_dir).then_some(i))
                .collect();
            let cursor = indices
                .iter()
                .position(|&i| Some(&children[i].path) == focus.as_ref())
                .unwrap_or(0);
            self.state = AppState::Files {
                folder: folder.path.clone(),
                indices,
                cursor,
            };
        }
    }

    pub fn restore_disk_selection(
        &mut self,
        selected: Option<PathBuf>,
        files: Option<(PathBuf, Option<PathBuf>)>,
    ) {
        if let Some((index, entry)) = self
            .dir_tree
            .iter()
            .flat_map(|t| t.children.iter().flatten())
            .enumerate()
            .find(|(_, e)| Some(&e.path) == selected.as_ref())
        {
            self.selection.select(entry.path.clone(), index);
        }
        if let Some((folder, focus)) = files {
            if self.folder().is_some_and(|entry| entry.path == folder) {
                self.open_files(focus);
            }
        }
    }

    pub fn update(&mut self, msg: Message) -> Command {
        if self.inspecting {
            match msg {
                Message::GoUp | Message::Inspect => {
                    self.inspecting = false;
                    return Command::None;
                }
                Message::Quit | Message::ToggleSize => {}
                _ => return Command::None,
            }
        }
        match msg {
            Message::ScanComplete(mut tree) => {
                if !self.process_memory && self.size_mode == SizeMode::Logical {
                    tree.set_mode(self.size_mode);
                }
                self.current_dir.clone_from(&tree.path);
                self.dir_tree = Some(tree);
                self.state = AppState::Exploring;
                self.select_first();
                Command::None
            }

            Message::ScanError(err) => {
                self.state = AppState::Error(err);
                Command::None
            }

            Message::ToggleFiles => {
                match &self.state {
                    AppState::Files { .. } | AppState::Processes { .. } => {
                        self.state = AppState::Exploring
                    }
                    AppState::Exploring => {
                        if self.process_memory {
                            if let Some(selected) = self.get_selected_entry() {
                                let mut rows = Vec::new();
                                let mut pending = vec![(0, selected)];
                                while let Some((depth, node)) = pending.pop() {
                                    if let Some(process) = &node.process {
                                        rows.push((depth, (**process).clone()));
                                    }
                                    for child in node.children.iter().flatten().rev() {
                                        // The self tile duplicates the family parent's own measurement.
                                        if child.path.parent() != Some(node.path.as_path()) {
                                            pending.push((depth + 1, child));
                                        }
                                    }
                                }
                                self.state = AppState::Processes { rows, cursor: 0 };
                            }
                            return Command::None;
                        }
                        self.open_files(None);
                    }
                    _ => {}
                }
                Command::None
            }
            Message::Navigate(direction) => {
                let list = match &mut self.state {
                    AppState::Files {
                        indices, cursor, ..
                    } => Some((indices.len(), cursor)),
                    AppState::Processes { rows, cursor } => Some((rows.len(), cursor)),
                    _ => None,
                };
                if let Some((len, cursor)) = list {
                    match direction {
                        Direction::Up => *cursor = cursor.saturating_sub(1),
                        Direction::Down => *cursor = (*cursor + 1).min(len.saturating_sub(1)),
                        _ => {}
                    }
                    return Command::None;
                }
                if matches!(self.state, AppState::Exploring) {
                    self.navigate(direction);
                }
                Command::None
            }

            Message::EnterDirectory => {
                if matches!(self.state, AppState::Exploring) {
                    let selected_path = self
                        .get_selected_entry()
                        .filter(|e| e.is_dir && e.children.is_some())
                        .map(|e| e.path.clone());

                    if let Some(path) = selected_path {
                        self.history.push(self.current_dir.clone());
                        self.current_dir = path;
                        self.select_first();
                    }
                }
                Command::None
            }

            Message::GoUp
                if matches!(
                    self.state,
                    AppState::Files { .. } | AppState::Processes { .. }
                ) =>
            {
                self.update(Message::ToggleFiles)
            }
            Message::GoUp => {
                if matches!(self.state, AppState::Exploring | AppState::Error(_)) {
                    if let Some(parent) = self.history.pop() {
                        let previous = std::mem::replace(&mut self.current_dir, parent);
                        self.selection.select(previous, 0);
                        // A nested refresh replaces the active tree. Rebuild its parent
                        // only when navigating back, keeping hard-link accounting local.
                        if !self.process_memory && self.get_current_tree().is_none() {
                            return Command::Refresh;
                        }
                    }
                }
                Command::None
            }

            Message::Inspect => {
                self.inspecting = !self.process_memory && self.focused_entry().is_some();
                Command::None
            }
            Message::ToggleSize => {
                if !self.process_memory
                    && matches!(self.state, AppState::Files { .. } | AppState::Exploring)
                {
                    let focus = self.focused_entry().map(|entry| entry.path.clone());
                    self.size_mode = match self.size_mode {
                        SizeMode::Allocated => SizeMode::Logical,
                        SizeMode::Logical => SizeMode::Allocated,
                    };
                    if let Some(tree) = &mut self.dir_tree {
                        tree.set_mode(self.size_mode);
                    }
                    if matches!(self.state, AppState::Files { .. }) {
                        self.open_files(focus);
                    }
                }
                Command::None
            }
            Message::OpenShell if !self.process_memory => match self.state {
                AppState::Exploring => {
                    let folder = self
                        .get_selected_entry()
                        .filter(|entry| entry.is_dir)
                        .map_or(&self.current_dir, |entry| &entry.path);
                    Command::OpenShell(folder.clone())
                }
                _ => Command::None,
            },
            Message::OpenShell => Command::None,
            Message::Refresh => Command::Refresh,
            Message::Quit => Command::Quit,
        }
    }

    pub fn get_selected_entry(&self) -> Option<&DirEntry> {
        let current_tree = self.get_current_tree()?;
        let children = current_tree.children.as_ref()?;

        if let Some(ref selected_path) = self.selection.path {
            children.iter().find(|e| &e.path == selected_path)
        } else {
            children.iter().find(|e| e.is_dir)
        }
    }

    pub fn get_current_tree(&self) -> Option<&DirEntry> {
        let tree = self.dir_tree.as_ref()?;

        if tree.path == self.current_dir {
            return Some(tree);
        }

        self.find_entry_by_path(&tree, &self.current_dir)
    }

    fn find_entry_by_path<'a>(&self, entry: &'a DirEntry, path: &PathBuf) -> Option<&'a DirEntry> {
        if &entry.path == path {
            return Some(entry);
        }

        if let Some(ref children) = entry.children {
            for child in children {
                if let Some(found) = self.find_entry_by_path(child, path) {
                    return Some(found);
                }
            }
        }

        None
    }

    fn select_first(&mut self) {
        if let Some(tree) = self.get_current_tree() {
            if let Some(children) = &tree.children {
                if let Some((index, first)) = children
                    .iter()
                    .enumerate()
                    .find(|(_, entry)| entry.is_dir || self.process_memory)
                {
                    self.selection.select(first.path.clone(), index);
                    return;
                }
            }
        }
        self.selection.clear();
    }

    fn navigate(&mut self, direction: Direction) {
        let Some(&(_, from)) = self.tiles.iter().find(|(i, _)| *i == self.selection.index) else {
            return;
        };
        let center = |start: u16, length: u16| 2 * i32::from(start) + i32::from(length);
        let mut best = None;
        for &(i, to) in &self.tiles {
            let (a, b, c, d, forward) = match direction {
                Direction::Left | Direction::Right => (
                    from.y,
                    from.height,
                    to.y,
                    to.height,
                    if direction == Direction::Right {
                        i32::from(to.x) - i32::from(from.right())
                    } else {
                        i32::from(from.x) - i32::from(to.right())
                    },
                ),
                Direction::Up | Direction::Down => (
                    from.x,
                    from.width,
                    to.x,
                    to.width,
                    if direction == Direction::Down {
                        i32::from(to.y) - i32::from(from.bottom())
                    } else {
                        i32::from(from.y) - i32::from(to.bottom())
                    },
                ),
            };
            if forward < 0 {
                continue;
            }
            let overlap = a.max(c) < (a + b).min(c + d);
            let rank = (!overlap, forward, (center(a, b) - center(c, d)).abs(), i);
            if best.is_none_or(|prev| rank < prev) {
                best = Some(rank);
            }
        }
        if let Some((_, _, _, i)) = best {
            let path = self.get_current_tree().unwrap().children.as_ref().unwrap()[i]
                .path
                .clone();
            self.selection.select(path, i);
        }
    }
}
