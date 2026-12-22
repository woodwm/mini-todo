# Bearing

Bearing is a local-first desktop planner for macOS, Windows and Linux. Capture tasks in Inbox, plan across days, weeks, months and years, and connect everyday work to longer-term goals. Use the desktop app or the command line to work with the same local SQLite profile.

[Planner guide](horizons/README.md) · [CLI reference](horizons/crates/bearing-cli/README.md) · [Contributing](CONTRIBUTING.md) · [Builds](https://github.com/woodwm/mini-todo/actions/workflows/horizons-ci.yml) · [Releases](https://github.com/woodwm/mini-todo/releases)

![Bearing demo showing the Day, Week, Month, Year and Lifetime columns](horizons/docs/baselines/horizons-wide.png)

## Try the demo

From the repository root, use a current stable Rust toolchain and the [platform build dependencies](horizons/docs/development.md#desktop-setup).

```sh
cd horizons
cargo run --locked -- --demo
```

Move a task from the week to a day, then open Calendar to see it on the schedule. The demo saves changes in its own profile. Quit the demo and run `cargo run --locked` to open your personal planner.

To inspect the demo from a second terminal, run this from the repository root.

```sh
cd horizons
cargo run --locked -p bearing-cli -- --profile demo status
```

## Development and releases

Target `main` for Bearing changes. [Run your first test](CONTRIBUTING.md#run-your-first-test) and [open a pull request](CONTRIBUTING.md#open-a-pull-request). The [Rust workspace](horizons/docs/development.md#rust-workspace) lives in `horizons/` and uses shared code from `pc-gpui/crates/core/` and `shared/`. Bearing keeps its profiles separate from Mini Todo.

Bearing CI verifies [release packages](horizons/docs/releases.md) on `main`. A matching `v*` tag creates a draft from that commit’s tested packages. Publication is manual.

## Mini Todo

The original [Mini Todo project and documentation](https://github.com/woodwm/mini-todo/tree/mini-todo) live on the `mini-todo` maintenance branch. Target that branch for Mini Todo fixes. Its desktop and cloud releases use `mini-todo-v*` tags, and mobile releases use `mobile-v*`.
