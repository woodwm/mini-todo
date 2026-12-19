# Horizons development plan

Horizons is the working name for a separate desktop planner in the Mini Todo repository. The first release should let someone break a long-term goal into actions, choose what to do today and review progress offline. Start on macOS and keep the Rust code portable.

## First milestone — one useful offline workflow

Create “Draft proposal” in This Week, move it to Today, close the app, reopen it and mark it complete. The item should appear once and retain its identity. Mini Todo should open as before with its own data unchanged.

- [ ] H01 — Create an independent Cargo package under `horizons/` with `gpui-kit = "=0.7.3"` and a path dependency on `../pc-gpui/crates/core`. Launch a window with a distinct app identifier and title. Leave the desktop workspace and mobile bridge in place.
- [ ] H02 — Give Horizons its own data, preferences and backup directories. Use `Database::open` with an explicit path. Audit helpers that resolve Mini Todo paths internally. Test with two temporary profiles and verify that starting, editing and reopening Horizons leaves the other profile untouched.
- [ ] H03 — Model placement separately from task deadlines. Store task ID, horizon, local period start and order in an app-owned SQLite table with its own migration tracking. Use one placement per task. Test atomic creation and moves, including rollback on failure. Reuse core task operations where transaction boundaries allow.
- [ ] H04 — Build Today and This Week columns with creation from each lane, anchored details, inline renaming, quick actions, completion, reopening and keyboard-accessible rescheduling via Edit → Plan for. Run blocking database work off the UI thread. Keep edits recoverable on save failure.
- [ ] H05 — Automate the persistence and isolation checks above. Run the workflow manually with networking disabled and confirm that no account, server or sync configuration is required.

## Second milestone — planning across time

- [ ] H06 — Add Month, Year and Lifetime. Use Monday as the initial week start and leave Lifetime undated. Test December–January boundaries, leap days and local daylight saving changes.
- [ ] H07 — Add previous, next and return-to-current controls for dated columns. Keep unfinished items visible in their original period and offer a review action to carry them forward explicitly.
- [ ] H08 — Add drag-and-drop and keyboard reordering using the same move operation. Preserve deadlines, handle cancellation and verify order after restart.
- [ ] H09 — Design a distinct GPUI theme and test narrow windows, horizontal scrolling, focus indicators, long titles, empty states and light/dark appearance.

## Third milestone — linked items and recovery

- [ ] H10 — Use a single item type. Use Add subtask (Today and Week) or Add subgoal (Month, Year and Lifetime) to create a linked item while leaving its parent in place. Keep Link and Unlink in the context menu. Show a clickable parent breadcrumb only for linked items. Prevent cycles. Show completed and total direct children. Verify that moving an item preserves its parent link and removing a parent preserves its steps.
- [ ] H11 — Add local backup and restore covering tasks, placements and parent links. Round-trip into a clean profile and verify that invalid backups leave current data intact.
- [ ] H12 — Test a full planning session from a yearly goal to a daily action. Measure startup, idle resource use and scrolling with 10,000 sample tasks. Record hardware and results before setting performance budgets.
- [ ] H13 — Run Horizons tests, run shared core tests if touched and smoke-test Mini Todo alongside Horizons. Document build instructions, data locations and recovery steps.

## Deferred decisions

After daily use, decide whether the apps should exchange tasks. Keep sync disabled until the format can preserve placement, ordering, parent links and deletions across devices. Evaluate WebDAV before adding hosted services. Defer mobile UI, public distribution and extracting shared UI crates until the desktop workflow is proven.
