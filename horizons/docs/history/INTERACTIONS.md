# Horizons desktop design (historical proposal)

> This proposal records early design ideas. Controls, shortcuts, platform support and delivery milestones may have changed. See the [current desktop guide](../../README.md) and [implementation checklist](../IMPLEMENTATION.md).

Draft for the first GPUI implementation. Use one board and one item type for daily tasks and lifetime ambitions. Placement answers when. An optional parent link answers why. An item can be both a step and a parent.

## Layout

- A compact toolbar holds the Horizons wordmark, Undo and New item. Keep one primary action.
- A continuous landscape runs from sunrise above Today to moonlight above Lifetime. Keep the illustration separate from labels. Cache it as a static asset and offer a compact layout that hides it.
- Use five equal lanes above 1000 logical pixels. Below that, use horizontal scrolling with a minimum lane width of 200 px in the desktop app. Keep the focused task visible. The narrow preview wraps lanes for readability.
- Use warm paper and charcoal surfaces, muted dividers and a burnt orange accent for Today and completed circles. Match OS appearance. Use 24 px serif headings, 14 px system text and 12 px date labels. Allow wrapping and dynamic row height.
- Each lane has a title, an explicit local date range, task rows and an inline add action. Lifetime has no date. A single click selects the row and opens a floating popover beside it. No details area is reserved when closed. Highlight the selected row with a leading rule. Show a clickable parent breadcrumb above the title only for linked items. Show steps with horizon names only when present. A separate circle toggles completion. Display direct-child counts as text beside a small progress bar.

## Interaction contract

| Intent | Pointer | Keyboard | Result |
| --- | --- | --- | --- |
| Capture | Add in a lane | Focus Add and press Return | Anchor the creation popover to the Add button in that lane. Return saves, Escape discards. |
| Create with context | New item | Cmd/Ctrl+N | Details open with Today selected. Create an independent item. |
| Inspect | Click title | Return on title | Show the optional parent breadcrumb, child rows with completion circles, the add action and scheduling controls. |
| Rename | Click the title in task details | Return on title | Edit the title in task details. Changes autosave. |
| Quick actions | Right-click row | Shift+F10 | Offer When, Add subtask or Add subgoal, Complete or Reopen, and Delete. Offer Link when a valid parent exists and Unlink only for linked items. |
| Dismiss | Click outside | Escape | Close the popover. Escape returns focus to the trigger. An outside click can activate another row immediately. |
| When | Select When in task details or the task menu | S on a selected task | Pick a day, a longer period, Lifetime or Inbox. When also offers Time and Repeat for day tasks. |
| Move | Drop before a row or onto empty lane space | Choose When | Insert before target or append. Preserve ID, deadline, children and parent link. |
| Reorder | Drag within lane | Cmd/Ctrl+Up or Down on title | Move one position, preserving focus. |
| Complete | Select circle | Space on circle | Keep the row in place, strike through its title and update direct parent progress. Repeat to reopen. |
| Add child | Choose Add subtask for Today or Week and Add subgoal for Month, Year or Lifetime | Activate the same action and enter a title | Create a linked item one horizon shorter by default, or Today for a daily parent. Allow a different destination. Keep the parent selected and in place. |
| Link | Right-click → Link | Shift+F10 → Link, then choose a parent | Change only the relationship. Exclude self and descendants. |
| Unlink | Right-click → Unlink | Shift+F10 → Unlink | Clear only the parent link. Undo restores it. |
| Review | Select parent or step in details | Activate a related item | Select its single row and anchor the popover to that row. |
| Remove | Right-click → Delete | Activate Delete | Detach immediate children and keep their placements. Undo restores links and position. |
| Undo | Toolbar Undo | Cmd/Ctrl+Z outside text fields | Reverse one successful mutation. Text fields use native editing history. |

The parent horizon determines the label only. Both actions create the same item type. Default destinations for Today, Week, Month, Year and Lifetime are Today, Today, Week, Month and Year respectively. Keep the parent popover open after adding or completing a child.

## Popover placement

Prefer the right side of the row with a 9 px gap. Flip left at the right edge, then use the space below or above on narrow layouts. Keep an 8 px window margin. Reposition on resize. Limit height for long step lists. Opening a popover never shifts the board. A double-click supersedes inspection. Keep the original title under the pointer until the second click. Starting a drag closes the popover. Checkbox clicks bypass inspection.

## Edge cases and delivery

Reject blank titles and cycles. Never infer a deadline from placement or mark a parent complete automatically. On write failure retain the draft, restore the last saved board and offer Retry. Cache unfinished form drafts by item and action when dismissing by outside click. Explicit cancellation clears the draft. Return focus to the originating row or add action after editing.

Start with H01–H05 in PLAN.md using Today and This week. Add the remaining lanes, date navigation and reordering during H06–H09. Implement links and child creation with H10. Period navigation is independent per lane. Use Monday-based weeks and explicit carry-forward for unfinished work.

Acceptance scenario: link Draft proposal to Submit manuscript. Move it from This week to Today, then complete it. Select Submit manuscript and check that its steps show Draft proposal once and the count increases by one. Undo twice and verify the original position and count. Repeat with keyboard alone, restart offline and verify the saved state.

## Original browser prototype

The standalone browser mock-up was retired. Its [sunrise logo](prototype-logo.svg) remains here for reference. The desktop embeds the [landscape](../../assets/landscape.svg) with the trees drawn as static paths. To inspect the original mock-up from the repository root, run `git show 59eecf3:horizons/prototype.html`.
