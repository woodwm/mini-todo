# Horizons development plan (historical proposal)

> This proposal records early design ideas. Controls, shortcuts, platform support and delivery milestones may have changed. See the [current desktop guide](../../README.md) and [implementation checklist](../IMPLEMENTATION.md).

Horizons is the working name for a separate desktop planner in the Mini Todo repository. The first release should let someone break a long-term goal into actions, choose what to do today and review progress offline. Start on macOS and keep the Rust code portable.

## First milestone — one useful offline workflow

Create “Draft proposal” in This Week, move it to Today, close the app, reopen it and mark it complete. The item should appear once and retain its identity. Mini Todo should open as before with its own data unchanged.

- H01 — Create an independent Cargo package under `horizons/` with `gpui-kit = "=0.7.3"` and a path dependency on `../pc-gpui/crates/core`. Launch a window with a distinct app identifier and title. Leave the desktop workspace and mobile bridge in place.
- H02 — Give Horizons its own data, preferences and backup directories. Use `Database::open` with an explicit path. Audit helpers that resolve Mini Todo paths internally. Test with two temporary profiles and verify that starting, editing and reopening Horizons leaves the other profile untouched.
- H03 — Model placement separately from task deadlines. Store task ID, horizon, local period start and order in an app-owned SQLite table with its own migration tracking. Use one placement per task. Test atomic creation and moves, including rollback on failure. Reuse core task operations where transaction boundaries allow.
- H04 — Build Today and This Week columns with creation from each lane, anchored details, inline renaming, quick actions, completion, reopening and keyboard-accessible rescheduling via Edit → Plan for. Run blocking database work off the UI thread. Keep edits recoverable on save failure.
- H05 — Automate the persistence and isolation checks above. Run the workflow manually with networking disabled and confirm that no account, server or sync configuration is required.

## Second milestone — planning across time

- H06 — Add Month, Year and Lifetime. Use Monday as the initial week start and leave Lifetime undated. Test December–January boundaries, leap days and local daylight saving changes.
- H07 — Add previous, next and return-to-current controls for dated columns. Keep unfinished items visible in their original period and offer a review action to carry them forward explicitly.
- H08 — Add drag-and-drop and keyboard reordering using the same move operation. Preserve deadlines, handle cancellation and verify order after restart.
- H09 — Design a distinct GPUI theme and test narrow windows, horizontal scrolling, focus indicators, long titles, empty states and light/dark appearance.

## Third milestone — linked items and recovery

- H10 — Use a single item type. Use Add subtask (Today and Week) or Add subgoal (Month, Year and Lifetime) to create a linked item while leaving its parent in place. Keep Link and Unlink in the context menu. Show a clickable parent breadcrumb only for linked items. Prevent cycles. Show completed and total direct children. Verify that moving an item preserves its parent link and removing a parent preserves its steps.
- H11 — Add local backup and restore covering tasks, placements and parent links. Round-trip into a clean profile and verify that invalid backups leave current data intact.
- H12 — Test a full planning session from a yearly goal to a daily action. Measure startup, idle resource use and scrolling with 10,000 sample tasks. Record hardware and results before setting performance budgets.
- H13 — Run Horizons tests, run shared core tests if touched and smoke-test Mini Todo alongside Horizons. Document build instructions, data locations and recovery steps.

## Deferred decisions

After daily use, decide whether the apps should exchange tasks. Keep sync disabled until the format can preserve placement, ordering, parent links and deletions across devices. Evaluate WebDAV before adding hosted services. Defer mobile UI, public distribution and extracting shared UI crates until the desktop workflow is proven.

## Calendar page proposal

Give Calendar a place beside Horizons in the collapsible sidebar. Keep Horizons as the default. Use Calendar to answer “Which day has room for this week's work?” Start with a month grid. Revisit separate Days and Weeks pages after trying a real planning session.

### Layout

Keep the grid near the top of the window. Use the existing paper background, serif month heading and burnt orange accent for today. Keep the full landscape on Horizons.

```text
             December 2026                    ‹   Today   ›
             December goals    ○ Submit manuscript    + Add

             Mon    Tue    Wed    Thu    Fri    Sat    Sun   Week goals
             30      1      2      3      4      5      6    W49
              7      8      9     10     11     12     13    W50
             14     15     16     17     18     19     20    W51
                           Draft                             ○ Finish review
             21     22     23     24     25     26     27    W52
             28     29     30     31      1      2      3    W53
```

- Open on the current local month. Previous and next move one month. Today returns to and focuses the current day. Preserve the browsed month when switching pages during a session.
- Show complete Monday–Sunday rows. Dim adjacent months while keeping their dates usable. Distinguish keyboard focus from today.
- Keep month goals in a single expandable row. Align each week's flexible tasks with its seven days. Keep yearly and lifetime goals on Horizons, reachable through parent links.
- Show as many task titles as fit, then a “+N more” button for the full list. On narrow windows move week goals into an expandable row above the seven days. Collapse navigation before shrinking the grid.

### Planning workflow

1. Add “Finish review” to W51. It stays in the week column until the user chooses a day.
2. Choose Plan for → Wed 16 Dec. Move the same item to Wednesday. If the weekly goal should remain, choose Add subtask instead and schedule the child.
3. Click a task to inspect or edit it using the shared popover. Toggle its circle to complete or reopen it. Show updated parent progress on Horizons.
4. Click empty space in a day to create a task for that exact date. Support arrow keys to move between dates, Return to open a day's list and Escape to dismiss it. Keep unfinished work on its original date.

### Delivery and verification

- C1 — Extend H07 with a shared placement type carrying the horizon and selected period. The current board supplies the local date at save time. Pass the chosen date through create and edit, including moves within a lane. Preserve placement during title edits. Reuse the existing placements table and Horizon::start. Keep deadlines independent.
- C2 — Add Calendar navigation and a read-only month grid. Group by lane and period. Use Monday dates as week keys and ISO week numbers as labels. Filter the board's Today count and current lanes by period so future work does not appear as current. Keep earlier work accessible through review.
- C3 — Enable creation, completion, child creation and Plan for across both pages. Keep one shared item list. On save failure keep the draft and original placement. Verify keyboard access, overflow, narrow windows and both appearance modes.
- C4 — With H08, add drag and drop between days and week goals. Preview the destination, allow cancellation and support Undo. Keep Plan for available for keyboard use and moves across distant months.

Acceptance test — Schedule a W53 item from 28 December 2026 onto 1 January 2027. Verify both month grids show the same item on Friday, the weekly entry disappears, and the parent and deadline are unchanged. Rename, restart offline and verify the date persists. Also test February 2028, a six-row month, and a local midnight rollover.

Defer hourly scheduling, recurring events and external calendar sync until the month workflow is proven.
