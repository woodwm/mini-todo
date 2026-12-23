# Bearing GUI handoff · 22 December 2026

## Start here

Continue the desktop GUI review with **Calendar**. Open the **mini-todo-horizons** worktree and run commands from its **horizons/** directory. Bearing is the current name of the Rust/GPUI app. Horizons is also the name of its five-column overview. Calendar is the date grid, distinct from the completed Month planner.

Check `git worktree list`, `git status -sb`, `git log -1 --oneline` and `git diff` before editing. Bearing uses **main**. The original Mini Todo lives on **mini-todo**. Leave the other worktree on codex/editor-scrollbar and preserve its unfinished work.

Day, Week, Month and shared goal entry landed in [8cc1150](https://github.com/woodwm/mini-todo/commit/8cc11504d1c55618d8c3b432b74e356040466423). Year and the Horizons overview landed in [5df673a](https://github.com/woodwm/mini-todo/commit/5df673a726f25f92d804d8f39b9bdc71e09e40f7). The default suite passed all 54 tests. The last preview suite passed 116 tests with one ignored. Existing untracked GUI-REVIEW.md and GUI-REFINEMENT.md describe earlier versions. Check observations against the live source. Keep these drafts separate from code commits. When asked to publish, review and stage intended files explicitly, check the current remote branch and verify the pushed commit.

## How to work with the user

1. Review one page at a time. Capture wide and compact views before edits. The user normally asks for a review first and then approves implementation. Follow the latest request if it already authorizes changes.
2. **Embed a separate side-by-side image directly in chat for every issue during planning.** Put current on the left and proposed on the right. Label reconstructions and mockups clearly. Use the same sample content on both sides. Explain the exact problem, the proposed interaction and priority in a few sentences. A full-page screenshot or link alone is insufficient.
3. After approval, implement the agreed changes. Keep existing behavior such as keyboard focus, date navigation, draft preservation, drag and drop, note editing, overdue indicators and accessible labels. Scope shared component changes carefully.
4. Exercise the changed interactions. Compare real before/after screenshots for each issue using the same window, clock and demo data. Include an updated screenshot in chat and link the comparison report. State tests, gaps, Git status and which page is next.

## Decisions to preserve

- Keep task titles prominent, ordinary times muted, backgrounds neutral and dividers subtle. Retain readable contrast, warnings and meaningful calendar distinctions. Avoid repeated decorative bars and duplicate progress bars beside counts.
- Distinguish today from the selected period. Keep current labels accented and selection subtle. Test when the two dates differ.
- Minimize mouse travel. Keep visible Add below the final item in populated lists. Empty compact periods can use a plus beside the date that opens a full-width editor. Preserve discoverability, hover, generous hit areas and keyboard operation.
- On Week, Month and Year, **Add goal** occupies the next free grid position, wraps to the next row and scrolls into view after a successful save. Keep this separate from task entry.
- Preserve the overview landscape, five columns and compact scroll indicator. **Expand ↗** beside Today opens today's task list. Clicking the Today heading opens the Day planner. Keep the tooltip “Expand today's tasks”.
- Day has neutral timed cards, short-task inline times when space permits, no colored left bars and a time marker behind the cards. Week and Month use compact empty rows. Month includes the year and handles cross-year week labels. Year retains four wide columns and two compact columns.

## Remaining review queue

| Order | Area | First checks |
| --- | --- | --- |
| 1 | Calendar | src/board/calendar.rs, src/board/calendar/compact.rs, src/board/calendar/day_list.rs. Compare month/year heading, today vs selected date, activity dots, goal shortcuts, schedule text and Add placement. Check adjacent months, six-week grids and keyboard navigation. |
| 2 | Inbox and Today focus | Capture, planning, completed items, overdue items and the route from Expand. |
| 3 | Agenda | Date grouping, empty states, deadlines and which scheduled items belong here. |
| 4 | Project boards | Board and List modes, long titles, subtask progress, creation and drag targets. |
| 5 | Task details and editor | Compact and full views, inspector, long notes, save/dismiss behavior, overflow and focus. |
| 6 | Settings | Section hierarchy, controls, scrolling and narrow layouts. |
| 7 | Final cross-page check | Completed, Trash, shared navigation, dialogs, light/dark themes and keyboard access. |

The queue is a review plan. Confirm each issue visually before proposing a change. In the opening compact Calendar demo, the title reads “Dec”, scheduled times are orange, and Add is in the header above four tasks. Check how the controls behave before changing them.

## Reproduce screenshots and tests on macOS

Run from horizons/. Use a fresh temporary HOME for each preview. Do not use personal data. With the default System theme, this fixed clock selects the light palette. A profile saved with the Dark theme renders dark. Verify dark mode separately before claiming coverage.

~~~sh
cargo build --locked --offline -p bearing --features preview --no-default-features
out=$(mktemp -d)
echo "$out"
capture_calendar() {
  local phase="$1" layout="$2" profile
  shift 2
  profile=$(mktemp -d)
  HOME="$profile" TZ=UTC BEARING_EVENTKIT=0 target/debug/bearing-desktop \
    --demo --calendar --preview --preview-now 2026-12-20T10:30 \
    --preview-out "$out/calendar-$phase-$layout.png" "$@"
}
capture_calendar before wide
capture_calendar before narrow --narrow
# Rebuild after changes, then repeat both commands with after in place of before.
~~~

For all pages, use `sh scripts/capture-previews.sh "$out"` with an explicit fresh output directory to avoid overwriting docs/baselines. See that script for flags. Board uses --board-demo. Editor and transient states may require a targeted GPUI test or manual walkthrough.

~~~sh
cargo test --locked --offline -p bearing --features preview --no-default-features
cargo test --locked --offline -p bearing
git diff --check
~~~

Check formatting with `rustfmt --edition 2024 --check --config skip_children=true` on the edited Rust files. Match existing GPUI interaction tests in src/board/days.rs, src/board/months.rs and src/board/view.rs. Keep screenshots and generated reports outside the source tree unless requested.
