# Plan: a global Go to date button

**Status** — Built. The [reference images](baselines) still show the header without the button.

## Goal

One button that moves every dated view to a chosen date. The main gain is on Horizons, where the day, week, month and year columns currently have to be moved one at a time.

## Decisions

1. **A one-off jump.** The button keeps no date of its own. The dates it sets last for the session, and views can differ again once you move one of them.
2. **One rule.** Picking a date or pressing **Today** moves everything, whether from this button, a calendar heading or ⌘T. Arrows move only what is beside them, and a column’s date label moves only its column.
3. **Lifetime is unaffected.** It has no date.
4. **Real today stays separate.** Overdue marks, Backlog and **Review earlier** follow the actual date.

## Behaviour

The button sits in the header beside the page title. Below 580 px it shows the icon only. It opens the day picker, whose shortcuts are **Today**, **Tomorrow**, **Weekend** and **Next week**. **Today** there resets every view.

A pick sets the calendar views' date and every Horizons column. What you then see depends on the current page.

| Current page | Result |
| --- | --- |
| Horizons | Stay. The columns show the periods containing the date |
| Day, Week, Month, Year, Calendar | Stay. Show the period containing the date |
| Agenda, Backlog, boards, Completed | Open Day on that date |
| Settings, Trash | The button is hidden |

Undated lists open Day too, so a pick always shows the date. Agenda opens Day because it has no stored start date. Scrolling Agenda to the date can follow if needed.

Text typed into an inline **Add** field stays with its original date as a draft. Open notes and documents save before the jump, as they do for other navigation.

## Steps

### 1. Jump action

In [navigation.rs](../src/navigation.rs), add `go_to_date(date)` beside `go_to_today`.

- Return if the app is busy, and save pending text through `flush_before`.
- Close the inline Add field.
- Set `selected` and fill `periods` with the date.
- On Horizons, close the popover and stay. On Day, Calendar and the planner pages, reopen the same page through `open_planner`. Elsewhere, open Day.

Make `go_to_today` reset both `selected` and `periods` on every page where it is available. On Horizons it still brings the day column into view.

In [board/view.rs](../src/board/view.rs), fix the midnight rollover. It moves a date only when it equals yesterday exactly, so after a jump to 22 December from 23 December, the Month and Year columns would stay on the old month and year in January. For each column, compare the start of its period with the start of yesterday's period.

### 2. Picker panel

- Add `Panel::GoToDate` in [board.rs](../src/board.rs).
- In [planning/picker.rs](../src/planning/picker.rs), route a pick to `go_to_date`. Give the panel its own day-scale arm: joining the `DatePicker` arm would call `calendar_scale()`, which panics on Horizons and Backlog. Treat the panel as navigating, so dates are reachable by keyboard and the popup height stays steady.
- Highlight the current date on calendar pages and the day column's date on Horizons. Highlight nothing elsewhere.
- In [board/popover.rs](../src/board/popover.rs), render and anchor it like `DatePicker`.
- In [board/editors.rs](../src/board/editors.rs), list it with the panels that do not block external writes.

### 3. Header button

In [board/view.rs](../src/board/view.rs), add the button after the navigation control and page title. The title is not drawn when the sidebar is hidden, so do not attach the button to it. Draw the popover at the button, and add `GoToDate` to the list of menus that render at their controls, or it appears twice. Hide the button on Settings and Trash. Give it an id, a button role, a label and keyboard focus.

### 4. Past-date Add label

In [inbox.rs](../src/inbox.rs), when an inline Add button on Horizons belongs to a period that has ended, change its visible text to include the date, such as **＋ Add to Wed 2 Dec**. The current `label` is only the tooltip and accessibility label; the visible text is fixed. Without this, a day task added after a jump into the past also lands in Backlog with little warning.

The header **New task** button and ⌘N use the jumped date too. Check that the task form shows it.

This step is separate from the jump and can land on its own.

### 5. Documentation and reference images

Describe the button in [calendar.md](calendar.md#calendar-and-scheduling) and the new **Go to Today** behaviour in [tasks.md](tasks.md#macos-menus), for Windows and macOS. Refresh the [reference images](baselines), since the header changes on most pages.

## Tests

- A jump from Horizons moves all columns and the calendar views.
- A jump from each calendar page keeps the page and also moves the Horizons columns.
- A jump from Agenda, Backlog, a board or Completed opens Day.
- Moving one column after a jump leaves the others, and picking **Today** lines them all up.
- Unsaved inline text survives a jump.
- The button is absent on Settings and Trash, and is present at 480 px with the sidebar hidden.
- Opening the picker from Horizons or Backlog shows exactly one popover.
- After a jump, columns still follow midnight into a new week, month and year.
- **Go to Today** (⌘T) after a jump, from Horizons and from a calendar page.
- A past-period Add button shows the date.
- Rewrite `go_to_today_preserves_scale_and_only_moves_the_active_view`: the scale is still kept, and every view moves to today. Agenda still ignores the command.

Run from `horizons/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo test --locked -p bearing --features preview
cargo test --locked -p bearing --features windows-preview
```

## Not included

- A stored date shown on the button.
- A keyboard shortcut or menu item.
- **Expand ↗** and **Choose from Backlog** on day columns other than today.
- Calendar show and hide controls on Week, Month and Calendar.
