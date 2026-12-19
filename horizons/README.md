# Horizons

A native Rust and GPUI desktop planner. Run these commands from the repository's `horizons` directory.

```sh
cargo run --locked -- --demo
cargo run --locked
```

The first command opens a separate sample board. Quit it before running the second command to open your own board. Both save locally. On macOS the databases live under `~/Library/Application Support/Horizons/` in `Demo/data.db` and `Personal/data.db`. A demo is populated only on initial creation. Neither profile opens Mini Todo's database or starts its sync services.

## Try it

Select **Draft proposal**, choose **Edit**, select **Today**, and save. Click its circle to complete it. Quit and reopen the demo to verify the change. Select **Write introduction** to add a subtask or **Submit manuscript** to add a subgoal. Children can be scheduled independently. Their progress updates the parent without completing it automatically.

## Inbox

Open **Inbox** or launch with `--inbox`. Type a task and press Return to save it without a date. Cmd+Shift+I opens a new Inbox item from any page when no popover is open. Unscheduled items stay separate from Lifetime goals.

Choose **Today** to schedule an item immediately, or **Plan…** to choose another date or horizon. To move a scheduled task back, choose **Edit → Inbox → Save**. Completed Inbox tasks appear under **Completed**. The sidebar count includes only open Inbox items.

The first launch upgrades the local placements table to version 2. Use this build for profiles containing Inbox items. Earlier builds only recognise the original five lanes.

## Calendar and scheduling

Select **Calendar** or launch with `--calendar`. All pages share the same tasks. Use the sidebar or the compact view switch at the top of a smaller window. Cmd+B toggles the sidebar on wide windows.

- Click an empty day, week or month area to create an item there. Click a date or **+N more** to see its full list. Use the arrow keys and Return to browse days. Escape closes a popover or cancels a drag.
- Drag a visible task title to a day, week or month to reschedule it. To keep a goal in place and schedule one step, use **Add subtask** or **Add subgoal** instead.
- In **Edit**, choose the planning period and enter a date as YYYY-MM-DD. The arrows step by the selected unit. **Current** uses today's date. Weeks start on Monday. Scheduling leaves deadlines unchanged.
- On Horizons, browse each column independently. **Review earlier** lists unfinished items from prior periods. Reschedule them explicitly with **Edit**.
- Use **Undo** or Cmd+Z outside a text field to reverse changes in the current session. The app saves locally after each change.

## Days

Open **Days** or launch with `--days`. Click the week heading on Horizons or a week number in Calendar to open that week. Days and Calendar share the selected date. The week runs Monday through Sunday. Narrow windows show a vertical agenda.

- Use the arrows beside the date range to browse weeks. **Today** returns to the current week. The keyboard arrows change the selected day or week. Return opens the selected day's list.
- Click a day heading to select the date for **New item**, or use **＋ Add** under that day. **Week goals ＋** creates an item for the week without assigning a day.
- Drag a task title between days or into the week goals area. **Edit** also lets you schedule a task for a different week. Undo reverses the move.

## Weeks

Open **Weeks** or launch with `--weeks`. Click the month heading on Horizons to open that month. The arrows beside the month browse adjacent months. **Today** returns to the current week.

- Each column covers a complete Monday–Sunday week. Weeks shared by two months show the same items in both. The count below each date range covers tasks assigned to individual days.
- Click a week heading to open it in **Days**. You can also select a week with the arrow keys and press Return.
- Use **＋ Add** in a column to create a weekly goal. Drag titles between weeks or to and from **Month goals**. Moving a parent keeps its linked tasks on their own dates. Undo restores the previous placement.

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

On macOS, `cargo run --locked --features preview -- --demo --preview` renders the current demo board to `target/preview.png` and exits. Add `--calendar` for the calendar and `--narrow` for a compact preview. Only the preview build enables GPUI's renderer test support.
