# Horizons

A native Rust and GPUI desktop planner. Run these commands from the repository's `horizons` directory.

```sh
cargo run --locked -- --demo
cargo run --locked
```

The first command opens a separate sample board. Quit it before running the second command to open your own board. Both save locally. On macOS the databases live under `~/Library/Application Support/Horizons/` in `Demo/data.db` and `Personal/data.db`. A demo is populated only on initial creation. Neither profile opens Mini Todo's database or starts its sync services.

## Try it

Select **Draft proposal**, choose **Edit**, select **Today**, and save. Click its circle to complete it. Quit and reopen the demo to verify the change. Select **Write introduction** to add a subtask or **Submit manuscript** to add a subgoal. Children can be scheduled independently. Their progress updates the parent without completing it automatically.

The board currently groups items by horizon. Prior periods remain visible with a date label. Date navigation, drag and drop, deletion, undo, inline renaming, context menus, linking existing items and sync are planned. The HTML prototype demonstrates some of these future interactions.

## Local macOS build

```sh
./bundle-macos.sh
open target/debug/Horizons.app --args --demo
```

This creates a local, ad hoc signed development app. Opening the app without arguments uses the personal profile.

## Checks

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets --no-deps
```

On macOS, `cargo run --locked --features preview -- --demo --preview` renders the current demo board to `target/preview.png` and exits. Only the preview build enables GPUI's renderer test support.
