# Bearing journey audit

## Baseline

This audit uses the post-rename debug build on macOS, based on `3c88d6f`, before the demo seed and layout changes. The evidence below comes from the automated preview suite and a code walkthrough. Each named test passed on a synthetic fixture. These checks cover parts of each journey. No participant feedback, native input timings, VoiceOver results or end-to-end manual completions are claimed. The [earlier visual review](GUI-REVIEW.md) covered the wide demo at 1180 × 712.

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
