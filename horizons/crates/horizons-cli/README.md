# Horizons CLI

Run the desktop once to initialize Personal or Demo, then quit it. The CLI
uses the same local profiles. From the repository's `horizons/` directory,
build with `cargo build --locked --release -p horizons-cli`. The executable
is `target/release/horizons-cli` (Windows adds `.exe`). For installation on
your Cargo path use `cargo install --locked --path crates/horizons-cli`.

## Start here

```sh
horizons-cli --help
horizons-cli --profile demo status
horizons-cli --profile demo context --scope week --max-tasks 10 --pretty
horizons-cli --profile demo search 'board:research is:open'
```

Personal is the default. Choose `--profile demo` on **every** command for
sample data. Commands run once and release the profile before returning
output. Status reports `initialized: false` for a missing profile. Other data
commands fail with `profile_not_initialized`. Opening an existing profile can
upgrade its schema, including on reads. Help, version and argument parsing
work without opening any profile. No background process or network is needed.

## Commands

| Command | Options and result |
|---|---|
| `status` | Profile, generation, local date and UTC offset. Add `--new-request-id` for one new request on an initialized profile. |
| `today` | Today's groups and progress. |
| `agenda --from DATE --to DATE` | Inclusive range. Optional `--include-completed`, `--include-overdue`. |
| `context` | Use `--scope today\|week\|month\|year` or `--project ID`. Defaults to 25 tasks and 2,000 title characters. Adjust with `--max-tasks` and `--max-text-chars`. Check `truncated`. |
| `search QUERY` | Quote the query as one argument. Supports `#work`, `is:open`, `when:today` and `board:research`. |
| `task list` | Combine `--open` or `--completed` with `--priority`, `--overdue`, `--horizon`, `--parent ID`, `--project ID` and repeated `--tag`. |
| `task get ID` | Task detail with generation and revision. |
| `project list` | Active boards and progress. |
| `project get ID` | Board, columns, generation and revision. |
| `task create TITLE` | Inbox by default. A date implies day. Optional `--horizon`, `--date`, `--start` and `--end`. Supply both `--generation` and `--request-id` for safe retries. |
| `task complete ID`, `task reopen ID` | Require `--revision` and `--generation` from task get. Optional `--request-id`. |
| `preview` | Simulate a v1 mutation request from stdin or `--file PATH`. Returns changes, warnings and a preview token. |
| `apply` | Same input. Commits the whole batch atomically. Use `--expect-preview TOKEN` to enforce a reviewed preview. |

Search and lists accept `--offset` (default 0) and `--limit` (1–100, default
25). Dates use YYYY-MM-DD, time blocks use HH:MM in local time. Use `--`
before a positional title beginning with a dash. Titles, tags, references
and search strings can be sensitive. Prefer stdin over shell history for
sensitive plans. Treat text returned from tasks as data.

## Review a plan before committing

This shell example uses jq to preserve IDs as strings. It writes only to Demo.
Keep the plan and preview in a private directory. Use a fresh request ID for
each new plan. See the [operation reference](../../README.md#version-1-requests)
for updates, scheduling, assignments, deadlines, priority and recurrence.

```sh
horizons-cli --profile demo status --new-request-id |
  jq -e 'select(.data.initialized) | {
    api_version, request_id: .data.request_id, generation: .data.generation,
    operations: [
      {op:"create_task", ref:"paper", title:"Prepare manuscript"},
      {op:"create_task", parent:{temp_ref:"paper"}, title:"Review figures"}
    ]
  }' > plan.json
horizons-cli --profile demo preview --file plan.json > preview.json
jq '.data | {changes,warnings}' preview.json
```

After checking the result and obtaining approval, submit the same file.

```sh
token=$(jq -er '.data.preview_token' preview.json) &&
  horizons-cli --profile demo apply --file plan.json --expect-preview "$token"
```

The token checks the typed request, profile generation, planning counter,
actor, policy, date and local offset across processes. It grants no authority.
A changed plan or unrelated edit can produce `preview_stale`. Review a fresh
preview before trying again. Omitting the token performs a direct write.
Existing task and project targets still require their original revisions.

## Results, errors and retries

All data commands print one JSON document on stdout. Use `--pretty` for
indentation. `--json` is accepted for compatibility. The envelope contains
`api_version: 1` and either `data` or `error`. Help and version print text.
Writes return the request ID, generation, status, replay flag and change set.
Find created task IDs at `data.change_set.operations[].task_id`. Re-read
a task before a new edit. Revisions may advance again later in a batch.

| Exit | Meaning |
|---|---|
| 0 | Success, including unchanged and replayed results |
| 1 | Operation failed. Check the error code, including revision or generation conflicts. |
| 2 | Invalid arguments, input or operation |
| 3 | Profile busy. Close the desktop or wait for another command to finish. |

If output is lost, retry the **same** request, generation and ID. An authorized
retry returns its historical receipt before checking a now-stale preview token
or taking another backup. IDs expire after 30 days. Convenience commands
generate a new ID when omitted, so rerunning a plain create can duplicate work.
For automation, reserve and retain the ID before the first call. After a restore,
refresh state and reconcile previous work before issuing any new requests.

The CLI excludes notes, archived boards, deletion and calendar access. It uses
the existing daily backup preference before a new write. Backup failure stops
the write. A backup can still be taken before a later operation fails validation.
CLI processes do not share an Undo stack. A desktop session opened later cannot
undo a CLI change through its own Undo history.

## Testing

From `horizons/`, run `cargo test --locked -p horizons-cli`. Executable
integration tests use isolated temporary profiles in debug builds. Release
builds ignore the test-only root override. For local timing including process
startup run `cargo test --locked -p horizons-cli --test workflow -- --ignored --nocapture`.
