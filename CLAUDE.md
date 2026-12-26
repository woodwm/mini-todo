# Bearing

Bearing is a local-first desktop planner for macOS, Windows and Linux, written in Rust with GPUI
(`gpui-kit =1.1.0`). It has a desktop app and a `bearing` command-line tool that share one SQLite
database per profile. **Horizons** is both the planner's five-column overview and the name of the
directory that holds the code.

User-facing guides start at [horizons/README.md](horizons/README.md). Build, test and preview
details are in [horizons/docs/development.md](horizons/docs/development.md).

## What is Bearing and what is not

| Path | Contents |
| --- | --- |
| `horizons/` | Bearing. Run Cargo commands here. |
| `pc-gpui/crates/core/`, `shared/mini-todo-markdown/` | Mini Todo code that Bearing compiles against. A change here affects both apps. |
| `pc-gpui/` (the rest), `mobile/`, `cloud/`, `shared/mini-todo-protocol/`, `.trellis/` | Mini Todo. Its rules and specs do not apply to Bearing. |

Bearing is developed on `main`. Mini Todo is maintained on the `mini-todo` branch, so make Mini
Todo changes there.

## Code map (inside `horizons/`)

| Path | Contents |
| --- | --- |
| `src/main.rs` | Opens the profile and the single window. |
| `src/board.rs` | `Board`, the desktop state. |
| `src/board/popover/panel.rs` | The `Panel` enum of popovers and the rules for each one. |
| `src/board/` | The modules of `board`: pages, the saved planner and questions about it (`planner.rs`), rendering (`view.rs`, `popover.rs`, `rows.rs`), saving (`effects.rs`), drafts, IPC, reminders, launch flags (`launch.rs`). |
| `src/*.m` | Native macOS code, compiled by `build.rs`. |
| `crates/bearing-core/` | Models, commands and Undo, SQLite storage, recovery. |
| `crates/bearing-cli/` | Terminal commands. |
| `crates/bearing-ipc/` | Carries CLI requests to a running desktop. |
| `crates/bearing-server/` | Experimental [sync](horizons/docs/sync.md) server and its web page for phones (`web/`). Only demo profiles can use it. |

Folders match the module tree. Keep it that way: add a module without `#[path]`, in the folder of
its parent.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

On macOS, also run the desktop tests with `preview`. Many of them, including most interaction
tests, are compiled only with this feature, so the commands above skip them without saying so.

```sh
cargo test --locked -p bearing --features preview
```

Only when changing the Windows menu, run the same command with `--features windows-preview`. It
runs that menu in the macOS renderer but does not compile Windows-only code;
[Bearing CI](.github/workflows/horizons-ci.yml) does that on a Windows runner.

`cargo test --workspace` in `horizons/` does not run the tests of `mini-todo-core`. Bearing CI runs
them with `--no-default-features`, as Bearing builds it. After changing it, run them yourself with
the command below, which also covers the features only Mini Todo uses.

```sh
cargo test --manifest-path ../pc-gpui/Cargo.toml -p mini-todo-core --locked
```

## Rules

**Data**
- Use temporary or demo profiles (`--demo`, `--board-demo`) in development, tests and screenshots.
  Never open the user's Personal profile. The CLI defaults to Personal, so pass `--profile demo`.
- Schema changes go in `crates/bearing-core/src/store/migrations.rs` (`VERSION`,
  `horizons_migrations`). The shared Mini Todo migrations run on the same database first. A build
  refuses to open a profile with a newer Bearing schema.
- Use local dates and Monday-based weeks.
- Moving a task changes its placement and keeps its identity. Creating a child leaves the parent in
  place. Child progress counts direct children and never completes a parent.
- A CLI write that changes data clears the open desktop's Undo history.

**Code**
- `bearing-core` and `bearing-cli` must not depend on GPUI. CI fails if they do.
- Keep `default-features = false` on `mini-todo-core` and `mini-todo-markdown`. The Markdown
  crate's GUI feature pins an older `gpui-kit`.
- Calendar events stay out of task snapshots, the database and Undo.

**Interface**
- Use SVG icons, not emoji.
- When you edit a view that builds its own button or compares the window with a fixed size, move that
  button to `src/board/ui.rs` or that size to `src/board/frame.rs`. Leave views you are not editing
  alone: no sweeps.
- For GUI review work, follow [horizons/docs/GUI-HANDOFF.md](horizons/docs/GUI-HANDOFF.md): how to
  present proposals and which design decisions to preserve.
- Check visual changes in a wide and a narrow window.

**Releases**
- A `v*` tag builds a Bearing release draft. Mini Todo uses `mini-todo-v*` and `mobile-v*`.
  Follow [horizons/docs/releases.md](horizons/docs/releases.md).

## Working agreements

- Ask before running anything that drives the real mouse and keyboard; it takes over the user's
  computer. Report a fix that was not exercised that way as unverified.
- Tell a subagent to hand over before it runs out of context: commit what builds and passes tests,
  write down what is left, and stop.
- Other worktrees may hold unfinished work. Check `git worktree list` and leave them alone.
