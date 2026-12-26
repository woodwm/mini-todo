# Bearing

Bearing is a local-first desktop planner for macOS, Windows and Linux. Capture tasks in **Backlog**, plan longer-term goals in **Horizons**, and schedule work in **Calendar**.

## Try the demo

Use a current stable Rust toolchain and the [build dependencies for your platform](docs/development.md#desktop-setup). From `horizons/`, start the demo.

```sh
cargo run --locked -- --demo
```

1. In **Horizons**, open **Draft proposal** in the week column and choose **When → Day → Today → Apply**.
2. Open **Calendar → Day** and drag the task from **Any time** onto the timeline.
3. Click its circle to complete it. Quit and reopen the demo to see your saved changes.

The demo keeps its own data and loads samples only on first launch. To use your personal planner, quit the demo and run `cargo run --locked`. Both profiles save locally. Neither opens Mini Todo’s database or starts its sync services.

On macOS, the databases are `Demo/data.db` and `Personal/data.db` under `~/Library/Application Support/Bearing/`. On any platform, use **Settings → Open folder** to find the current profile.

## The window

One row at the top holds the toolbar and the window buttons. On Windows and Linux, a button at its start opens the menus. Drag the window by the row’s empty space, or double-click there to maximize it. On Linux, if your desktop draws its own title bar, such as X11 without a compositor, the row holds only the toolbar.

## Find a guide

| Task | Guide |
| --- | --- |
| Capture and organise work | [Backlog and tasks](docs/tasks.md) · [Search](docs/tasks.md#search) · [Project boards](docs/tasks.md#project-boards) |
| Plan my time | [Calendar and scheduling](docs/calendar.md) · [Choosing from Backlog](docs/tasks.md#backlog) · [Calendar access](docs/calendar.md#calendar-availability-in-day-view) |
| Recover work | [Pending drafts](docs/tasks.md#pending-drafts) · [Undo](docs/tasks.md#undo-history) · [Trash and backups](docs/settings.md) |
| Configure Bearing | [Reminders](docs/settings.md#task-reminders) · [Updates](docs/settings.md#checking-for-updates) |
| Use the terminal | [Commands](crates/bearing-cli/README.md#commands) · [macOS setup](crates/bearing-cli/README.md#terminal-access-on-macos) · [Preview a change](crates/bearing-cli/README.md#review-a-plan-before-committing) |

New, empty profiles show a short introduction. Dismiss it or reopen it from **Settings → Getting started**. Select **Shortcuts** in the footer for keyboard help.

## Command line

The [Bearing CLI](crates/bearing-cli/README.md) supports JSON queries, previews and atomic updates for scripts and AI tools. Open the profile in the desktop app once to initialise it. Use `--profile demo` for sample data. The default is Personal.

**A CLI write that changes data clears the open planner’s Undo history.** While a draft or editor is open, queries and previews use saved data. [Resolve pending edits](crates/bearing-cli/README.md#while-the-desktop-is-open) before applying changes.

## Development

New to the codebase? [Run your first test](../CONTRIBUTING.md#run-your-first-test) or [follow a task move from the calendar to SQLite](docs/development.md#how-a-task-move-is-saved).

- [Build, test and preview the desktop app](docs/development.md)
- [Read profiles and query tasks from Rust](docs/rust-api.md)
- [Preview, apply and undo task mutations](docs/mutations.md)
- [Prepare and sign a release](docs/releases.md)
