# Contributing to Bearing

Bearing is a desktop planner and a command-line tool that share a local SQLite database. **Horizons** is the planner’s five-column overview and the name of the directory containing the Rust workspace.

For Bearing changes, branch from `main` and open your pull request against `main`. For the original Mini Todo app, use the [mini-todo maintenance branch](https://github.com/woodwm/mini-todo/tree/mini-todo).

## Pick a starting point

| If you want to… | Start here |
| --- | --- |
| Report a bug | Include your OS, app version or commit, steps to reproduce, expected result and actual result. Mention whether it happens in the demo. |
| Improve a guide | Find the topic in the [planner guide](horizons/README.md) or [CLI reference](horizons/crates/bearing-cli/README.md). Edit the relevant page and check its rendered Markdown and links. |
| Change scheduling or storage | Run the small test below, then follow the [task move example](horizons/docs/development.md#how-a-task-move-is-saved). |
| Change the desktop or CLI | Find the relevant files in the [code map](horizons/docs/development.md#rust-workspace) and try the behaviour in Demo. |

## Run your first test

Clone the [full repository](https://github.com/woodwm/mini-todo) or your fork. Bearing uses relative paths to shared crates outside `horizons/`. With stable Rust installed, start at the repository root on `main`. Replace `fix-week-label` with a name for your change.

```sh
git switch -c fix-week-label
cd horizons
cargo test --locked -p bearing-core --lib monday_and_leap_day
```

Expect one passing test. Open [schedule.rs](horizons/crates/bearing-core/src/domain/schedule.rs) and find `monday_and_leap_day`. It checks why the week containing 1 January 2025 starts on 30 December. This is a small place to learn how Bearing handles dates without building the desktop.

## Try a change

Run these commands from `horizons/`. For the desktop, check the [platform setup](horizons/docs/development.md#desktop-setup) first.

```sh
cargo run --locked -- --demo
```

Move a weekly task onto a day, check it in **Calendar → Day**, then undo the move. Demo saves its changes in a separate profile. To inspect it from another terminal in `horizons/`, run the following.

```sh
cargo run --locked -p bearing-cli -- --profile demo status
```

The CLI defaults to Personal. Include `--profile demo` on every sample command. Use synthetic examples in bug reports and screenshots so task titles, notes and calendar details stay private.

## Open a pull request

1. Keep the change focused. For a bug fix, add a test that reproduces the failure when practical.
2. Run the [checks for the code you changed](horizons/docs/development.md#choose-a-check). For a visual change, check both a wide and a narrow window.
3. Review `git diff` and `git status`. Commit the intended files and push your branch to your fork or the repository if you have access.
4. Describe the problem, what changed and how you tested it. Include before-and-after screenshots for visible changes and mention any platforms you couldn’t check.
5. Check [Bearing CI](.github/workflows/horizons-ci.yml) on the pull request. If a job fails, open the failed step and look for the first compiler or test error.
