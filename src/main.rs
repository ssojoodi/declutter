use anyhow::{Context, Result};
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{self, IsTerminal};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use declutter::{
    app::{App, AppState, Command},
    config::Config,
    events::{handle_key_event, Message},
    scanner::{clear_cache, CachePolicy, ScanSource, Scanner},
    ui::render_ui,
};

mod process_memory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Disk(CachePolicy),
    Memory,
    Power,
    Clear,
    Help,
}

fn parse_args(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<(Mode, Option<PathBuf>)> {
    let mut mode = Mode::Disk(CachePolicy::Normal);
    let mut folder = None;
    let mut options = true;
    for arg in args {
        if options && arg == "--" {
            options = false;
            continue;
        }
        if options && arg.as_encoded_bytes().starts_with(b"-") {
            let next = match arg.to_str() {
                Some("-h" | "--help") => return Ok((Mode::Help, None)),
                Some("--mem" | "--memory") => Mode::Memory,
                Some("--power") => Mode::Power,
                Some("--clear-cache") => Mode::Clear,
                Some("--refresh") => Mode::Disk(CachePolicy::Refresh),
                Some("--no-cache") => Mode::Disk(CachePolicy::Bypass),
                _ => anyhow::bail!(
                    "Unknown option {}. Run declutter --help for usage.",
                    arg.to_string_lossy()
                ),
            };
            anyhow::ensure!(
                mode == Mode::Disk(CachePolicy::Normal),
                "Choose only one mode or cache option. Run declutter --help for usage."
            );
            mode = next;
        } else {
            anyhow::ensure!(
                folder.is_none(),
                "Expected one folder. Run declutter --help for usage."
            );
            folder = Some(PathBuf::from(arg));
        }
    }
    anyhow::ensure!(
        folder.is_none() || matches!(mode, Mode::Disk(_)),
        "This option does not accept a folder."
    );
    Ok((mode, folder))
}

fn main() -> Result<()> {
    let (mode, folder) = parse_args(std::env::args_os().skip(1))?;
    if mode == Mode::Help {
        println!(
            "Declutter — disk, memory and power treemaps

Usage:
  declutter [FOLDER]            Scan a folder (default: current directory)
  declutter --refresh [FOLDER]  Rescan and replace cached results
  declutter --no-cache [FOLDER] Skip cache reads and writes for this session
  declutter --clear-cache       Clear all saved folder scans and exit
  declutter --mem, --memory     Sample Linux process memory for 5 seconds
  declutter --power             Estimate Linux CPU package power by process (5 seconds)
  declutter -- FOLDER           Scan a folder whose name starts with a dash
  declutter -h, --help          Show this help

Press R to rescan the current folder or refresh process measurements."
        );
        return Ok(());
    }
    if mode == Mode::Clear {
        let count = clear_cache().context("Could not clear the scan cache")?;
        println!("Cleared {count} cached scans.");
        return Ok(());
    }
    if !io::stdout().is_terminal() {
        std::process::exit(1);
    }

    // Load configuration
    let config = Config::load()?;

    // Get starting directory
    let start_dir = folder
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Create app
    let mut app = App::new(config.clone(), start_dir);

    let result = explore(&mut terminal, &mut app, mode);

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Some(folder) = result? {
        let shell = std::env::var_os("SHELL")
            .filter(|shell| !shell.is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        eprintln!(concat!(
            "+-- NESTED SHELL --------------------+\n",
            "| Type exit to return to your shell. |\n",
            "+------------------------------------+",
        ));
        let mut command = std::process::Command::new(&shell);
        if std::path::Path::new(&shell)
            .file_name()
            .is_some_and(|name| name == "bash")
        {
            // Give only this Bash process an rcfile, while still loading the user's prompt.
            command
                .args(["-c", r#"exec "$0" --rcfile /dev/fd/3 -i 3<<<"$1""#])
                .arg(&shell)
                .arg(include_str!("tempshell.bash"));
        } else {
            command.arg("-i");
        }
        return Err(command.current_dir(&folder).exec())
            .with_context(|| format!("Could not open {:?} in {}", shell, folder.display()));
    }
    Ok(())
}

fn measure(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    power: bool,
) -> Result<bool> {
    let window = if app.dir_tree.is_some() {
        process_memory::REFRESH_WINDOW
    } else {
        process_memory::INITIAL_WINDOW
    };
    let started = std::time::Instant::now();
    let worker = thread::Builder::new()
        .name("process-memory".into())
        .spawn(move || {
            use declutter::app::PowerUnit;
            if power {
                process_memory::power(window).map(|(tree, measured)| {
                    (
                        tree,
                        Some(if measured {
                            PowerUnit::Watts
                        } else {
                            PowerUnit::CpuShare
                        }),
                    )
                })
            } else {
                process_memory::sample(window).map(|tree| (tree, None))
            }
        })?;
    while !worker.is_finished() {
        let elapsed = started.elapsed();
        terminal.draw(|frame| declutter::ui::render_measurement(frame, elapsed, window, power))?;
        if event::poll(Duration::from_millis(80))? {
            if let Event::Key(key) = event::read()? {
                if matches!(handle_key_event(key), Some(Message::Quit)) {
                    return Ok(false);
                }
            }
        }
    }
    let (tree, unit) = worker
        .join()
        .map_err(|_| anyhow::anyhow!("Process sampler stopped unexpectedly"))??;
    app.sample_window = window;
    app.history.clear();
    app.power = unit;
    app.update(Message::ScanComplete(tree));
    Ok(true)
}

fn scan_disk(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    policy: CachePolicy,
) -> Result<bool> {
    let scanner = Scanner::new(app.config.clone());
    let selection = app.selection.path.clone();
    let files = if let AppState::Files { folder, .. } = &app.state {
        Some((folder.clone(), app.focused_entry().map(|e| e.path.clone())))
    } else {
        None
    };
    app.state = AppState::Loading {
        folder: app.current_dir.clone(),
        tick: 0,
    };
    app.scan_source = None;
    app.dir_tree = None;
    terminal.draw(|f| render_ui(f, app))?;
    let root = app.current_dir.clone();
    let latest = Arc::new(Mutex::new(root.clone()));
    let worker_folder = Arc::clone(&latest);
    let worker = thread::Builder::new()
        .name("folder-index".into())
        .spawn(move || {
            scanner.scan_with_policy(&root, policy, |path| {
                let mut folder = worker_folder.lock().unwrap();
                folder.clear();
                folder.push(path);
            })
        })?;

    while !worker.is_finished() {
        if event::poll(Duration::from_millis(80))? {
            if let Event::Key(key) = event::read()? {
                if matches!(handle_key_event(key), Some(Message::Quit)) {
                    return Ok(false);
                }
            }
        }
        if let AppState::Loading { folder, tick } = &mut app.state {
            folder.clone_from(&latest.lock().unwrap());
            *tick = tick.wrapping_add(1);
        }
        terminal.draw(|f| render_ui(f, app))?;
    }
    let result = worker
        .join()
        .map_err(|_| anyhow::anyhow!("Indexing thread stopped unexpectedly"))?;
    match result {
        Ok((tree, source)) => {
            app.scan_source = Some(source);
            app.update(Message::ScanComplete(tree));
            app.restore_disk_selection(selection, files);
        }
        Err(error) => {
            app.update(Message::ScanError(error.to_string()));
        }
    }
    Ok(true)
}

fn explore(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    mode: Mode,
) -> Result<Option<PathBuf>> {
    app.process_memory = matches!(mode, Mode::Memory | Mode::Power);
    let mut pending = Some(mode);
    loop {
        if let Some(task) = pending.take() {
            let complete = match task {
                Mode::Disk(policy) => scan_disk(terminal, app, policy)?,
                Mode::Memory | Mode::Power => measure(terminal, app, task == Mode::Power)?,
                _ => unreachable!(),
            };
            if !complete {
                return Ok(None);
            }
        }
        terminal.draw(|f| render_ui(f, app))?;

        if matches!(app.scan_source, Some(ScanSource::Cached(_)))
            && !event::poll(Duration::from_secs(1))?
        {
            continue;
        }
        match event::read()? {
            Event::Key(key) => {
                if let Some(msg) = handle_key_event(key) {
                    match app.update(msg) {
                        Command::None => {}
                        Command::Refresh => {
                            pending = Some(match mode {
                                Mode::Disk(CachePolicy::Normal) => Mode::Disk(CachePolicy::Refresh),
                                other => other,
                            })
                        }
                        Command::Quit => return Ok(None),
                        Command::OpenShell(folder) => return Ok(Some(folder)),
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/cli.rs"]
mod cli_tests;
