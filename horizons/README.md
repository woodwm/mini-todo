# Bearing

A native Rust and GPUI desktop planner. Run these commands from the repository's `horizons` directory.

```sh
cargo run --locked -- --demo
cargo run --locked
```

The first command opens a separate sample board. Quit it before running the second command to open your own board. Both save locally. On macOS the databases live under `~/Library/Application Support/Bearing/` in `Demo/data.db` and `Personal/data.db`. A demo is populated only on initial creation. Neither profile opens Mini Todo's database or starts its sync services.

## Command line

The [Bearing CLI](crates/bearing-cli/README.md) provides JSON queries,
previews and atomic updates for scripts and AI tools. Build it with
`cargo build --locked --release -p bearing-cli`. Initialize the profile in
the desktop app. Leave it running for live updates or close it to work directly
with the profile. An effective CLI change clears the open board’s Undo
history. Rejected, unchanged and replayed requests preserve it. While an editor
or draft is open, queries and previews use saved data and flag excluded edits.
Finish editing or resolve [pending drafts](#pending-drafts) before applying changes.

### Terminal access on macOS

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

## Try it

Select **Draft proposal**, choose **When → Day → Today**, then **Apply**. Click its circle to complete it. Quit and reopen the demo to verify the change. Select **Write introduction** to add a subtask or **Submit manuscript** to add a subgoal. Children can be scheduled independently. Their progress updates the parent without completing it automatically.

New profiles show a short guide. Dismiss it at any time and reopen it from **Settings → Show getting started**. Select **Shortcuts** in the footer for keyboard help.

## Calendar availability in Day view

Open **Settings → Calendars** and choose **Google Calendar**, **Outlook / Microsoft 365** or **Apple Calendar**. Select the calendars to display. On the demo board, **Use samples** offers University and Personal without accessing any accounts.

**Day** shows events alongside tasks. Click an event for details, press Escape to close it, or choose **List** for overlapping entries. **Week** and **Month** summarize busy time, counting overlapping intervals once. Click a calendar count in the grid to open that day. Bearing never writes to your calendars or moves tasks to avoid conflicts.

Titles are off by default. Turn on **Show event titles** for this session to include them. Calendar choices live in `Personal/calendar-selection.json` outside the task database. Cloud identifiers are hashed. Event data, account labels and tokens stay in memory. Avoid selecting the same calendar through both Apple and a direct connection if you want to see each event only once.

In Day, use **Calendars** to temporarily hide individual sources or refresh. **Hide** pauses all reads and keeps your choices. In Settings, **Sign out** removes one cloud account and its selections. **Disconnect** clears all calendar selections and sessions. Manage provider permissions separately in your Google or Microsoft account or **System Settings → Privacy & Security → Calendars** on macOS.

### Google Calendar and Microsoft Outlook

Sign in through your browser once per session. Repeat for additional accounts. Reopen Settings after restarting Bearing and sign in again to reuse saved selections. Direct Microsoft access covers Outlook.com and Microsoft 365 / Exchange Online. For an on-premises Exchange account on macOS, use Apple Calendar if the account is available there.

For a development build, configure each provider you want to use before launching Bearing.

- Enable the Google Calendar API and create a [Desktop app OAuth client](https://developers.google.com/identity/protocols/oauth2/native-app). Set `BEARING_GOOGLE_CLIENT_ID` and, when issued, `BEARING_GOOGLE_CLIENT_SECRET` from the desktop client credentials. The app requests read-only calendar list and event scopes. Add test users if your consent screen is in testing.
- Register a Microsoft Entra application supporting organizational and personal Microsoft accounts. Under **Mobile and desktop applications**, add the [loopback redirect](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url) `http://localhost`. Grant delegated [Calendars.ReadBasic](https://learn.microsoft.com/en-us/graph/api/user-list-calendars?view=graph-rest-1.0) and allow `offline_access` for token refresh. Set `BEARING_MICROSOFT_CLIENT_ID`. No Microsoft secret is used.

Supply these variables in the environment of the running process, for example by launching `cargo run --locked` from the configured shell. Both public IDs can also be set at build time. The Google secret is read only at runtime. Keep credentials out of source control. Browser sign-in uses PKCE and a temporary loopback port. An organization may require administrator approval.

### Apple Calendar on macOS

Default macOS builds include EventKit. Apple Calendar needs macOS 14 or newer and the bundled app for the system permission prompt. Quit Bearing and run these commands from `horizons/`.

```sh
./bundle-macos.sh
open target/debug/Bearing.app
```

Choose **Apple Calendar** and grant full calendar permission when prompted. Bearing only reads events. After restarting, choose **Show** in Day or **Resume** in Settings. To build without EventKit, use `BEARING_EVENTKIT=0 ./bundle-macos.sh`.

## Windows menus

The title bar contains **File**, **Edit**, **View** and **Help**. Press **Alt+F**, **Alt+E**, **Alt+V** or **Alt+H** to open one directly. **F10** opens File. Use the arrow keys to move through commands, Enter to choose and Esc to dismiss. The menu preserves the focused text field.

**Ctrl+1** through **Ctrl+5** open Inbox, Day, Horizons, Calendar and Completed. **Ctrl+T** returns the current planning scale to today. **Ctrl+B** toggles the sidebar in a wide window. **File → Settings** opens with **Ctrl+,**. Use **Ctrl+N** for a task in the current view, **Ctrl+Shift+I** for an Inbox task and **Ctrl+F** to search.

## macOS menus

Press **⌘1–5** to open Inbox, Day, Horizons, Calendar or Completed, in that order. **View → Calendar View** opens Day, Week, Month, Year or Agenda. **Go to Today** (⌘T) returns a dated calendar to today at the same scale. In Horizons it resets the columns to the current periods. Use **⌘B** to hide or show the sidebar in a wide window.

**File** creates a task in the current view (⌘N), an Inbox task (⇧⌘I) or a board. **Edit → Search Tasks** (⌘F) searches across views. Finish editing or dismiss an open panel to use board navigation again. **Help** reopens the shortcut list or the getting started guide.

## Task lists and bulk actions

In Inbox, Plan & review, Agenda and Completed, press Escape to leave the input field. Use ↑ and ↓ to select a task, Return to open it, Space to toggle completion, P to toggle priority or S to open **When**. M opens the task menu. Use C on a board task to move it to another column. Alt+↑ or Alt+↓ reorders open tasks within the same group.

Cmd-click task titles to select several tasks. Shift-click to select a range in the displayed order. The toolbar lets you schedule tasks for a day, complete open tasks, add comma-separated tags or move tasks to Trash. Escape clears the selection. One Undo reverses the entire action, including follow-up tasks created by repeating schedules.

## Undo history

Click **Undo** in the toolbar to see this session’s changes, newest first. Select a row to highlight that change and everything newer. Check the count, then confirm to undo the highlighted changes together. Use ↑ and ↓ to select, Return to confirm or Escape to cancel. A bulk action counts as one change. Restoring a backup or quitting clears history.

On the board, **Cmd/Ctrl+Z** still undoes just the latest change. In a text field it edits the field’s own history.

## Plan and review

Open **Calendar → Day → Plan & review** on today’s date for overdue tasks, Inbox items and unfinished weekly goals through the current week. Choose a suggested date or **When**. Moving a weekly goal to next week keeps it a weekly goal. Scheduling it for a day turns it into a day task. Changing the plan leaves deadlines unchanged, so an overdue deadline can keep a rescheduled task in the review.

Today's workload adds the lengths of open time blocks scheduled for today. Overlapping blocks count separately.

## Quick capture

On macOS, press **Option+Space** from any app while Bearing is running, or choose **Bearing → Quick Capture…**. Type a title and press Return to save to Inbox. Optionally pick a board to also put the task in its first column. Escape discards the draft. The floating panel uses the open Bearing profile and leaves your current editor and inline drafts in place.

Choose **Bearing → Settings…** (⌘,) and look under **Quick Capture** to switch to Control+Option+Space or turn the shortcut off. If another app owns the shortcut, the menu shows it as unavailable.

Choose **＋ Add** in a Horizons, Week, Month or Year column and press Return to save a title in that period. Keep typing to add more. Escape closes the inline field. Inbox and the project List view have a permanent entry field. In Board view use **＋ Add card** in the target column. Unsubmitted inline drafts stay separate by board or period during the session.

**New task** in the toolbar or Cmd/Ctrl+N opens a compact editor using the active view. Select **When** to change the period, date, time or repetition. Selecting a time slot in Calendar → Day opens the expanded editor.

## Pending drafts

The footer shows **Drafts** and a count when you have unsubmitted inline text. Navigating away or pressing Escape preserves that text for this session. Open **Drafts** or press **Cmd/Ctrl+Shift+D** on the board to review each destination. Use ↑ and ↓ to select a draft, Return to resume, Delete to discard or Escape to cancel. If the destination has disappeared, choose **Move to Inbox**. Finish any existing Inbox draft first.

Before quitting or restoring a backup, resume and save any drafts you need. To proceed without them, choose **Discard all and quit** or **Discard all and restore**. A rejected restore keeps your drafts. Quick Capture is separate and Escape discards its text.

## Search

Press **Cmd/Ctrl+F** on the board or choose **Search**. Clear the query and select a tag in Search to search for it. Each word can match a different part of the task. For example, `report review #work` finds a task titled “Report” with “review” in its notes and a saved or inline `#work` tag. Tag matching ignores case and distinguishes `#work` from `#workshop`. Escape closes search.

Combine text and tags with filter buttons or type a query such as `report #work is:open is:starred board:design when:upcoming`. Each `board:` term matches part of the board name. Use `is:done` for completed work. Date filters accept `when:today`, `when:overdue`, `when:upcoming` or an exact day such as `when:2027-01-15` for a scheduled date or deadline.

Choose **Save search** to keep the query in this profile. Clear the search field to see saved queries. Select one to run it, then choose **Remove saved search** to forget it.

## Create a task from email

Drag one message from Outlook for Mac onto Inbox, a planning column, a calendar date, an hour slot or a board column. Drop on a board name to use its first column. If Outlook does not offer a file, drag the message to Finder first, then drop the resulting `.eml` file into Bearing.

The subject becomes the title. The sender, sent date and message become one editable Markdown note. Import uses the HTML body when available and falls back to plain text. Headings, lists, emphasis, quotations and web links are supported. Complex layouts are simplified. Scripts, remote images and attachments are skipped. Import is local and leaves the original email alone. A second drop creates another task. The limits are 25 MiB per message, 128 KiB of notes and 2 KiB for the title.

## Task details

Click a task to open its details. Title, notes and tags save automatically. Closing saves pending text and cancels unapplied picker changes. If a save fails, retry or discard only unsaved edits. Consecutive text saves share one Undo step. Applying a date or taking another action starts a separate step. **When** sets the planned period. **Deadline** sets an independent due date. Boards are optional. Tasks created on a board belong to it, and subtasks inherit their parent’s board. Select **Board → Remove from board** to keep a task without a board. If there are no available boards, unassigned tasks hide the Board field.

Choose **Edit Markdown** to change the source and **Preview** to read the formatted note. The right-hand details panel autosaves while you type. Drag its left edge to resize it. Click outside or press Escape to save and close. Return in the title or tags field also saves and closes. Undo on the board reverses the last group of edits. If saving fails, **Discard unsaved changes** closes the panel and keeps the last saved version.

Choose **Expand ↗** to work in the full Bearing window. The editor autosaves after a short pause and before leaving. Click in the notes to type at that position. **Edit** or Return in the title resumes writing in the visible part of the note. Reading and editing share the same scroll position. Inline Markdown markers appear around the caret. Use the toolbar or ⌘B and ⌘I to format text. Click outside the notes, choose **Done**, or press Escape to finish editing. Press Escape again or choose **Back** to return to your previous view. **Compact** returns to the details panel. Undo while typing works in the focused field. Back on the board, Undo restores the state before the last group of consecutive autosaves.

Use **Details** to show or hide scheduling, deadline, board, column, tags and subtasks. On narrow windows this opens a drawer. Tags are optional. Enter `work` or `#work` to create the same searchable `#work` tag. Repeating tasks carry notes and tags forward.

## Inbox

Open **Inbox** or launch with `--inbox`. Type a task and press Return to save it without a date. Cmd+Shift+I opens a new Inbox item from any page when no popover is open. Unscheduled items stay separate from Lifetime goals.

**Inbox** holds tasks you haven’t planned yet. **Calendar → Day** shows scheduled tasks and a timeline. Expand the deadline or overdue count to see open tasks missing from that day’s schedule. Overdue work appears on today’s date. **Calendar → Agenda** groups future tasks by the earlier of their scheduled day and deadline. Links below the list open undated goals for the current week, month or year. **Completed** lets you reopen tasks across boards. A deadline alone does not schedule a task.

Choose **Do today** to move an item out of Inbox and onto today’s plan, or **When** to choose another date. On Horizons, **Expand ↗** opens today in **Calendar → Day**. Choose **Horizons** in the sidebar or compact switcher to return to the five columns. On Horizons, use **Plan from Inbox** below today’s tasks to review the remaining unplanned items. To move a day task back, right-click it and choose **When → Inbox → Apply**. A warning appears if the move will clear a time block or repeat rule. Completed Inbox tasks appear under **Completed**. The sidebar count includes only open Inbox items.

The first launch upgrades the local database schema to version 9 in a transaction. Version 9 tracks revisions and request receipts. Restoring a version 8 or 9 snapshot upgrades a private copy and invalidates previous mutation requests. Version 7 email copies are converted to Markdown. When edited notes differ from the message, the original email is appended below them. Plain-text notes remain in place. Existing board tasks start in the first workflow column with their dates and completion states intact. Use this build for upgraded profiles. Older versions do not understand deleted items, boards or schedules.

## Organising tasks

- Drag a task title between Horizons columns to place it in the destination column’s displayed period. The original item and its links are preserved. Click a dated column heading to open Day, Week, Month or Year.
- Right-click a task title to change its plan, mark it complete, add a child or delete it. Deleting a parent leaves its immediate children independent. Undo restores their links. Deleted tasks are hidden locally and retained in the database.
- Choose **Link to parent…** or **Change parent…** to find an existing parent. You can also unlink it. Parent changes preserve placement. The picker excludes the task and its descendants.
- **Search** or Cmd+F finds titles, notes and tags across all periods, including completed items and Inbox. Results show up to 100 matches. Select one to open details.

## Project boards

Choose **Boards ＋** in the sidebar or **Boards… → New board** in the compact page menu. Enter a unique name and choose Blank, Research, Launch, Learning, Personal or Travel. The large, read-only preview shows the columns, cards and linked steps as they will appear. Scroll sideways to see more columns or vertically within a column to see more cards. Toggle **Use current periods** to preview planned dates before creating the board. Tasks start in Inbox unless you select **Use current periods** to place dated steps in the current day, week, month or year.

Try `cargo run --locked -- --board-demo` for a sample Manuscript board. Its database is stored in `Bearing/BoardDemo`, separate from the standard demo and personal profile. Changes persist between launches.

| Template | Workflow |
| --- | --- |
| Blank | To do |
| Research | Ideas → Experiments → Writing → Review → Published |
| Launch | Backlog → In progress → Review → Done |
| Learning | Resources → Studying → Practising → Mastered |
| Personal | Someday → Next → Doing → Done |
| Travel | Wishlist → Planning → Booked → Ready |

- Both **Board** and **List** group tasks by workflow column by default. Choose **Board options → Group list by horizon** to group the list by planning period.
- Use **＋ Column** to add a stage. The column’s **•••** menu controls its name, colour, position and collapsed state. Choose **No colour** to hide the dot beside its title. Deleting a column moves its cards to the first remaining column. At least one column stays on the board.
- Drag a card between columns or right-click and select **Move to column…**. Moving a card preserves its schedule, deadline and completion state, even in a column named Done. Click the circle to complete the task.
- Open a card and select **Deadline** to set a date independently of its planned period. Select **Clear deadline → Apply** to remove it. Cards preview up to two direct children outside this board. Progress counts every direct child, including cards hidden by filters or collapsed columns.
- Press Return in **＋ Add card** to add an unscheduled task to that column. New children inherit their parent’s board and column. Adding from **New task** or List uses the first column, as does moving a task onto another sidebar board.
- The progress bar counts completed tasks across all periods. **Board options** lets you rename, favourite, duplicate, archive or delete the board. Favourites appear first. Archiving hides the board from the sidebar and keeps all its tasks in place. Restore it from **Archived…** or the compact **Boards…** list. Deleting a board also leaves its tasks in place.
- **Duplicate board** makes a fresh checklist. **Save as template…** on a populated board saves a snapshot for reuse from the new board picker. Both preserve columns, colours, card placement, titles and links within that board, including completed steps as open work. Deadlines, exact dates, times, repeat rules and links to other boards are omitted. Board and template names share one namespace.
- Undo immediately after creating a board removes the board and the tasks it generated together.

## Day and recurring tasks

Open **Calendar → Day** or launch with `--hours` or `--today`. In a compact window, **Any time** shows the total number of untimed tasks and previews up to four. Select **Show more** to browse the rest, or click the heading to collapse the list and give the timeline more space. Use the date arrows to change days. Select a half-hour slot or drag a task from **Any time** onto the timeline. Drag it back to remove its time. A drop onto another block uses that block’s start time. Overlapping blocks appear side by side.

In **When**, select **Day** and type start and end times or use the arrows for 15-minute choices. Picking a start preserves the existing duration or suggests one hour, ending by 24:00. Choose **15m**, **30m**, **1h** or **2h** to set the end from the start. **Clear time** leaves the date and repetition intact. Moving off a day clears the time and repetition when applied.

**Repeat on completion** supports daily, weekly, monthly and yearly intervals. Each completion creates one next occurrence based on the planned date, retaining title, time, parent, board and column. Deadlines apply only to the current occurrence. Month-end schedules return to the original day when possible. Undo removes the new occurrence and reopens the old one. Reopening and completing an older occurrence again does not duplicate its successor. To stop a series, set **Off** on the latest pending occurrence.

## Plan and prioritise

Open **When** in task details or the task menu. Choose Day, Week, Month, Year, Lifetime or Inbox. Day tasks can repeat on completion. **Apply** saves the date, time and repetition together. Escape discards the draft. New tasks use the same controls under **When** and save with the title. Date fields accept today, tomorrow, weekend, next week and weekday names. To remove an independent deadline, choose **Deadline → Clear deadline → Apply**.

Today counts open overdue tasks and keeps them in progress when you finish them that day.

Choose **Mark priority** in task details or the task menu. Only priority tasks show a star after the title. Hover over a row and drag its dotted handle onto a task title to reorder within a list or period. Scheduled times still determine chronological order. Drag the title itself to reschedule.

## Calendar and scheduling

Click the heading at the top left to choose a date in Day or Week, a month in Calendar or Month, or a year in Year. The arrows move one period at a time. Escape closes the picker without changing the selection.

Select **Calendar** or launch with `--calendar`. A filled date marks today. An outline marks the selected day, even when you hover over another date. Select the arrow beside Calendar to show or hide Day, Week, Month, Year and Agenda. Each profile remembers this choice. Select Calendar itself to open the grid. All pages share the same tasks. Use the sidebar or the compact view switch at the top of a smaller window. Cmd+B toggles the sidebar on wide windows.

- Click an empty day, week or month area to create an item there. Click a date or **+N more** to see its full list. Use the arrow keys and Return to browse days. Escape closes a popover or cancels a drag.
- Drag a visible task title to a day, week or month to reschedule it. To keep a goal in place and schedule one step, use **Add subtask** or **Add subgoal** instead.
- In **When**, choose Day, Week, Month or Year. Select a week row, a month or a year directly. Weeks start on Monday. Scheduling leaves deadlines unchanged.
- On Horizons, browse each column independently. When the five columns do not fit, select Day, Week, Month, Year or Lifetime above the board to bring that column into view. The underline tracks the visible columns as you scroll horizontally. Resizing keeps the chosen column in view. **Expand ↗** opens Day with an expandable overdue count. **Review earlier** lists unfinished goals for the longer periods. Reschedule them with **When**.
- Use **Undo** or Cmd+Z outside a text field to reverse changes in the current session. The app saves locally after each change.

## Week

Open **Calendar → Week** or launch with `--days`. Click the week heading on Horizons or a week number in Calendar to open that week. Week and Calendar share the selected date. The week runs Monday through Sunday. Narrow windows show a vertical agenda.

- Click the date range and select any day in the calendar. The full week is highlighted, and switching to Day opens the exact date you picked. Use the arrows to browse weeks or **This week** to return. The keyboard arrows change the selected day or week. Return opens the selected day's list.
- Click a day heading to select the date for **New task**, or use **＋ Add** under that day. **Week goals ＋** creates an item for the week without assigning a day.
- Drag a task title between days or into the week goals area. **When → Week** also lets you schedule a task for a different week. Undo reverses the move.

## Month

Open **Calendar → Month** or launch with `--weeks`. Click the month heading on Horizons to open that month. The arrows beside the month browse adjacent months. **This month** returns to the current month.

- Each column covers a complete Monday–Sunday week. Weeks shared by two months show the same items in both. The count below each date range tracks completed week goals out of all goals for that week.
- Click a week heading to open it in **Week**. You can also select a week with the arrow keys and press Return.
- Use **＋ Add** in a column to create a weekly goal. Drag titles between weeks or to and from **Month goals**. Moving a parent keeps its linked tasks on their own dates. Undo restores the previous placement.

## Year

Open **Calendar → Year** or launch with `--months`. Click the year heading on Horizons to open that year. The grid shows all twelve months, with yearly goals above and a completed count for each populated month.

- Use the year arrows to browse and **This year** to return. Select a month with the arrow keys or click its empty space. **New task** uses that month. Click **＋ Add** to add directly to a month.
- Click a month name or press Return to open its weeks. The selected date is shared with Month, Week and Calendar.
- Drag a goal between months or into **Year goals** to leave the month open. Moving a goal preserves its children and their dates. Use **When → Year** for a different year.

## Multi-day tasks

In **When**, choose **Day** and set the start date. Expand **When** again, choose **＋ Add end date** and select the last day. Save the task or choose **Apply**. Use **Edit end date** to change the last day or **Clear end** to return to a single day. Changing the start date moves the whole range. Clear any time and turn off repeat before adding a range.

In **Calendar → Week**, drag the middle of a bar to move it or either end to resize by whole days. Escape cancels a drag and Undo reverses a change. Arrows mark continuations across weeks. Use **When** to change an endpoint outside the visible week. Scroll the bars if more than three rows overlap. Narrow windows list each range once on its first visible day.

The task appears in **Any time** and on the calendar for each planned date. Completing it anywhere completes it once. An open task becomes overdue after its last planned day or an earlier deadline. Moving it leaves its deadline unchanged.

## Week and month notes

Hover over a week or month heading on Horizons or in Calendar and click the pencil. Type a short note such as “Teaching Week 1” or “Mid-semester break”. Press Return or click outside to save. Escape cancels the edit.

Click the note to edit it. Clear the text and press Return to remove it. Undo restores the previous text. A week that spans two months has the same note in both. Notes stay with their dates and do not affect task counts or progress.

## Task reminders

Turn on **Settings → Notifications** and select **Send test notification**.
Notifications are off by default. Choose **System notifications** or
**Bearing cards**. A timed task defaults to a reminder ten minutes before
it starts. A deadline defaults to 9 am local time on its date. You can
change either default or turn it off.

Open a task and expand **Reminder**. Select one or more lead times, or
choose **Off** to skip relative reminders. On tasks without a start time,
lead times count back from the deadline reminder. For a separate one-time
alert, enter a local date and time such as `2030-05-14 15:30` and select
**Set time**. This works even for Inbox tasks. Recurring tasks copy the
relative settings to the next occurrence created on completion.

**Bearing cards** appear while the desktop app is running. Open a task,
complete it, dismiss the card, or snooze for 5, 10, 30 or 60 minutes.
The demo uses cards only. With missed reminder recovery enabled, Bearing
checks the preceding 24 hours for missed reminders.

For native macOS banners, launch **Bearing.app** and allow notifications.
The app submits up to 60 upcoming reminders to Notification Center. Those
can fire after quitting. Click to open, or choose **Complete** or
**Snooze 10 min**. Launch Bearing again to refresh the queue after CLI
changes made while it was closed. A bare development executable or denied
permission falls back to cards. Windows and Linux system notifications
require the app to be running. System settings can silence notifications.

## Checking for updates

Open **Settings → About & Updates** to check for a new stable Bearing release.
By default, Bearing checks GitHub at startup at most once every 24 hours.
You can switch off automatic checks and still check manually. These settings
and cached release details are shared across profiles in `Bearing/updates.json`
in the local application data directory. No tasks or calendar data are sent.

A dot beside Settings indicates an available update. **Remind me later**
hides the dot for that version for 24 hours. Select **Download** for your
package format. You can cancel or retry the transfer. Bearing checks the
file against the release’s SHA-256 checksum before offering **Open package**
and **Show in folder**. Opening rechecks the file and hands it to your
system. Quit Bearing before replacing the app. Installation is manual.
If the download fails, **Release notes** opens the GitHub release page.

Bearing stores downloads under `Bearing/updates` in the system cache.
Starting a new download clears leftover partial files older than a day
and cached packages for this platform older than 30 days.

## Settings, Trash and recovery

**Settings** lets you start on Horizons, Day or Inbox. Planner preferences and data stay separate for each profile. Open **Settings → Trash** to recover a deleted task after restarting. Restoring a parent reconnects children that are still available and unassigned.

Daily backups are enabled by default. Bearing makes a local SQLite snapshot on the first launch each day and checks again at day rollover. It keeps seven daily snapshots plus all manual and pre-restore copies. Choose **Back up now** before a large change. **Restore…** checks the selected file and creates a safety copy before replacing the current profile, including preferences and Trash. Restoring clears session Undo. To reverse a restore, select the corresponding **before restore** copy.

If Bearing rejects a backup, the current workspace and Undo history remain available. If the restore succeeds but the view fails to load, editing is paused. Choose **Retry reload** to read the restored profile again, or **Quit** and reopen it. Retry never replaces the database again. The same controls are available after a saved CLI change fails to refresh the desktop.

**Open folder** shows the profile directory. Copy its `Snapshots` folder to another device for protection against disk loss. **Export Markdown, CSV and JSON** writes readable copies of active and completed tasks to `Exports`. When period notes exist, the Markdown file includes them and separate CSV and JSON files contain them. Use the SQLite snapshots for full recovery. These files include private notes, so keep them in a trusted location.

## Releases

1. Update the version in `Cargo.toml` and `crates/bearing-cli/Cargo.toml`, refresh
   `Cargo.lock` and write `.github/release-notes/v<version>.md` at the repository root.
2. Push the changes to `main` and wait for Bearing CI to finish. Confirm that
   **Verify Bearing release packages** produced the `bearing-release` artifact.
3. Tag that exact commit. For example, from a clean, up-to-date `main` checkout, run

```sh
git tag -a v0.1.0 -m "Bearing 0.1.0"
git push origin refs/tags/v0.1.0
```

The **Bearing release draft** workflow checks both package versions, finds
the successful push run for that commit on `main`, and verifies all five
packages against `SHA256SUMS.txt`. It creates an unpublished GitHub draft and compares
the uploaded asset names and SHA-256 digests with the local files.
Suffixes such as `-rc.1` mark a draft as a prerelease. Review the files
and notes in GitHub Releases before publishing manually.

Use `Bearing-<version>-macOS-arm64.dmg` in new release notes for Apple silicon.
The updater also accepts the original `Bearing-<version>.dmg` filename.
On Apple silicon, open the DMG and drag Bearing to Applications. The CLI is inside the app bundle. The macOS app is ad hoc signed and unnotarized. Mini Todo desktop and cloud
use `mini-todo-v*`. Mobile uses `mobile-v*`.

### Signing the update manifest

The default empty `update-public-key.hex` enables checksum checks only.
Checksums detect corruption. An Ed25519 signature also authenticates the
manifest against a public key embedded in the desktop build.

To enable signing, generate an Ed25519 key pair on a trusted machine with
OpenSSL 3 or newer. Keep the private PEM outside the repository and store
a backup securely. From `horizons/`, with `KEY` set to a new private file
path outside the checkout, run the following once.

```sh
umask 077
openssl genpkey -algorithm ED25519 -out "$KEY"
openssl pkey -in "$KEY" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > update-public-key.hex
```

Set the repository Actions secret `BEARING_UPDATE_SIGNING_KEY` to the
private PEM. Commit only the 64 lowercase hex characters of the public
key. The draft workflow checks that both keys match and signs the exact
`SHA256SUMS.txt` bytes. Verify that the draft contains `SHA256SUMS.txt.sig`
before publishing. A build with a pinned key rejects missing or invalid
signatures. Keep signing subsequent releases with that key. Old builds
without a pin continue to check only the checksum. This signature is
separate from platform code signing and macOS notarization.

## Application icon

Edit [Dawn](assets/icons/dawn.svg) and run `cargo run --locked --example generate_icons`
from this directory on macOS (requires `iconutil`). Commit the SVG and regenerated
files in `assets/icons/` together. Normal builds use the checked-in icons.
The macOS bundle adds Dock spacing through the ICNS artwork. Windows embeds the
ICO in the desktop executable. Linux packages install the PNGs under the
`com.woodwm.horizons` icon name.

## Local macOS build

```sh
./bundle-macos.sh
open target/debug/Bearing.app --args --demo
```

This creates a local, ad hoc signed development app. Opening the app without arguments uses the personal profile.

## Development references

Use the [implementation checklist](docs/IMPLEMENTATION.md) for current work. The [initial roadmap](docs/history/PLAN.md), [interaction sketches](docs/history/INTERACTIONS.md) and [calendar proposal](docs/history/CALENDAR-INTEGRATION.md) are historical.

Keep these rules when changing the planner.

- Moving a task changes its placement and preserves its identity. Creating a child leaves the parent in place. Child progress counts direct children and never completes a parent automatically.
- Use local dates and Monday-based weeks. A task moved from the week of 28 December 2026 to 1 January 2027 should appear once on Friday with its original deadline and parent, including after restart.
- Calendar refreshes can update availability without changing tasks, open edits or Undo. Keep event data out of task snapshots and calendar selection separate from the database. See [Day view](#calendar-availability-in-day-view) for supported sources and privacy controls.

## Rust workspace

The root package builds the Bearing desktop app. The `bearing-core` library in
`crates/bearing-core` owns the task and project models, command and undo logic,
document saves, Markdown conversion, SQLite migrations and recovery. The desktop
retains the windows, calendar integration and native build steps.

The `bearing-ipc` package connects the desktop and the `bearing` client.
Run these commands from `horizons/` to check the core and then all four packages.

```sh
cargo test --locked -p bearing-core
cargo test --locked --workspace
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
```

The standalone core disables the shared Markdown crate's default GUI feature.
Use temporary profiles for tests.

If your checkout is in a synced folder, you can keep Cargo build output in a local cache. Choose a directory outside the sync root. For example, in a Unix shell with a local home directory, run

```sh
CARGO_TARGET_DIR="$HOME/.cache/horizons-target" cargo test --workspace --locked
```

The override applies to this command. Use separate target directories for simultaneous builds in different worktrees. The macOS bundle script explicitly builds in `target/` and the preview renderer writes `target/preview.png` relative to its working directory.

On macOS, `cargo run --locked --features preview -- --demo --preview` renders the current demo board to `target/preview.png` and exits. Add `--calendar` for the calendar and `--narrow` for a compact preview. With the preview feature and a demo profile, `--review` opens Today review and `--find` opens search. Always include `--demo` or `--board-demo` for sample data. Run the full renderer tests with `cargo test --locked -p bearing --features preview`. The `windows-preview` feature also exercises Windows menus on macOS.

## Profile ownership

One Bearing process owns a given local profile at a time. Personal, Demo
and BoardDemo are independent. A second launch for the same profile exits
before opening a window. If you launched from a desktop icon, the startup
error may only be visible in the console. Close the first instance and retry.
After an unexpected exit you can reopen the profile normally.
Leave the empty `.horizons.lock` file in place. Deleting it while Bearing
is open can let two processes claim the same profile.

Use [`Workspace`](crates/bearing-core/src/workspace/mod.rs) to open a profile in a Rust host.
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

Use [HorizonsService](crates/bearing-core/src/service/mod.rs) from a trusted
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

## Task mutations for trusted hosts

The [mutation module](crates/bearing-core/src/mutation/mod.rs) includes a runnable
Rust example of preview, apply, retry and undo. It shares the same
`Workspace` as the read service. The library is in-process. It starts
no server and exposes no model tools itself. Hosts handle authentication,
profile selection, confirmation and refresh of open views. When the desktop
owns a profile, use the [CLI](crates/bearing-cli/README.md) to submit changes
through its local socket. Use a temporary profile for development.

### Host configuration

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

All presets hide archived boards and deny notes by default. Note edits need
`allow_edit`, `allow_note_writes` and `read.allow_task_notes`. Recurrence creation
checks permissions for the generated task, including inherited links. Keep
the read and write policies consistent. Titles, tags and references can be
sensitive too. Avoid logging requests, previews or serialized responses.

### Version 1 requests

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

### Confirmation, retries and recovery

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

## Reproduce the GUI previews

On macOS, run these commands from the `horizons` directory.

```sh
cargo build --locked -p bearing --features preview --no-default-features
scripts/capture-previews.sh /private/tmp/bearing-previews
```

The script uses temporary demo profiles, a fixed clock and disabled calendar access. Compare the 28 wide and narrow PNGs against [the reference images](docs/baselines). See [the journey audit](docs/ux-review.md) for the remaining manual checks.
