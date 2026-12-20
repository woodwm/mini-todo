# Bearing journey audit

## Baseline

This audit uses the post-rename debug build on macOS, based on `3c88d6f`, before the demo seed and layout changes. The evidence below comes from the automated preview suite and a code walkthrough. Each named test passed on a synthetic fixture. These checks cover parts of each journey. No participant feedback, native input timings, VoiceOver results or end-to-end manual completions are claimed. The earlier visual review covered the wide demo at 1180 × 712.

## Repeatable walkthrough

Use fresh isolated Demo profiles in both wide and compact windows. Use Board Demo for the board journey. For each run record actual actions, wrong turns, completion, focus, and the selected task or date before and after. Keep the pre-change screenshots with the Stage 1 commit and compare the same viewport on the candidate build.

| Journey | Actions and expected result | Baseline evidence and risks |
|---|---|---|
| Capture and plan | Open Inbox with ⌘1. Press ⌘⇧I, enter a distinctive title and press Return. Select Today, then set tomorrow as Deadline in details. Check the same task in Today and Day. | `capture_preserves_drafts_and_can_be_undone` and `task_without_board_keeps_edits_and_independent_deadline` passed. Today looks like metadata. A later deadline on a task planned today does not put it in Agenda. |
| Review and focus | Schedule a task for yesterday. Open Today with ⌘2 and complete the overdue item. Reopen it and move it to tomorrow. Check Today progress and Agenda. | `overdue_progress_survives_edits_and_resets_tomorrow` and `upcoming_groups_include_inbox_deadlines_and_exclude_ongoing_spans` passed. Several counts compete for attention. Agenda uses the earliest day or deadline and omits undated goals. |
| Plan across scales | Press ⌘4, select 1 January 2027, visit Week and Month, then return to Calendar. Verify 1 January stays selected across ISO week 53. | `boundary_week_keeps_month_and_placement` and `compact_month_selection_add_and_resize_share_one_date` passed. The Month week header counts day tasks while its adjacent list contains week goals. |
| Edit and resume | Open a task, expand its long note, scroll and edit in the middle. Open When, change a draft date, press Escape and resume typing. Close and reopen. Check text, caret, scroll, date and keyboard focus. | `long_email_click_and_scroll_survive_editing`, `deadline_toggles_calendar_and_input_without_committing_the_draft` and `closing_during_autosave_keeps_latest_text_and_one_undo` passed separately. The compact inspector obscures the toolbar and provides no explicit close action. The combined focus path needs foreground verification. |
| Board and child | Open a parent, add a child, move it with Move to column, complete it, then press ⌘Z. Check its column, parent progress and visibility with the column collapsed. | `cards_preserve_column_order_and_cross_board_previews` and `board_draft_survives_delete_undo_and_explicit_recovery` passed. A child on this board can also appear as a step. List view loses column context. |
| Recover | Leave an inline draft, switch pages, then use draft review to resume it. Check a blocked demo CLI write, finish editing and retry. Reopen Trash. Use the fault-injection test for reload failure and check stale edits remain blocked until recovery. | `compact_review_resumes_and_discards_hidden_draft_by_keyboard`, `ipc_protects_editors_and_allows_quit_after_failed_refresh` and `failed_reload_after_restore_blocks_stale_edits` passed separately. Keep draft recovery and Retry visible at minimum size. |

## Priorities for verification

Check preservation of edits and blocked writes first. Inspect accessible names, keyboard reachability and focus return for each action, including the nearest surviving task after deletion. Then check count parity, board duplicates and date navigation. Repeat the six routes with the new labels before signing off. The full foreground, keyboard-only and VoiceOver walkthroughs remain open.

## Local Bearing candidate

The pre-refinement screenshots are in commit `38560db`. The demo now includes Inbox items, future tasks, a deadline, timed blocks and a small board. Only new demo profiles receive these examples. The performance fixture separately preserves the original 17 examples, 10,000 total tasks, 100 board cards and a daily backup.

- The preview tests exercise 12 widths across four pages and two palettes with long English and CJK titles. The keyboard test selects an Inbox task, moves it down, undoes the move and opens the menu. Details tests exercise scheduling, text saves, recovery and focus. List pages can restore a neighbouring selection. On surfaces without a selectable list, focus can return to the board.
- In a disposable macOS demo with calendar access disabled, the native accessibility tree exposed 34 buttons and four checkboxes on Inbox. A live CLI write and standalone reopen succeeded. Counts alone cannot establish reading order or spoken labels.
- A local 10,000-task release trace during refinement measured median launch at 699 ms. The 95th percentile in milliseconds was 18.58 for Inbox, 18.12 for Today, 20.10 for Calendar, 18.61 for Board, 18.10 for search, 18.43 for typing echo and 17.97 for scrolling across 901 intervals. An earlier pre-rename trace timed out after launch measurements. These samples do not establish performance parity for every path.
- Before sign-off, repeat the six journeys with foreground keyboard input and VoiceOver. Check native Windows and Linux builds of this revision, compositor timing, allocation profiles and CLI tails, and investigate the earlier launch outlier. The previous green native CI run predates the rename.

### macOS accessibility snapshot

Both runs used the wide preview fixtures. Temporary builds left the window open after saving the image so a native accessibility client could traverse its children. The original build at `38560db` exposed three window buttons and zero checkboxes on each page. The candidate includes the richer demo seed. Counts below include window controls and depend on visible content. Calendar additionally exposed a table with five rows and 40 cells.

| Page | Buttons | Checkboxes | Headings | Lists | Text fields |
|---|---:|---:|---:|---:|---:|
| Horizons | 52 | 17 | 6 | 5 | 0 |
| Inbox | 31 | 3 | 1 | 0 | 1 |
| Today focus | 31 | 3 | 1 | 0 | 1 |
| Calendar | 117 | 9 | 1 | 0 | 0 |
| Day | 78 | 4 | 1 | 0 | 0 |
| Week | 46 | 8 | 1 | 0 | 0 |
| Month | 36 | 7 | 1 | 0 | 0 |
| Year | 54 | 6 | 1 | 0 | 0 |
| Agenda | 30 | 3 | 1 | 0 | 0 |
| Completed | 23 | 2 | 1 | 0 | 0 |
| Trash | 22 | 0 | 1 | 0 | 0 |
| Settings | 29 | 0 | 1 | 0 | 0 |
| Board | 40 | 6 | 6 | 6 | 0 |
| Board List | 31 | 6 | 4 | 4 | 1 |

### Local regression checks

- Workspace, macOS preview and Windows preview feature suites passed on macOS. The manual list draw test ran separately. Formatting, locked Clippy with warnings denied, dependency checks, workspace binaries, release CLI, no-default desktop build and both signed macOS bundles passed locally. Independent captures matched all 28 final reference images byte for byte.
- A parallel CLI run hit a transient profile lock during fixture setup. The test harness now guards short-lived profile initialization and subprocess spawning with the same mutex. It releases the mutex before waiting for the child. Ten consecutive IPC suite runs passed, followed by a green workspace run. Production locking is unchanged.
- The bounded SQL test, release mutation and scale harnesses and five-document close check passed. The native trace's longest scroll interval was 18.69 ms across 901 intervals. This measures callbacks, not compositor presentation.
- After concurrent builds finished, forced 10,000-task debug draws measured 11.37 ms median and 15.29 ms p95 in Inbox, and 7.14 ms median and 8.17 ms p95 in Completed. The previous [Phase 4 measurements](performance.md) were 9.19 / 10.41 ms and 6.40 / 8.61 ms respectively. Inbox drew at most 10 rows and Completed at most 13. Investigate the higher Inbox draw cost before sign-off.
- In a separate debug CLI rerun, first-page median / p95 was 57.31 / 159.80 ms standalone and 62.98 / 71.35 ms through IPC. Recheck the tails on a stable runner.
