# Bearing CLI

The executable was renamed from `horizons-cli` to `bearing`. Update scripts before upgrading.

Run the desktop once to initialize Personal or Demo. The CLI works with
the desktop open or closed. From the repository's `horizons/` directory,
build with `cargo build --locked --release -p bearing-cli`. The executable
is `target/release/bearing` (Windows adds `.exe`). For installation on
your Cargo path use `cargo install --locked --path crates/bearing-cli`.

On macOS, the DMG includes the CLI inside Bearing.app. See the
[terminal setup instructions](#terminal-access-on-macos) for the optional command shortcut.

## Start here

```sh
bearing --help
bearing --profile demo status
bearing --profile demo context --scope week --max-tasks 10 --pretty
bearing --profile demo search 'board:research is:open'
```

Personal is the default. Choose `--profile demo` on **every** command for
sample data. Status reports `initialized: false` for a missing profile. Other data
commands fail with `profile_not_initialized`. Opening an existing profile can
upgrade its schema, including on reads. Help, version and argument parsing
work without opening any profile. No background process or network is needed.

## Terminal access on macOS

Move Bearing to Applications and open it. In **Settings → Command Line Tool**,
choose **Install Command Line Tool**. This creates a link at `~/.local/bin/bearing`
for your account. It leaves existing files and shell settings alone.

Try `bearing --version` in Terminal. If zsh cannot find the command, add
`export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` and open a new terminal.
For automation tools that use a different PATH, call the bundled executable directly.

```sh
/Applications/Bearing.app/Contents/MacOS/bearing-cli --profile demo status
```

Keep the app in the same folder when updating it so the link keeps working.
To remove the shortcut, verify its target with `readlink ~/.local/bin/bearing`
and remove just that link with `unlink ~/.local/bin/bearing`.

## While the desktop is open

The desktop owns its profile and serves CLI requests over a local socket.
Reads and previews use saved data. While an editor or draft is open,
`desktop_edits_excluded: true` indicates that unsaved changes were excluded.
Writes return `desktop_editing` (exit 3). Finish the edit or open [**Drafts**](../../docs/tasks.md#pending-drafts)
in Bearing to resume and save or discard pending tasks. Drafts on other
pages also block writes.

During a save, backup, restore, drag or pending email drop, reads, previews
and writes return `profile_busy` (exit 3). Wait for the operation to finish.
If Bearing reports a failed reload, choose **Retry reload** or restart
the desktop. After restoring a backup, read the new generation and review
saved state before preparing another request.

Each successful change refreshes the board and **clears the entire desktop
Undo history**. Failed requests, unchanged operations and receipt replays
preserve it. Review a preview before applying a batch.

The socket lives under the profile in `.ipc`. Treat other programs running
as your OS user as trusted. No TCP port, daemon or manual routing is needed.
On Unix the socket directory is private to its owner. Windows relies on the
user's local application data permissions. If local sockets are unsupported,
the profile path is too long or the listener cannot start, the GUI still
works. Close Bearing to use the CLI directly. BoardDemo has no listener.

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
each new plan. See the [operation reference](../../docs/mutations.md#version-1-requests)
for updates, scheduling, assignments, deadlines, priority and recurrence.

```sh
bearing --profile demo status --new-request-id |
  jq -e 'select(.data.initialized) | {
    api_version, request_id: .data.request_id, generation: .data.generation,
    operations: [
      {op:"create_task", ref:"paper", title:"Prepare manuscript"},
      {op:"create_task", parent:{temp_ref:"paper"}, title:"Review figures"}
    ]
  }' > plan.json
bearing --profile demo preview --file plan.json > preview.json
jq '.data | {changes,warnings}' preview.json
```

After checking the result and obtaining approval, submit the same file.

```sh
token=$(jq -er '.data.preview_token' preview.json) &&
  bearing --profile demo apply --file plan.json --expect-preview "$token"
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
| 1 | Check the error code for conflicts, unavailable results or uncertain outcomes. |
| 2 | Invalid arguments, input or operation |
| 3 | Profile busy or desktop editing. Finish the edit or wait and retry. |

For `outcome_unknown`, the write may have committed. Reuse the returned
`error.request_id` and `error.generation` with the original command and
unchanged arguments. Never retry a plain create with a fresh ID.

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

See [Contributing](../../../CONTRIBUTING.md) for setup and the [workspace checks](../../docs/development.md#choose-a-check) for changes shared with the desktop.

From `horizons/`, run `cargo test --locked -p bearing-cli`. Executable
integration tests use isolated temporary profiles in debug builds. Release
builds ignore the test-only root override. For local timing including process
startup run `cargo test --locked -p bearing-cli --test workflow -- --ignored --nocapture`.
