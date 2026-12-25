# Writing tasks from a Rust host

[Bearing guide](../README.md) · [Profile ownership](rust-api.md#profile-ownership) · [Requests](#version-1-requests) · [Retries and recovery](#confirmation-retries-and-recovery)

The [mutation module](../crates/bearing-core/src/mutation/mod.rs) includes a runnable
Rust example of preview, apply, retry and undo. It shares the same
`Workspace` as the read service. The library is in-process. It starts
no server and exposes no model tools itself. Hosts handle authentication,
profile selection, confirmation and refresh of open views. When the desktop
owns a profile, use the [CLI](../crates/bearing-cli/README.md) to submit changes
through its local socket. Use a temporary profile for development. Run Cargo commands from `horizons/`.

## Host configuration

Construct one `MutationService` per workspace and authorized actor session.
Choose the actual database on the host. A workspace ID scopes receipts and
does not partition the database. Replace the session when permissions change.
Supply an actor ID and kind, a timezone label and a trusted `Clock` that returns
the correct offset for that zone. `LocalClock` uses the system timezone.
Never derive these settings from tool arguments.

| MutationPolicy | Grants |
|---|---|
| default | No writes |
| capture() | One Inbox task with a title |
| planner() | Single task creation, edits, scheduling, board assignment and completion |
| full() | Also permits batches, parent changes and session undo |

Deleting, ordering and changing boards are off in every preset. Turn them on with
`allow_delete`, `allow_order` and `allow_boards`. `preview` does not support them.

All presets hide archived boards and deny notes by default. Note edits need
`allow_edit`, `allow_note_writes` and `read.allow_task_notes`. Recurrence creation
checks permissions for the generated task, including inherited links. Keep
the read and write policies consistent. Titles, tags and references can be
sensitive too. Avoid logging requests, previews or serialized responses.

## Version 1 requests

Use `MutationRequest::from_json` for wire input. Replace the sample generation
with `HorizonsService::generation()` and generate a fresh request ID on the host.
This batch creates a parent and a scheduled child, then gives the child a deadline.

```json
{
  "api_version": 1,
  "generation": "replace-with-current-generation",
  "request_id": "1797724800-draft_v1",
  "operations": [
    {"op":"create_task","title":"Prepare proposal","ref":"proposal"},
    {"op":"create_task","title":"Collect figures","ref":"figures",
     "parent":{"temp_ref":"proposal"},
     "schedule":{"horizon":"day","date":"2028-01-31","start":"09:00","end":"10:30"}},
    {"op":"set_deadline","target":{"temp_ref":"figures"},"deadline":"2028-02-01"}
  ]
}
```

The byte limit is 1 MiB. The batch limit is the smaller of 100 and the host
limit. Steps run in order in one immediate transaction. References are unique,
nonblank strings up to 128 bytes and point only to earlier creates. For an
existing target or parent use `{"id":"42","expected_revision":"15"}` from
`versioned_task`. For a board use `{"id":"7","expected_revision":"3","column_id":"0"}`
from `versioned_project`. The column is optional. IDs and tokens are strings.
Use the same initial revisions throughout a batch and match the generation.
Refresh after conflicts, including changes to a board or parent.

A host that keeps edits until it has a connection can use `apply_from` with an
`Origin`: when the edit was made, the local day that a completion counts for,
and optionally the ID of the created task or board. Later days and times count as now.

| Operation | Fields in addition to op |
|---|---|
| create_task | title and optional ref, parent, project, schedule |
| update_task | target and at least one edit to title, notes, add_tags or remove_tags |
| set_priority | target and boolean priority |
| set_completion | target and boolean completed |
| set_schedule | target and schedule |
| set_recurrence | target and repeat |
| set_deadline | target and deadline date or null |
| assign_task | target and project or null |
| set_parent | target and parent or null |
| delete_task | target. It moves to Trash and its steps become independent |
| order_tasks | target and tasks, IDs that include the target. They share the places they have now, in this order |
| create_project | name, columns and optional style |
| rename_project | project and name |
| set_columns | project and columns, all of them in order. Cards of a missing one move to the first |
| delete_project | project. Its tasks stay |

A column is `{"id":"0","name":"To do","color":0}`. A new one has an ID that its board
does not use yet. Colours are 0 to 5, or 255 for none. The result of an operation
on a board has a `project_id` in place of the `task_id`.

Omitted patch fields retain their values. Null clears notes. Titles are
nonblank and at most 1,000 characters. Notes allow 64 KiB. Add or remove
tags using arrays of up to 100 strings. Dates use YYYY-MM-DD. Day, week,
month and year take a date. Inbox and lifetime omit it. Use lowercase horizon
names. A day schedule accepts an inclusive end_date or a start/end pair in
HH:MM, including 24:00 as an exclusive end. A schedule replaces placement,
span and time. An omitted repeat preserves eligible recurrence on a single
day. Moving away from day clears recurrence. Multi-day tasks cannot repeat.
Repeat values are off, daily, weekly, monthly and yearly. Deadlines remain
independent of placement.

## Confirmation, retries and recovery

1. Call `preview(request)` for a private SQLite simulation. Show the net
   task summaries and warnings. Generated IDs remain symbolic. A changed flag
   records any effective step even when two steps cancel. The preview never
   returns note bodies. Duplicate and time conflict checks consider visible
   tasks only. Calendar events are outside this interface.
2. Keep the opaque prepared plan on the host and consume it with
   `apply_preview(plan)` after approval. A changed context, planning counter,
   local date, offset or profile generation invalidates approval. An unrelated
   edit can require another preview. Hosts that permit direct edits may call
   `apply(request)` without preview.
3. The result contains an actor-scoped change set, operation indices,
   effective changes, task IDs, per-step revisions and generated occurrences.
   Later steps can advance earlier tokens. Read fresh revisions for new work.
   Serialize failures with `ErrorResponse::from(error)`. A busy database is
   retryable. An invalid step rolls back the batch and its receipt.
4. Retry the identical typed request with `apply` after a lost response.
   Request IDs use Unix seconds, a dash and a unique 1–128 character nonce
   of ASCII letters, digits, underscores or dashes. Future and 30-day-old
   requests are rejected. Successful receipts survive restart, store a
   digest and result metadata without titles, tags, notes or reference text,
   and are pruned on subsequent successful writes. Reuse with different
   content fails. Replay rechecks permissions and returns historical results.
5. `undo(&change_set.id)` reverses the latest effective batch in that
   service session. Up to 100 inverses stay in memory. Changes to guarded
   records can prevent undo. A retry after undo reports undone. Unchanged
   batches have receipts and consume no history slot.
6. Schema 9 adds revisions and receipts. Opening an older supported profile
   migrates it. Newer profiles are rejected. Restore with exclusive access.
   Bearing checks and upgrades a copy of the snapshot, keeps a safety copy
   of the live database and changes generation on restore. Discard old
   plans, requests and sessions. The original snapshot stays intact.

For local timing and database growth run
`cargo test --release --locked -p bearing-core --test performance -- --ignored --nocapture`.
The benchmark uses temporary profiles with 100, 1,000 and 10,000 tasks
and 4 KiB of notes per task. Preview copies the database into memory.
