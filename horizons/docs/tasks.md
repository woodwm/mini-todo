# Tasks and project boards

[Bearing guide](../README.md) · [Capture](#quick-capture) · [Search](#search) · [Boards](#project-boards) · [Windows and Linux shortcuts](#windows-and-linux-menus) · [macOS shortcuts](#macos-menus)

## Backlog

**Backlog** holds open work with no current plan: tasks with no date, and tasks whose day has passed. Open it from the sidebar or launch with `--inbox`. Type a task and press Return to save it without a date. Cmd/Ctrl+Shift+I adds a Backlog task from any page when no popover is open. Undated tasks stay separate from Lifetime goals. A week, month, year or Lifetime goal joins Backlog only if it misses a deadline, and a week, month or year goal only after its period has ended. A card on a project board stays on its board until you schedule it, and joins Backlog only if it misses a deadline.

**Overdue** lists missed deadlines first, then unfinished days. It shows the first five until you choose **Show more**. **No date** keeps the order you give it. Point at a row and choose **Today** or **Tomorrow**, or choose **When** for another date. Tomorrow is hidden in a narrow window. To move a day task back, right-click it and choose **When → Clear date → Apply**. A warning appears if the move will clear a time block or repeat rule. Nothing moves on its own: a task you do not finish waits in Backlog and keeps its date.

To plan a day without leaving it, choose **Choose from Backlog** under today on Horizons or in Day. It also appears under an open **＋ Add** field for today or a later day, and in the panel opened by clicking a calendar day. Search the list, or switch between **Overdue** and **No date**, then click tasks to plan them for that day. Added rows stay in place until you choose **Done**. ↑, ↓ and Return work from the search field, and **Undo** reverses the last choice. A task chosen this way loses its old time block.

## Quick capture

Quick Capture adds a task without switching to the planner. Type a title and press Return to save to Backlog. Pick a board instead to put the task in that board’s first column. Escape discards the draft. It uses the open Bearing profile and leaves your current editor and inline drafts in place.

| Platform | Open from Bearing | Global shortcut | Other choice |
| --- | --- | --- | --- |
| macOS | **Bearing → Quick Capture…** | Option+Space | Control+Option+Space, or your own |
| Windows | **File → Quick Capture…** or **Quick Capture** in the sidebar | Ctrl+Alt+Space | Ctrl+Shift+Space, or your own |
| Linux | **Quick Capture** in the sidebar | Ctrl+Alt+Space | Ctrl+Shift+Space, or your own |

The global shortcut works from any app while Bearing is running. In a narrow window, open the view switcher to find **Quick Capture**. Open **Settings** and look under **Quick Capture** to change the shortcut or turn it off. The choice applies to all profiles. If a shortcut cannot be registered, Settings says it is unavailable, any shortcut that was already working stays, and the menu shows **Unavailable** when none is.

### Custom shortcut

Choose **Custom** and press the keys you want. They are saved as soon as they are accepted, and the previous shortcut stays in use until then. **Change…** records new keys. Press Escape or **Cancel**, or move elsewhere, to leave things as they were. While Bearing is recording, its own shortcuts and menu keys wait, and the current global shortcut does not open Quick Capture. Choosing another option keeps your custom keys for later.

| Key | Hold with it |
| --- | --- |
| Space or F1–F12 | At least one of Control, Option (Alt) or Command |
| A letter or number | Control or Command, and at least one more modifier |

Other keys are refused. The Windows or Super key cannot be used on Windows and Linux. Letters follow your keyboard layout. On layouts without Latin letters, the keys of your Latin layout are used. Numbers are the keys above the letters, not the number pad.

After saving, try the shortcut in another app. Success does not show that the keys are free:

- **macOS:** Bearing refuses keys that an enabled system shortcut uses. It cannot tell whether another app listens to the same keys, and both may then respond.
- **Windows:** Windows refuses keys that another app has registered. Some keyboards type a special character with Ctrl+Alt and a letter or number; Bearing warns but allows it.
- **X11:** the server refuses keys that another app has grabbed.
- **Wayland:** your keys are a preference. The desktop may assign others, and Bearing shows the ones it reports.

On Windows and Linux, Quick Capture is a small window. Press ↑ or ↓ in the title field to choose a board. The window stays above other apps on Windows. On Windows keyboards with AltGr, AltGr+Space may also count as Ctrl+Alt+Space.

Linux limitations:

- **X11:** the shortcut works as above.
- **Wayland:** the shortcut needs a desktop that provides the GlobalShortcuts portal, such as recent GNOME or KDE Plasma. The desktop may ask you to approve it and may assign different keys, which Bearing shows in Settings. Without the portal the shortcut shows as unavailable, and you open Quick Capture from the sidebar.
- Your desktop decides whether the new window takes focus. If it opens behind other windows, click it.

Choose **＋ Add** in a Horizons, Week, Month or Year column and press Return to save a title in that period. Keep typing to add more. Escape closes the inline field. Backlog and the project List view have a permanent entry field. In Board view use **＋ Add card** in the target column. Unsubmitted inline drafts stay separate by board or period during the session.

On Horizons, day tasks with a time come first in clock order, and you drag the others, by the row or its handle, to reorder them. When a column is too long for the window, **＋ Add** stays at its foot. The **Choose from Backlog** link below it reads, for example, **3 overdue in Backlog** when tasks are overdue.

**New task** in the toolbar or Cmd/Ctrl+N opens a compact editor using the active view. Select **When** to change the period, date, time or repetition. Selecting a time slot in Calendar → Day opens the expanded editor.

## Pending drafts

The footer shows **Drafts** and a count when you have unsubmitted inline text. Navigating away or pressing Escape preserves that text for this session. Open **Drafts** or press **Cmd/Ctrl+Shift+D** on the board to review each destination. Use ↑ and ↓ to select a draft, Return to resume, Delete to discard or Escape to cancel. If the destination has disappeared, choose **Move to Backlog**. Finish any existing Backlog draft first.

Before quitting or restoring a backup, resume and save any drafts you need. To proceed without them, choose **Discard all and quit** or **Discard all and restore**. A rejected restore keeps your drafts. Quick Capture is separate and Escape discards its text.

## Create a task from email

Drag one message from Outlook for Mac or Windows onto Backlog, a planning column, a calendar date, an hour slot or a board column. Drop on a board name to use its first column. If a message does not arrive, drag it to Finder or File Explorer first, then drop the resulting `.eml` or `.msg` file into Bearing. Other mail apps work when they offer the dragged message in either format.

The subject becomes the title. The sender, sent date and message become one editable Markdown note. Import uses the HTML body when available and falls back to plain text, which some `.msg` files are limited to. Headings, lists, emphasis, quotations and web links are supported. Complex layouts are simplified. Scripts, remote images and attachments are skipped. Import is local and leaves the original email alone. A second drop creates another task. The limits are 25 MiB per message, 128 KiB of notes and 2 KiB for the title.

## Task details

Click a task to open its details. Title, notes and tags save automatically. Closing saves pending text and cancels unapplied picker changes. If a save fails, retry or discard only unsaved edits. Consecutive text saves share one Undo step. Applying a date or taking another action starts a separate step. **When** sets the planned period: click its date and type, or pick from the calendar below. Press Return or select **Apply** to save it, or press Escape to discard the change. **Deadline** sets an independent due date. Press Enter or select **Apply** after typing a date. Both fields accept the [same ways of typing a date](calendar.md#typing-dates). If you close with an unapplied deadline, Bearing asks whether to apply it, discard it or keep editing. Boards are optional. Tasks created on a board belong to it, and subtasks inherit their parent’s board. Select **Board → Remove from board** to keep a task without a board. If there are no available boards, unassigned tasks hide the Board field.

In compact details, use the circle beside the title to complete or reopen the task. The star toggles priority. Open **More task actions** to delete the task.

Choose **Edit Markdown** to change the source and **Preview** to read the formatted note. The right-hand details panel autosaves while you type. Drag its left edge to resize it. Click outside or press Escape to save and close. Return in the title or tags field also saves and closes. Undo on the board reverses the last group of edits. If saving fails, **Discard unsaved changes** closes the panel and keeps the last saved version.

Choose the **Expand task details** button to work in the full Bearing window. The editor autosaves after a short pause and before leaving. Click in the notes to type at that position. **Edit** or Return in the title resumes writing in the visible part of the note. Reading and editing share the same scroll position. Inline Markdown markers appear around the caret. Use the toolbar or ⌘B and ⌘I to format text. Click outside the notes, choose **Done**, or press Escape to finish editing. Press Escape again or choose **Back** to return to your previous view. **Compact view** returns to the details panel. Undo while typing works in the focused field. Back on the board, Undo restores the state before the last group of consecutive autosaves.

Use **Details** to show or hide scheduling, deadline, board, column, tags and subtasks. On narrow windows this opens a drawer. Tags are optional. Enter `work` or `#work` to create the same searchable `#work` tag. Repeating tasks carry notes and tags forward.

## Organising tasks

In the demo, open **Write introduction** to add a subtask or **Submit manuscript** to add a subgoal. Schedule children independently. Completing a child updates the parent’s progress and leaves the parent open.

- Drag a task title between Horizons columns to place it in the destination column’s displayed period. The original item and its links are preserved. Click a dated column heading to open Day, Week, Month or Year.
- Right-click a task title to change its plan, mark it complete, add a child or delete it. Deleting a parent leaves its immediate children independent. Undo restores their links. Deleted tasks are hidden locally and retained in the database.
- Choose **Link to parent…** or **Change parent…** to find an existing parent. You can also unlink it. Parent changes preserve placement. The picker excludes the task and its descendants.

## Search

Press **Cmd/Ctrl+F** or choose **Search** to find titles, notes and tags across all periods, including completed items and Backlog. Select one of up to 100 matches to open its details.

Clear the query and select a tag in Search to search for it. Each word can match a different part of the task. For example, `report review #work` finds a task titled “Report” with “review” in its notes and a saved or inline `#work` tag. Tag matching ignores case and distinguishes `#work` from `#workshop`. Escape closes search.

Combine text and tags with filter buttons or type a query such as `report #work is:open is:starred board:design when:upcoming`. Each `board:` term matches part of the board name. Use `is:done` for completed work. Date filters accept `when:today`, `when:overdue`, `when:upcoming` or an exact day such as `when:2027-01-15` for a scheduled date or deadline.

Choose **Save search** to keep the query in this profile. Clear the search field to see saved queries. Select one to run it, then choose **Remove saved search** to forget it.

## Task lists and bulk actions

In Backlog, Agenda and Completed, press Escape to leave an input field before using list shortcuts. Use ↑ and ↓ to select a task, Return to open it, Space to toggle completion, P to toggle priority or S to open **When**. M opens the task menu. Use C on a board task to move it to another column. Use Alt+↑ or Alt+↓ to reorder open tasks where the list supports reordering.

Cmd-click task titles to select several tasks. Shift-click to select a range in the displayed order. The toolbar lets you schedule tasks for a day, complete open tasks, add comma-separated tags or move tasks to Trash. Escape clears the selection. One Undo reverses the entire action, including follow-up tasks created by repeating schedules.

## Undo history

Click **Undo** in the toolbar to see this session’s changes, newest first. Each row shows when you made the change, with the date if it was an earlier day. Typing in one task is a single change and shows its latest save. Select a row to highlight that change and everything newer. Check the count, then confirm to undo the highlighted changes together. Use ↑ and ↓ to select, Return to confirm or Escape to cancel. A bulk action counts as one change. Restoring a backup or quitting clears history.

On the board, **Cmd/Ctrl+Z** still undoes just the latest change. In a text field it edits the field’s own history.

## Project boards

Choose **Boards ＋** in the sidebar or **Boards… → New board** in the compact page menu. Enter a unique name and choose Blank, Research, Launch, Learning, Personal or Travel. The large, read-only preview shows the columns, cards and linked steps as they will appear. Scroll sideways to see more columns or vertically within a column to see more cards. Toggle **Use current periods** to preview planned dates before creating the board. Tasks start without a date unless you select **Use current periods** to place dated steps in the current day, week, month or year.

From `horizons/`, try `cargo run --locked -- --board-demo` for a sample Manuscript board. Its database is stored in `Bearing/BoardDemo`, separate from the standard demo and personal profile. Changes persist between launches.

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
- Drag a card up or down to reorder its column, or onto another column to move it there. A line shows where it will land. Drop it in the space below the cards to put it last. Hold a card near the edge of a wide board or a long column to scroll it. When a board is wider than the window, drag the bar below it to scroll, click anywhere along the bar to jump there, or use the arrows beside it. You can also right-click and select **Move to column…**. Moving a card preserves its schedule, deadline and completion state, even in a column named Done. Click the circle to complete the task.
- Open a card and [type a date](calendar.md#typing-dates) in **Deadline**, then press Enter or select **Apply**. Use the calendar button to pick a date. Clear the field and apply it to remove the deadline. Cards preview up to two direct children outside this board. Progress counts every direct child, including cards hidden by filters or collapsed columns.
- Press Return in **＋ Add card** to add an unscheduled task to that column. New children inherit their parent’s board and column. Adding from **New task** or List uses the first column, as does moving a task onto another sidebar board.
- The progress bar counts completed tasks across all periods. **Board options** lets you rename, favourite, duplicate, archive or delete the board. Favourites appear first. Archiving hides the board from the sidebar and keeps all its tasks in place. Restore it from **Archived…** or the compact **Boards…** list. Deleting a board also leaves its tasks in place.
- **Duplicate board** makes a fresh checklist. **Save as template…** on a populated board saves a snapshot for reuse from the new board picker. Both preserve columns, colours, card placement, titles and links within that board, including completed steps as open work. Deadlines, exact dates, times, repeat rules and links to other boards are omitted. Board and template names share one namespace.
- Undo immediately after creating a board removes the board and the tasks it generated together.

## Windows and Linux menus

The menu button at the start of the top row shows **File**, **Edit**, **View** and **Help**. They stay hidden until you select it or use the keyboard. Press **Alt+F**, **Alt+E**, **Alt+V** or **Alt+H** to open a menu directly. **Alt** or **F10** opens File. Use the arrow keys to move through commands, Enter to choose and Esc to dismiss. The menu preserves the focused text field.

**Ctrl+1** through **Ctrl+5** open Backlog, Day, Horizons, Calendar and Completed. **Ctrl+T** returns every calendar view and Horizons column to today. **Ctrl+B** toggles the sidebar in a wide window. **File → Settings** opens with **Ctrl+,**. Use **Ctrl+N** for a task in the current view, **Ctrl+Shift+I** for a Backlog task and **Ctrl+F** to search.

## macOS menus

Press **⌘1–5** to open Backlog, Day, Horizons, Calendar or Completed, in that order. **View → Calendar View** opens Day, Week, Month, Year or Agenda. **Go to Today** (⌘T) returns every calendar view and Horizons column to today. It is available on Horizons and the calendar pages. Use **⌘B** to hide or show the sidebar in a wide window.

**File** creates a task in the current view (⌘N), a Backlog task (⇧⌘I) or a board. **Edit → Search Tasks** (⌘F) searches across views. Finish editing or dismiss an open panel to use board navigation again. **Help** reopens the shortcut list or the getting started guide.
