# Showing external calendars in Horizons (historical proposal)

> This proposal records early design ideas. Controls, shortcuts, platform support and delivery milestones may have changed. See the [current desktop guide](../../README.md) and [implementation checklist](../IMPLEMENTATION.md).

Design proposal for codex/horizons. No calendar access or implementation is enabled by this document.

## Decision

Use **one timeline in Hours (Calendar → Day)** for scheduled tasks and events from selected calendars. Give each block the full width when possible and place overlaps side by side. Keep a single switch to return to tasks alone. The first release answers “Where can I fit this task?” without importing meetings or publishing work.

| Decision | Recommendation |
| --- | --- |
| Calendar access | Optional, read-only in Horizons. Start with macOS EventKit if the desired calendars are visible in Apple Calendar. Confirm account coverage before building the native adapter. |
| Volume | Choose calendars. Fetch the day being viewed on demand, wherever it falls. No fixed event count, rolling import or persistent event database. |
| Task creation | Optional second step after the viewer proves useful. Create an independent draft on request. |
| Task changes | Only normal user task actions can change tasks. Meeting updates have no authority over the plan. |
| Calendar writes | Excluded. Publishing and two-way synchronization require separate decisions. |

**For the same user task actions, Horizons must produce the same task data and Undo results with calendar display on, off, failing or refreshing.** This includes edits in progress. Calendar access must never be required to open, save, quit or recover Horizons. Horizons must also issue zero external calendar writes.

Example: a recurring task is planned for 10–11 with a Friday deadline. A meeting moves into that hour. Both remain visible. Only the user can move the task. Cancelling the meeting removes the conflict indicator. Completing the task still creates exactly the normal follow-up. Undo still reverses that completion and follow-up even if the entire calendar disappears in between.

## Boundaries in this codebase

| Area | Design rule |
| --- | --- |
| Task storage | No changes to data.db, migrations, backup, recovery or Mini Todo sync. No imported tasks, foreign keys, matching by title/time, or reconciliation jobs. |
| Domain | Keep domain::Item, Schedule, Change and Board.items unchanged. A calendar occurrence has its own opaque key, never an i64 task ID or a synthetic negative ID. |
| Commands | Calendar callbacks may replace calendar display state and request repaint only. No store calls, PreparedCommand, document flush, history entries, board reload or navigation. |
| Hours | Generalize only the interval layout in src/hours.rs to carry a typed key such as Task(i64) or Event(OccurrenceKey). Dispatch to separate renderers before any task lookup. Only task keys enter item(), set_hour, Dragged, SpanDrag or task menus. Use distinct UI IDs. |

| Other views | Leave src/agenda.rs grouping, sidebar counts, review, search, selection, bulk actions, workload, project progress and reminders untouched. |
| Data flow | A calendar reader receives a date range, time zone and selected calendar keys. It cannot receive a database handle, task list, task commands or mutable Board. Return plain occurrence values. Render conflicts from time intervals only. |

Prefer a small independent Rust library with no task or database dependencies for the reader and snapshot state. Keep the macOS bridge narrow and expose only authorization, calendar listing, occurrence reads, change observation and teardown. Review native code for writes too. This is an architectural boundary within the app, not OS-enforced read-only access.

## Hours interaction

| Content | Position and actions |
| --- | --- |
| Timed tasks | Existing styling, editor and drag behaviour. Preserve task-to-task drops and empty half-hour slots. |
| Timed events | Calendar colour plus a text or icon cue. Click for a read-only popover with calendar, time, permitted title and availability. No checkbox, resize handles or task menu. |
| All-day events | Collapsible strip above the hours, independent of task lists. Show a count when collapsed. |
| Overnight events | Show the relevant segment on each local day, with continuation markers and the full time range in details. |
| Untimed tasks including multi-day tasks | Keep in Any time on each planned day. Their inclusive end date, completion and deadline rules stay intact. Never convert external events to task spans. |

- Render one shared overlap group across both types. Use stable tie ordering. Preserve existing task-only layout when events are hidden. For dense overlaps offer an expandable list of all entries with readable labels and accessible actions. Keep all tasks reachable.
- Use actual half-open intervals for conflicts. The existing 20-minute minimum visual height is for legibility only. A 09:00–09:05 meeting and a 09:10 task may share horizontal space without a conflict. Mark overlaps with confirmed busy time as advisory only. Never move, split or reject a task.
- A full-width meeting must not block scheduling. While dragging a task, show the underlying time-slot targets over events and preview the exact proposed time. Only an explicit drop on a highlighted slot schedules it. Never snap to a meeting by its ID or start time. Keep the existing When editor available. Event clicks and email drops must not pass through to underlying task actions.
- Keep event focus separate from task selection. Escape closes event details. Task keyboard shortcuts must not operate on a previously selected task while an event has focus. Keep event details out of the task panel path that dismisses inline editing. Do not replace an active draft. Preserve scroll, caret and selection on refresh. Freeze drop geometry during drags. On revocation redact immediately and cancel any ambiguous drop.
- Update an open event popover by occurrence key only. Close it if the occurrence disappears. Never retarget it to a neighbouring event. User-created task drafts already open remain independent.

## Settings and privacy

1. Off by default. No prompt at launch. Demo uses fixtures only. Explain access before Connect. Apple requires full access to read events. Horizons uses only reads. Do not request Reminders access.
2. Start with no calendar selected. Let users choose sources and toggle individual calendars in Hours. Default to Busy labels. Offer titles per calendar only when privacy can be determined reliably, keeping private events masked. Verify provider support before promising titles. Never select replacement calendars automatically.
3. Hide stops reads, invalidates pending requests and clears displayed event data while retaining preferences. Disconnect also clears preferences and observers. Explain that revoking OS permission is separate. Neither changes a task or external event.
4. Keep occurrences in memory only. For the pilot use session preferences. For regular use persist only opt-in, opaque selections and display choices separately per profile. Never log event payloads or include them in backups. Exclude descriptions, locations, meeting links, attendees and attachments. Text deliberately saved as a task becomes ordinary task data.

### How much to load

The visible day is the initial query boundary. Browsing six months ahead loads that day directly. A past/future slider adds little while there is no background import. If later views need more data, fetch the visible week or month, and page Agenda by a bounded date interval. Consider a configurable rolling window only if an offline cache becomes necessary. Changing range or selection can evict only calendar data.

For heavy days, bound concurrent reads and render progressively. If results are incomplete or a selected source fails, identify the missing coverage, offer retry and suppress free-time claims. Never quietly show only the first N events. A complete answer from one calendar cannot establish that all selected calendars are empty.

Apple reference: [Accessing the event store](https://developer.apple.com/documentation/eventkit/accessing-the-event-store).

## Refresh and failure handling

- Query only the visible local day, from local midnight to the next local midnight. Perform provider work away from the UI thread. Read provider-expanded occurrences, including exceptions. Use a bounded snapshot rather than an incremental merge. Coalesce change notifications and refresh on visible date, focus, wake or time zone changes. Provide manual retry.
- Tag each result with a session generation, request sequence, selection, zone and interval. Accept only the latest matching response while enabled and authorized. Invalidate before clearing state. Late results after disconnect, revocation, navigation or shutdown cannot repopulate the view.
- Replace each selected calendar’s matching snapshot atomically on success, including a successful empty result. Distinguish loading, empty, stale, unavailable and permission denied. On transient failure show the previous matching snapshot with its last read time and a stale label, or show unavailable. Never imply an unread calendar is free. A successful local read does not guarantee the server is current.
- On lost access or removed account, clear affected data immediately when detected. On uncertain authorization clear all event data. Never prompt in a retry loop. If a read stalls, stop waiting in the UI, bound outstanding work and allow normal task saves and shutdown.
- Use actual instants for timed occurrences and local dates for all-day events, with exclusive ends. Clip overnight events at day boundaries. Preserve the existing wall-clock task schedule across travel. On daylight-saving transitions label ambiguous times and suppress unreliable conflict hints. Do not rewrite task times.
- Show free events without marking conflicts. Exclude cancelled and known declined events. Distinguish tentative or unknown availability. All-day entries do not automatically consume 24 hours. Adjacent intervals do not conflict. Keep simultaneous events distinct, even with identical names. Scope occurrence identity to source, calendar and occurrence, with no durable links to tasks.

## Optional Create to-do

Ship the viewer first. Add this action only if people regularly need a task from a meeting. The event remains visible. No task is created by connecting, viewing, refreshing or opening details.

1. From one occurrence choose **Create to-do**. If another draft is active, keep it intact and require finishing or cancelling that edit first. Reuse the new task editor in src/editor.rs with an optional initial title. Do not use document autosave for this draft.
2. Suggest the displayed title only when disclosure is allowed. Otherwise start blank. Default to the selected local day, untimed, including for overnight and multi-day events. Show the date explicitly. No copied recurrence, time block, deadline, date range, parent, event ID or hidden metadata. Let the user edit before saving.
3. Cancel writes nothing. Explicit Save uses the ordinary create_task path once. Prevent double submission. Keep the draft on failure. One Undo removes the new task only. Compare the outcome to manually creating the same task. A second intentional draft is allowed. Never deduplicate by title or time.
4. Subsequent moves, cancellations or disconnects cannot affect the saved task. No link back, no automatic follow-ups and no series conversion. Consider preparation and follow-up shortcuts later if they save repeated editing.

## Other views after Hours

| View | Proposed scope |
| --- | --- |
| Week | Collapsible daily event summaries. Preserve draggable multi-day task bars and week notes. |
| Agenda | Chronological event rows with distinct actions. Preserve task grouping by scheduled date and deadline. |
| Month | Optional occupancy indicators without changing task counts or notes. |
| Today focus and Horizons | Optional collapsible schedule or next meeting summary only. Keep events out of goal columns. |
| Boards, Inbox, search, review, Completed and Trash | Tasks only. |

## Delivery and release gates

| Step | Work | Gate before proceeding |
| --- | --- | --- |
| 1. Baseline | Use disposable profiles and a deterministic clock. Record existing task and Undo behaviour. Build a fake reader that can delay, fail, reorder and duplicate results. | Existing tests pass. Run the same task script with and without calendar traffic and compare outcomes. |
| 2. Day prototype | Use fixtures only. Add the unified timeline, all-day strip, visibility controls and status display. | Verify drag, keyboard, focus, autosave and narrow layouts. A calendar refresh alone produces zero task writes. |
| 3. Native pilot | Add opt-in EventKit support behind a disabled-by-default switch. Check build.rs, bundle privacy descriptions, supported macOS versions and permission handling. Keep unsupported builds functional. | Test with a disposable calendar in the packaged app. Verify access denial, revocation, offline use, wake, account removal and disconnect. Review the bridge for absence of save/delete APIs. |
| 4. Daily use | Try Day with selected calendars. Check clutter, refresh latency and whether meetings are missing. | Expand to Week or Agenda only after the isolation tests pass and Day proves useful. |
| 5. Optional task creation | Add the single draft action separately from view expansion. | Test cancellation, masked titles, editing during refresh, double submission, failed save, retry, Undo and disconnect. |

### Required regression scenarios

Use logical database contents after save and reopen, plus in-session history and UI assertions. Compare against a calendar-off control with the same clock and user actions. Instrument task writes during refresh-only periods. File timestamps alone cannot prove isolation.

- Move, rename, duplicate and cancel events, then return an empty calendar. Include an event with the exact title and time of a task. Assert unchanged task IDs, order, notes, tags, parent links, progress, board columns, dates, deadlines and repeat anchors.
- Complete a monthly repeating task near month end, refresh repeatedly, then Undo. Verify exactly one successor before Undo and none afterward. Repeat for bulk completion, Trash, restore and Undo.
- Refresh during a pending document autosave, a failed save, an inline draft, a scheduling popover and a drag. Preserve content and the same Undo grouping. Verify that Delete, Space and Return on a focused event cannot act on a previously selected task.
- Deliver yesterday's response after today's, then deliver a successful response after disconnect. Check that no old data reappears. Test an unavailable reader at startup and quit. Verify Demo never prompts or displays personal events.
- Cover midnight, multi-day and all-day entries, daylight-saving gaps and repeated hours, changed time zones, moved recurring instances, back-to-back events and dense overlaps. Confirm task workload still counts overlapping tasks separately.

- Test a meeting filling the entire timeline width, short adjacent blocks, many identical starts and narrow windows. Verify explicit drops at the chosen time, no accidental scheduling by event click and no email import through event cards. Toggle events off and compare the task-only layout.
- Test an existing multi-day task overlapping an overnight meeting. Preserve the task end date, Any time visibility, Week resize, deadline and single completion. Simulate partial calendar failure, hide and reselect a calendar, and confirm that stale titles cannot reappear after masking.

**Stop release on any unexplained task difference, lost draft, unintended calendar write or cross-profile disclosure.** Disable the reader and discard its state. No task migration or restore should be required to remove this feature.

## Future decisions

- Capacity can be a separate estimate based on working hours minus the union of busy intervals and open task blocks. Keep today's existing workload total. With incomplete calendar data, show uncertainty.
- Publishing is a separate product decision. If requested, start with explicit export to a dedicated calendar and a preview of what leaves Horizons. Keep task notes private. Define duplicate prevention, retries, Undo and deletion behaviour before enabling any writes. Remote edits and deletions must never mutate the original task automatically.
- Two-way sync is outside this plan. There is no requirement to progress to it.
