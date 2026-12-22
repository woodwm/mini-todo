# Rust profiles and queries

[Bearing guide](../README.md) · [Read service](#read-only-planning-service) · [Privacy](#privacy-and-response-size) · [Task mutations](mutations.md)

For shell scripts, see the [CLI reference](../crates/bearing-cli/README.md). Run Cargo commands from `horizons/`.

## Profile ownership

One Bearing process owns a given local profile at a time. Personal, Demo
and BoardDemo are independent. A second launch for the same profile exits
before opening a window. If you launched from a desktop icon, the startup
error may only be visible in the console. Close the first instance and retry.
After an unexpected exit you can reopen the profile normally.
Leave the empty `.horizons.lock` file in place. Deleting it while Bearing
is open can let two processes claim the same profile.

Use [`Workspace`](../crates/bearing-core/src/workspace/mod.rs) to open a profile in a Rust host.
`Workspace::open(dir, demo, day)` acquires the profile lock before initialization or migration.
`Workspace::open_existing(dir, day)` returns `Ok(None)` for an uninitialized profile.
On contention, `error.kind()` returns `ErrorKind::Busy` and `error.code()` returns
`profile_busy`. The CLI then routes the request to the desktop owner.

Clone the workspace for background jobs. Services created with `workspace.queries(...)`
and `workspace.mutations(...)` share the same connection and lock. Closing the last
handle releases ownership. The older `store::open` entry point still returns string
errors for compatibility.

This coordinates cooperating builds on a local filesystem. Older releases
and raw SQLite connections can bypass it. Keep the database and its lock
together in one directory and avoid sharing the live file via links, network
mounts or cloud sync. Use snapshots to transfer data between devices.

## Read-only planning service

Use [HorizonsService](../crates/bearing-core/src/service/mod.rs) from a trusted
Rust host with an already initialized profile. The module includes a runnable
example using a temporary demo. The standalone CLI uses this service locally. No network endpoint is installed.

Supply the local reference date and timezone in `QueryContext`. Refresh the
date when the local day changes. The timezone labels local times and does not
convert them. Each service call reads fresh data. Use `service.snapshot()?`
to run several queries against the same committed state, even if the desktop
saves again. Reads use one deferred SQLite transaction and release the connection
before filtering. Discard snapshots when changing profiles or permissions.

| Method | What it returns |
| --- | --- |
| `list_tasks` | Tasks matching all filters, in board order unless sorted. Date ranges are inclusive. Scheduled dates match any overlapping span. Period filters match the period start. |
| `get_task` | One task, its direct child IDs, parent and board information, recurrence and optional notes. |
| `search_tasks` | Desktop search syntax, including `board:research is:open when:today`. Open tasks come first. Invalid `when:` values match nothing. |
| `list_projects`, `get_project` | Board and column progress across visible tasks. Column IDs are local to a board. |
| `today` | Daily task groups and counts. Completed work follows the desktop's due-date and completion rules. |
| `agenda` | One entry per task with an overlapping day placement or deadline in range. Completed tasks and overdue tasks outside the range are opt-in. |
| `context` | A compact task map and groups of IDs. Use this for bounded model input. |

### Privacy and response size

The host sets `AccessPolicy`. Never accept it from tool arguments. Defaults
exclude archived boards, their tasks and all task notes. Reading or searching
notes requires both host permission and `include_notes: true`. A reusable
snapshot loads notes if permitted, so keep it local. Summaries and planning
context omit notes. Titles can still contain private information. Period
notes and external calendar events are outside this API.

With archive access enabled, task queries can include archived work.
Project lists additionally require `include_archived: true`. Deleted boards
leave their tasks unassigned. Hidden parents and children do not contribute
links or progress. Templates are excluded.

Serialize `Response::from(result)` for a versioned envelope with `api_version`
set to 1 and either `data` or `error`. IDs are decimal strings. Dates use
YYYY-MM-DD and blocks use HH:MM with 24:00 allowed at the end. List and
search pages default to 25 items and accept 1–100. Page a single snapshot
to avoid skipping tasks during concurrent edits.

A weekly context request can be deserialized from this JSON.

```json
{"scope":"week","budget":{"max_tasks":25,"max_text_chars":2000}}
```

Scopes are `today`, `week` (Monday start), `month`, `year` and
`{"project":"123"}`. Date scopes include overlapping goals, open Inbox and
overdue work. Their completion count covers all recorded completions in the
period, including unscheduled work. Project scope counts all completions
on that board. Group totals precede truncation. Each open task appears once
in the map and can belong to multiple groups. A title can be shortened when
`truncated` is true. The budget caps tasks at 200 and combined title length
at 20,000 Unicode scalar values. It does not limit JSON bytes or model tokens.

Run `cargo test --locked -p bearing-core --lib measure_snapshot_read -- --ignored --nocapture`
to compare snapshot reads with and without 4 KiB of notes per task.
