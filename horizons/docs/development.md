# Developing Bearing

[Contributing](../../CONTRIBUTING.md) · [Code map](#rust-workspace) · [Tests](#choose-a-check) · [Previews](#reproduce-the-gui-previews) · [Releases](releases.md)

Run commands from `horizons/`. The desktop uses Rust and GPUI. The core library and CLI can be built and tested independently of the GUI.

## Desktop setup

Use stable Rust with `rustfmt` and `clippy`. If you use rustup, run `rustup component add rustfmt clippy`.

| Platform | What to install |
| --- | --- |
| macOS | Xcode Command Line Tools for the native compiler and SDK. Use the [app bundle](#local-macos-build) to test calendar permissions. |
| Windows | The MSVC Rust toolchain, Visual Studio C++ build tools and a Windows SDK for native linking and resources. |
| Ubuntu | Use the package list in the **Install Linux build and packaging dependencies** step of [Bearing CI](../../.github/workflows/horizons-ci.yml). |

Run `cargo run --locked -- --demo` for a sample planner. If it exits immediately, check whether another window already owns the [same profile](rust-api.md#profile-ownership).

## Rust workspace

The root package, `bearing`, builds the desktop executable. It owns the windows, native build steps and calendar connections. The four crates under `crates/` provide the shared planner logic, CLI, local communication and the experimental sync server.

| What you’re changing | Where to start |
| --- | --- |
| App startup and navigation | [main.rs](../src/main.rs) opens the profile. [board.rs](../src/board.rs) holds desktop state. [view.rs](../src/board/view.rs) renders it. [navigation.rs](../src/board/navigation.rs) handles page changes. [keys.rs](../src/board/navigation/keys.rs) decides which mode gets a key. |
| Calendar and scheduling UI | [Day timeline](../src/board/hours.rs), [Week and Month](../src/board/days.rs), [Year](../src/board/months.rs), [calendar grid](../src/board/calendar.rs), [date picker](../src/board/date_picker.rs) |
| Calendar providers | [Desktop integration](../src/board/calendars.rs), [Google and Microsoft sign-in](../src/cloud_auth.rs), [cloud events](../src/cloud_calendar.rs), [Apple Calendar](../src/eventkit.rs) and [provider setup](calendar.md#calendar-availability-in-day-view) |
| Task rules and data | [bearing-core](../crates/bearing-core/src/lib.rs) contains [models](../crates/bearing-core/src/domain/), [commands and Undo](../crates/bearing-core/src/application/), [SQLite storage](../crates/bearing-core/src/store/) and [profile recovery](../crates/bearing-core/src/workspace/). |
| Notes and imports | [Document saves](../crates/bearing-core/src/application/document.rs) and [HTML-to-Markdown conversion](../crates/bearing-core/src/reader.rs) live in `crates/bearing-core`. |
| Terminal commands | [bearing-cli](../crates/bearing-cli/src/main.rs) parses commands and produces output. [bearing-ipc](../crates/bearing-ipc/src/lib.rs) carries requests to a running desktop. |
| Sync | [sync](../crates/bearing-core/src/sync/mod.rs) merges, [bearing-server](../crates/bearing-server/src/lib.rs) is the server, [web](../crates/bearing-server/web/) is its page for phones and [board/sync.rs](../src/board/sync.rs) is the desktop side. See [Sync](sync.md). |
| Shared libraries | [Task primitives](../../pc-gpui/crates/core/) and [Markdown](../../shared/mini-todo-markdown/) live outside the workspace. The [core manifest](../crates/bearing-core/Cargo.toml) disables the Markdown crate’s default GUI feature so the core and CLI build without GPUI. |

The toolbar and window buttons share one row, drawn by [title_row.rs](../src/board/title_row.rs). Lay out with the sizes in [frame.rs](../src/board/frame.rs), not `viewport_size()`: on Linux the viewport includes a transparent margin for the window’s shadow.

## How a task move is saved

Suppose a task appears on the right day after a drag but moves back after restart. Trace one move through these steps.

1. [`Board::move_task`](../src/board/calendar.rs) checks whether the placement changed and whether moving the task would clear its schedule. A placement identifies a planning period, such as the week beginning on a particular Monday.
2. [`Board::write` and `submit`](../src/board/effects.rs) flush pending edits and prepare a command. [`PreparedCommand`](../crates/bearing-core/src/application/mod.rs) captures the state needed for Undo.
3. [`Workspace::execute`](../crates/bearing-core/src/workspace/mod.rs) runs the command against SQLite. Back in [`dispatch`](../src/board/effects.rs), the desktop applies the committed result and refreshes the view.

Check the saved task’s ID, placement, deadline and parent after reopening the demo. If the saved values are right, inspect the destination view’s date filter. If the values are wrong, follow the command through the core and storage layers.

## Choose a check

| Change | Command |
| --- | --- |
| Task rules, queries or persistence | `cargo test --locked -p bearing-core` |
| CLI or desktop communication | `cargo test --locked -p bearing-cli -p bearing-ipc` |
| Sync server | `cargo test --locked -p bearing-server` |
| The server’s web page | `node --test crates/bearing-server/web/tests/*.test.mjs` with Node 20 or later. `SEEDS=5000` tries more random edits. |
| Desktop behaviour | `cargo test --locked -p bearing` |
| macOS interactions and Windows menu simulation | `cargo test --locked -p bearing --features preview` and `cargo test --locked -p bearing --features windows-preview` on macOS |

Run the full local checks for changes that cross packages.

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

On macOS, also run the desktop tests with `preview`. Many of them, including most interaction tests, are compiled only with this feature, so the commands above skip them without saying so.

```sh
cargo test --locked -p bearing --features preview
```

Quick Capture’s Windows and Linux window is tested on macOS with `preview`. Its X11 shortcut test grabs and presses keys, so it is ignored by default. On Linux, run it on a virtual server with `xvfb-run -a cargo test --locked -p bearing x11 -- --ignored`, never on your desktop session.

Use temporary profiles in tests. [Bearing CI](../../.github/workflows/horizons-ci.yml) checks macOS, Ubuntu and Windows. The `windows-preview` feature simulates Windows menus on macOS and still compiles macOS-specific code. Check native jobs for platform-specific warnings, including imports used only in conditional tests.

## Build locations

If your checkout is in a synced folder, you can keep Cargo build output in a local cache. Choose a directory outside the sync root. For example, in a Unix shell with a local home directory, run

```sh
CARGO_TARGET_DIR="$HOME/.cache/horizons-target" cargo test --workspace --locked
```

The override applies to this command. Use separate target directories for simultaneous builds in different worktrees. The macOS bundle script explicitly builds in `target/` and the preview renderer writes `target/preview.png` relative to its working directory.

## Local macOS build

```sh
./bundle-macos.sh
open target/debug/Bearing.app --args --demo
```

This creates a local, ad hoc signed development app. Opening the app without arguments uses the personal profile.

## Application icon

Edit [Dawn](../assets/icons/dawn.svg) and run `cargo run --locked --example generate_icons`
from `horizons/` on macOS (requires `iconutil`). Commit the SVG and regenerated
files in `assets/icons/` together. Normal builds use the checked-in icons.
The macOS bundle adds Dock spacing through the ICNS artwork. Windows embeds the
ICO in the desktop executable. Linux packages install the PNGs under the
`com.woodwm.horizons` icon name.

## Reproduce the GUI previews

On macOS, `cargo run --locked --features preview -- --demo --preview` renders the current demo board to `target/preview.png` and exits. Add `--calendar` for the calendar and `--narrow` for a compact preview. With the preview feature and a demo profile, `--review` opens **Backlog** and `--find` opens search. Always include `--demo` or `--board-demo` for sample data.

To capture the full set of views on macOS, run both commands from `horizons/`.

```sh
cargo build --locked -p bearing --features preview --no-default-features
scripts/capture-previews.sh /private/tmp/bearing-previews
```

The script uses temporary demo profiles, a fixed clock and disabled calendar access. Compare the 28 wide and narrow PNGs against [the reference images](baselines). See [the journey audit](ux-review.md) for the remaining manual checks.

## Development references

The [implementation checklist](IMPLEMENTATION.md) records design decisions and milestones. The [initial roadmap](history/PLAN.md), [interaction sketches](history/INTERACTIONS.md) and [calendar proposal](history/CALENDAR-INTEGRATION.md) are historical.

Keep these rules when changing the planner.

- Moving a task changes its placement and preserves its identity. Creating a child leaves the parent in place. Child progress counts direct children and never completes a parent automatically.
- Use local dates and Monday-based weeks. A task moved from the week of 28 December 2026 to 1 January 2027 should appear once on Friday with its original deadline and parent, including after restart.
- Calendar refreshes can update availability without changing tasks, open edits or Undo. Keep event data out of task snapshots and calendar selection separate from the database. See [Day view](calendar.md#calendar-availability-in-day-view) for supported sources and privacy controls.

For benchmark methods and results, see [performance measurements](performance.md). For Rust integrations, see [profile ownership and queries](rust-api.md) and [task mutations](mutations.md).
