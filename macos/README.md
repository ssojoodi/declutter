# Declutter for Apple Silicon

A native SwiftUI prototype for macOS 14 or later. The app runs independently of the terminal. Building it requires this repository, Xcode 16 or newer with command line tools, and a native arm64 Rust toolchain.

From the repository root, run `make macos-run`. To build without launching, run `make macos-build`. Copy **macos/build/Declutter.app** to Applications and open it from Finder. The build is arm64-only and ad hoc signed for local use. It has no Developer ID signature or notarization.

## Explore

- **Disk** — Click the folder icon or press ⌘O. Click a folder to drill down. Click a file to compare allocated and logical sizes in the inspector. Choose **Show in Finder** to reveal it immediately. Hover over a tile for two seconds to see its action. Use the sliders icon in the toolbar to switch between allocated and logical sizes without rescanning. Each hard-linked file shows its own size, while allocated totals count its blocks once. Shared extents and snapshots can affect how much space deletion frees. Unreadable descendants may be skipped.
- **Memory** — Click a process family to separate its children from the parent’s own usage. Average resident memory can include shared pages more than once.
- **Power** — Compare changes in the energy counters of readable processes, divided by elapsed time. These are estimates of process power. They exclude other system loads such as the display. When no energy increase is available the **CPU share** column shows the percentage of observed CPU time. A zero reading can mean an unavailable counter.

Use ⌘[ to go back. The map shows up to 12 positive items, scaled relative to one another. The inspector starts collapsed. Toggle it with the toolbar button or ⌥⌘I. Click a file or individual process to open its details. **All items** returns to the full ranked list, including items too small for the map. Each view keeps its latest snapshot in memory. ⌘R starts a fresh scan or sample at the root.

## Implementation and checks

The Rust static library imports the parent crate’s parallel scanner and configuration through a local Cargo dependency. It sends names, sizes and sparse flags through a synchronous C callback on a background task. The app bypasses the CLI’s SQLite cache so refresh always walks the folder.

The CLI process collectors use Linux interfaces. This app uses macOS libproc without elevated privileges. It samples every half second for five seconds initially and three seconds on refresh. Results cover processes still readable at the end. Declutter, the kernel and launchd are excluded. Short-lived or protected processes can be missing.

Run `make macos-test` on Apple Silicon to build and sign the app, test the bridge and model, and smoke-test live process sampling. Then launch it and check folder selection, Finder reveal, memory drill-down and the power unit. On Linux with Swift and Rust, the same test command uses synthetic process data, tests the real disk bridge, and parses the UI without building SwiftUI.

## Release

From the repository root on Apple Silicon, copy `release.env.example` to
`release.env` and set your Developer ID Application identity and existing
notarytool Keychain profile. Set the version and build number in `macos/Info.plist`.

Run `make macos-check-release` to test local file replacement without credentials.
Run `make macos-release` to build and sign the app, arrange the installer in Finder,
submit the signed DMG to Apple for notarization, staple the ticket and check
Gatekeeper. Allow Finder automation if prompted. A successful run writes
`Declutter.dmg`, `Declutter.dmg.sha256` and `release.json` to `web-page/`.
Website deployment is separate. Previous downloads are backed up under
`.build/dmg-backups/`. Symbols and notarization reports stay in `.build/release/`.

The app icon comes from `web-page/app-icon.png`. The installer uses
`macos/dmg-background.png` at 2× resolution. If you change the artwork,
check the icon positions in `scripts/create_dmg.sh` against the new background.
