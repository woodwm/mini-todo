# Calendar and planning

[Bearing guide](../README.md) · [Day](#day-and-recurring-tasks) · [Week](#week) · [Month](#month) · [Year](#year) · [Calendar access](#calendar-availability-in-day-view)

## Calendar and scheduling

Click the heading at the top left to choose a date in Day or Week, a month in Calendar or Month, or a year in Year. The arrows move one period at a time. Escape closes the picker without changing the selection.

Picking a date from a calendar heading or from **Go to date** in the header moves every calendar view and every column on Horizons to it. **Today** does the same for the current date. **Go to date** on Backlog, a board, Agenda or Completed opens **Day** on that date. The arrows stay local: a column’s arrows and date label move only that column, and the heading arrows move only the calendar views. When a Horizons column shows a period that has ended, its **Add** button names that period.

Select **Calendar** or launch with `--calendar`. A filled date marks today. An outline marks the selected day, even when you hover over another date. Select the arrow beside Calendar to show or hide Day, Week, Month, Year and Agenda. Each profile remembers this choice. Select Calendar itself to open the grid. All pages share the same tasks. Use the sidebar or the compact view switch at the top of a smaller window. In the sidebar, Tab stops on one item and the Up and Down arrows move between the items. Cmd/Ctrl+B toggles the sidebar on wide windows.

- Click an empty day, week or month area to create an item there. Click a date or **+N more** to see its full list. Use the arrow keys and Return to browse days. Escape closes a popover or cancels a drag.
- Drag a visible task title to a day, week or month to reschedule it. To keep a goal in place and schedule one step, use **Add subtask** or **Add subgoal** instead.
- In **When**, choose Day, Week, Month or Year. Select a week row, a month or a year directly. Weeks start on Monday. Scheduling leaves deadlines unchanged.
- On Horizons, you can also browse each column independently. When the five columns do not fit, select Day, Week, Month, Year or Lifetime above the board to bring that column into view. The underline tracks the visible columns as you scroll horizontally. Resizing keeps the chosen column in view. **Expand ↗** opens today in Day. **Choose from Backlog** under today lists work waiting for a day. **Review earlier** lists unfinished goals for the longer periods. Reschedule them with **When**.
- Use **Undo** or Cmd/Ctrl+Z outside a text field to reverse changes in the current session. The app saves locally after each change.

## Choosing a view

| View | What it shows |
| --- | --- |
| [Backlog](tasks.md#backlog) | Tasks with no date, and tasks whose day has passed. |
| Day | The selected date’s timeline and untimed tasks. Expand the deadline count for tasks due that day but not scheduled on it. |
| Agenda | Future tasks grouped by the earlier of the planned day and deadline. Follow the links below the list to see undated goals for this week, month or year. |
| Completed | Finished tasks across boards. Select a checkmark to reopen a task. |

A deadline alone does not schedule a task. Use **When** to put it on the calendar.

## Day and recurring tasks

Open **Calendar → Day** or launch with `--hours` or `--today`. **Fit day** shows one column from 07:00 to 22:00, and stretches to include anything earlier or later, plus the current time on today. If the window is too short for that, the column scrolls. Each block shows its checkbox and title, then its time and deadline where there is room. A ⚠ marks a task that overlaps busy calendar time. Hover over a block or focus it with Tab to read it in full. Choose **Zoom in** for all 24 hours with more room for each block, or **Fit day** to return. In a wide window **Any time** sits beside the timeline. In a compact window it starts collapsed, below the timeline in **Fit day**; open it to preview up to four untimed tasks, select **Show more** to browse the rest, or click the heading to collapse it again. Select a half-hour slot or drag a task from **Any time** onto the timeline. Drag it back to **Any time** to remove its time. A drop onto another block uses that block’s start time. Overlapping blocks appear side by side.

In **When**, select **Day** and type start and end times or use the arrows for 15-minute choices. Picking a start preserves the existing duration or suggests one hour, ending by 24:00. Choose **15m**, **30m**, **1h** or **2h** to set the end from the start. **Clear time** leaves the date and repetition intact. Moving off a day clears the time and repetition when applied.

**Repeat on completion** supports daily, weekly, monthly and yearly intervals. Each completion creates one next occurrence based on the planned date, retaining title, time, parent, board and column. Deadlines apply only to the current occurrence. Month-end schedules return to the original day when possible. Undo removes the new occurrence and reopens the old one. Reopening and completing an older occurrence again does not duplicate its successor. To stop a series, set **Off** on the latest pending occurrence.

## Workload

Today's workload adds the lengths of open time blocks scheduled for today. Overlapping blocks count separately.

## Plan and prioritise

Open **When** in task details or the task menu. Choose Day, Week, Month, Year or Lifetime, or choose **Clear date** to leave the task without one. A task with no date opens on the Day calendar, so choosing or typing a day schedules it. Day tasks can repeat on completion.

In task details, one click on the date in **When** puts the cursor in that row, with the calendar below it. Type a day, or pick one in the calendar, which stays open. **Time** and **Repeat** fold the calendar away, and clicking **When** brings it back. When no task details are on screen, the picker has its own **When** row to type in. Weeks, months, years and Lifetime are chosen in the picker rather than typed.

 **Apply** saves the date, time and repetition together. Escape discards the draft. New tasks use the same controls under **When** and save with the title. To remove an independent deadline, choose **Deadline → Clear deadline → Apply**.

## Typing dates

The **When** and **Deadline** fields accept:

- **today**, **tomorrow**, **weekend** or **this weekend**, and **next week** (its Monday).
- A weekday such as **fri** or **friday**. It means the next one, so **fri** typed on a Friday is a week later.
- A day and the name of a month, in full or three letters: **15 jan** or **15 january**, with a year if you like: **15 jan 2027**. A weekday may come first, as Bearing shows dates: **wed 23 dec** or **Wed 23 Dec 2026**.
- **2027-01-15**.

Capitals and extra spaces do not matter. Without a year, a date is the next time it comes up, counting today, and **29 feb** waits for a leap year. With a weekday, a day of this year that has already passed is also read, as Bearing shows it.

While a date field has the cursor, the status bar (the foot of the full editor) shows the date that was read, with its weekday and year, or why the text cannot be read. Bearing does not guess: write the month as a word instead of **1/2**, and correct dates such as **31 feb** or a weekday that does not match. Unreadable text is never saved. It stays in the field, with a red border.

Today’s progress counts the tasks planned or due today. Unfinished tasks from earlier days wait in [Backlog](tasks.md#backlog).

Choose **Mark priority** in task details or the task menu. Only priority tasks show a star after the title. Hover over a row and drag its dotted handle onto a task title to reorder within a list or period. Scheduled times still determine chronological order. Drag the title itself to reschedule.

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
