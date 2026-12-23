# Declutter - TUI Disk Space Analyzer

![Declutter preview with a blue disk usage treemap](web-page/github-social-preview.png)

A terminal UI tool that visualizes disk space usage in the style of classic defragmentation utilities. Instead of defragmenting, it helps you identify temporary/build files (node_modules, .pycache, target, etc.) that consume significant disk space.

## Features

- **Visual Treemap Interface**: Displays folders as proportionally-sized colored blocks in a grid
- **Smart Classification**: Automatically identifies temporary files (node_modules, target, build, etc.)
- **Color-Coded Display**:
  - Bold blue: Real/source files
  - Light blue: Temporary files
  - Yellow border: Selected item
- **Interactive Navigation**: Browse directories with arrow keys
- **Inspector View**: Detailed statistics for any directory
- **Fast Scanning**: Uses parallel directory traversal with jwalk

## Build targets

Run `make help` from the repository root to list commands. Plain `make` builds the CLI.

| Task | Terminal CLI (macOS and Linux) | [Native macOS app](macos/README.md) (Apple Silicon) |
| --- | --- | --- |
| Build | `make cli-build` | `make macos-build` |
| Test | `make cli-test` | `make macos-test` |
| Install or launch | `make cli-install` installs the CLI | `make macos-run` launches the app |
| Distribute | `make cli-package` creates a tarball in `dist/` | `make macos-release` signs and notarizes `web-page/Declutter.dmg` |

The original commands still work. `build`, `install`, `test` and `package` target the CLI. `release` and `check-release` target the macOS app.

## Build and install the CLI from source

On macOS or Linux, run these commands from the project directory with Rust, Cargo, a native linker, and Make installed.

```sh
make cli-test
make cli-install
~/.local/bin/declutter /path/to/folder
```

The default install location is `~/.local/bin`. Add that directory to your `PATH` to run `declutter` from anywhere. Use `make cli-install PREFIX=/your/prefix` to choose another location. To build without installing, use `cargo build --release --locked` and run `./target/release/declutter`.

## Package the CLI

Run `make cli-package` on each platform you distribute. It creates a versioned archive in `dist/` with the Rust target in its name. Apple Silicon macOS, Intel macOS, and Intel Linux correspond to `aarch64-apple-darwin`, `x86_64-apple-darwin`, and `x86_64-unknown-linux-gnu` respectively. For GNU/Linux releases, build on the oldest glibc baseline you intend to support.

On the receiving machine, extract the matching archive and run these commands inside its directory. The archive contains the compiled executable, `install.sh`, README and license.

```sh
./install.sh
~/.local/bin/declutter
```

You can also run `./declutter` directly from the extracted folder. The installer accepts `PREFIX=/your/prefix ./install.sh`. To uninstall, remove the installed `bin/declutter` from the chosen prefix.

### Keyboard Controls

In both `--mem` and `--power`, press **R** from the treemap or process list to take a new three-second sample and return to the top-level treemap.

- **Arrow Keys** / **hjkl**: Select the neighboring block in that direction
- **f**: Show the selected folder’s direct files, largest first. Use **↑/↓** to scroll and **f**, **Esc**, or **Backspace** to return. In a folder with no subfolders, **f** lists the current folder’s files.
- **Space** / **Enter**: Open selected directory
- **Backspace** / **Esc**: Go up one directory, stopping at the starting folder
- **s** switches between allocated and logical size in disk mode.
- **i** inspects the selected directory or the highlighted file in the **f** list.
- **Esc**: Close inspector view
- **c**: Exit Declutter and open an interactive shell in the selected folder (or the current folder if no subfolder is selected). Exit that shell to return to the original shell.
- **q**: Quit application

## Understanding disk sizes

**Allocated** is the default. A sparse disk image with a logical length of 926 GB
and 16 GB of allocated blocks contributes 16 GB to its folder. Press **s** to see
**Logical** sizes instead. The treemap, file order and temporary-file totals
update from memory. Very small folders get a minimum tile when space permits.

The parallel scanner reads file length and allocated blocks from the same metadata
without reading file contents. On Linux and macOS each reported block represents
512 bytes. The size helper falls back to length on non-Unix platforms. The scanner
sums file sizes into parent folders and caches both totals. Older length-only
snapshots are rebuilt on the next scan. Hard links show their full size individually.
Allocated totals count each device and inode pair once, under the first path visited.
Logical totals count every path. Folder metadata itself is excluded.

**[SPARSE]** means allocation is at least 10% and 4 KiB below logical length.
This is a hint, not a deletion recommendation. Compression can produce the same
pattern. APFS clones, snapshots, shared extents and hard links mean deleting a file
may free less than its allocated size.

## Configuration

Optional settings in `.declutter.toml` control temporary-file patterns, colors, scan depth, and directory worker count. The app looks in the current directory, then your home directory, and otherwise uses its built-in defaults.

## Scan cache

| CLI command | Effect |
| --- | --- |
| `declutter --refresh [FOLDER]` | Scan from disk and replace cached results. |
| `declutter --no-cache [FOLDER]` | Skip cache reads and writes for the entire session, including refreshes. |
| `declutter --clear-cache` | Clear all saved scans and exit. The empty SQLite database remains. |

Omit the folder to use the current directory. In disk mode press **R** in the treemap
or file list to rescan the current directory. Declutter keeps the active size mode
and restores the selection if it still exists. A refresh invalidates older snapshots
of the folder, its ancestors and its descendants. When you back out of a refreshed
subfolder, Declutter rescans the parent to include the changes in its totals.

The breadcrumb shows **Fresh** for a newly saved scan, **Cached** with the age of
the original snapshot, or **Uncached** when caching is disabled or unavailable.

Declutter saves completed directory scans in one per-user SQLite file. On Linux the file is
`$XDG_CACHE_HOME/declutter/trees.sqlite3` (default `~/.cache/declutter/trees.sqlite3`).
On macOS it is `~/Library/Caches/declutter/trees.sqlite3`. The scanner skips its own
cache directory when indexing an ancestor.

Reopening a folder loads the freshest snapshot that covers it, including snapshots of
parent folders. Folders with up to 1,000 indexed files expire one minute after the scan
finishes. Larger folders expire after 15 minutes. Each subfolder uses its own recursive
file count and the original scan time. Changes on disk appear after a fresh scan.
Changing temporary-file patterns or the scan depth triggers a separate scan. If a
parent scan stopped too early to cover a subfolder, Declutter scans that subfolder
directly. If the cache is unavailable, Declutter still displays a live scan.

## Code layout

- `src/scanner/` walks the filesystem and classifies entries.
- `src/models/` defines the in-memory directory tree and selection.
- `src/app.rs` and `src/events/` handle navigation and keyboard input.
- `src/algorithms/` computes treemap geometry.
- `src/ui/` renders the explorer, file list, and inspector.
- `src/main.rs` connects the scanner and UI to the terminal.

## License

MIT

## Contributing

Contributions welcome! Please feel free to submit issues or pull requests.

## Process memory on Linux

Run `declutter --mem` (or `--memory`) to open the process memory treemap.
Declutter samples readable processes every 500 ms during a five-second
countdown, then shows their time-weighted average resident set size (RSS).
Processes that exit during the window contribute zero while absent. RSS includes
shared pages, so summing processes can double-count physical memory.

The opening view groups processes by their first observed parent, exposing children of init and recognized session managers as independent families. Family totals include descendants. Press **Enter** to see child branches and the parent’s own **(self)** memory, or **Backspace** to go up.

Use the arrow keys to select a process, **F** to list the selected family in tree order with PIDs and individual average RSS and swap. RSS includes resident shared pages. Swap reports Linux VmSwap (swapped private anonymous memory, excluding shared-memory swap). A dash means the measurement was unavailable. Use **F** again to return, or
**Q** to quit during or after sampling. Run `declutter --help` for CLI options.

## Process power on Linux

Run `declutter --power` to sample every 500 ms for five seconds. Use Enter to explore a
process family and F to list its members. When Linux exposes readable RAPL
package energy counters, Declutter estimates average watts by distributing each
interval's package energy in proportion to the CPU ticks of observed processes.
This includes package overhead. Intervals without attributable ticks are omitted.
GPU, display, and other system power are outside this measurement. Short-lived
processes may be missed between samples.

When package counters are unavailable, the view displays each family's percentage
of observed CPU time as an activity proxy. Declutter excludes its own PID from
the displayed processes and the CPU-share denominator. Its estimated portion
of package energy stays unattributed.
