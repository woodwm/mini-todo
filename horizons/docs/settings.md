# Settings and recovery

[Bearing guide](../README.md) · [Backups and Trash](#settings-trash-and-recovery) · [Reminders](#task-reminders) · [Updates](#checking-for-updates) · [Problem reports](#reporting-a-problem)

## Settings, Trash and recovery

**Settings** lets you start on Horizons, Day or Inbox. Under **Theme**, choose **Light** or **Dark**, or keep **System** to match your computer’s appearance as it changes. On Windows and Linux, a window frame drawn by the system keeps the system’s colours. Planner preferences and data stay separate for each profile. Open **Settings → Trash** to recover a deleted task after restarting. Restoring a parent reconnects children that are still available and unassigned.

Daily backups are enabled by default. Bearing makes a local SQLite snapshot on the first launch each day and checks again at day rollover. It keeps seven daily snapshots plus all manual and pre-restore copies. Choose **Back up now** before a large change. **Restore…** checks the selected file and creates a safety copy before replacing the current profile, including preferences and Trash. Restoring clears session Undo. To reverse a restore, select the corresponding **before restore** copy.

If Bearing rejects a backup, the current workspace and Undo history remain available. If the restore succeeds but the view fails to load, editing is paused. Choose **Retry reload** to read the restored profile again, or **Quit** and reopen it. Retry never replaces the database again. The same controls are available after a saved CLI change fails to refresh the desktop.

**Open folder** shows the profile directory. Copy its `Snapshots` folder to another device for protection against disk loss. **Export Markdown, CSV and JSON** writes readable copies of active and completed tasks to `Exports`. When period notes exist, the Markdown file includes them and separate CSV and JSON files contain them. Use the SQLite snapshots for full recovery. These files include private notes, so keep them in a trusted location.

## Profile upgrades

The first launch upgrades the local database schema to version 9 in a transaction. Version 9 tracks revisions and request receipts. Restoring a version 8 or 9 snapshot upgrades a private copy and invalidates previous mutation requests. Version 7 email copies are converted to Markdown. When edited notes differ from the message, the original email is appended below them. Plain-text notes remain in place. Existing board tasks start in the first workflow column with their dates and completion states intact. Use this build for upgraded profiles. Older versions do not understand deleted items, boards or schedules.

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

## Reporting a problem

Choose **Settings → About & Updates → Report a Problem…**. On macOS and
Windows it is also in the **Help** menu, except while you are editing
something. If Bearing cannot reload a restored or externally changed profile,
the button is on that screen.

Bearing shows the whole report before you do anything with it. **Copy
report** and **Save to file…** use exactly that text. **Open a GitHub issue**
opens an empty new-issue page in your browser, without any of the report.
Issues are public. Bearing does not send the report anywhere, and there is
no automatic reporting.

The report contains:

- the Bearing version, debug or release build, and kind of installation
- the operating system and its version, and the processor architecture
- the database schema version
- whether the profile is Personal or a demo, whether it needs reloading, and
  whether the appearance is light or dark
- the startup view, and whether daily backups, automatic update checks,
  reminders and calendar events are on
- rough counts of tasks and boards, such as "10 to 99"
- if recording is on, recent error codes and crash locations with their times
  in UTC. A crash location is a source file and line in Bearing, Rust or a
  library it uses.

It never contains task, board, column or tag names, notes, email, search
text, drafts, calendar names, events or accounts, profile names, your user or
computer name, file locations on your computer, database queries or the
wording of error messages.

**Record recent errors**, on the report screen, is off by default. While it
is on, Bearing notes crashes and failures such as saves, backups, restores,
calendar reads and update checks. It keeps the latest 50 in `problem-log.txt` in the
profile folder, which **Open folder** under Backups and recovery shows. Each
profile has its own switch and record. Turning it off deletes the file.
Backups and exports do not include it. Errors from before you turned it on,
from the `bearing` command-line tool, or that stop Bearing from opening a
profile are not recorded.

