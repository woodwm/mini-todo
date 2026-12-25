# Sync (experimental)

[Bearing guide](../README.md) · [Run a server](#run-a-server) · [Use it from a phone](#use-it-from-a-phone) · [What happens to conflicting edits](#what-happens-to-conflicting-edits) · [How it works](#how-it-works)

Each device and a small server of your own keep a full copy of the planner. They exchange changes when they can reach each other. No device needs the server in order to work, and the server needs no device to be on.

Sync is offered **for demo profiles only** while it is experimental. Personal profiles do not show the setting and never contact a server.

## Run a server

```sh
cargo run --locked -p bearing-server -- --data ~/bearing-server
```

The server listens on `127.0.0.1:7717` and creates its data folder. It refuses a folder that holds a desktop profile. Show the key that devices need in another terminal:

```sh
cargo run --locked -p bearing-server -- --data ~/bearing-server --show-key
```

Then start a demo with `cargo run --locked -- --demo`, open **Settings → Sync** and enter `http://127.0.0.1:7717` and the key.

The server speaks plain HTTP. Devices accept an `http://` address only on the same computer. To reach the server from elsewhere, put it behind something that adds HTTPS, such as a reverse proxy or a private network tool. Use `--allow-network` only if that runs on another computer or in another container.

Anyone with the key can read and change the whole planner. The server stores the key in `server.json` in its data folder, and each device stores it in `sync.json` in the profile folder. Both files are readable only by their owner on macOS and Linux. Backups and exports do not include them.

## Use it from a phone

Open the server’s address in a browser and enter the key. The page has a view for one day, the Backlog, Horizons, a month, your boards and search, and works in a narrow or a wide window. You can add tasks, complete them, move them and undo what you just did. Select a task to edit its title, notes, dates, time, repetition, board, tags and subtasks. Edits reach each desktop at its next sync.

To change a task’s place in a list or column, drag it. On a touch screen, hold it for a moment first. With a keyboard, press Alt with the up or down arrow. Tasks with a time stay in order of time, and starred tasks stay above the others in a day. **Delete task** is at the bottom of a task’s page, and the task goes to the desktop’s Trash. **New board** is on the Boards page, and the pencil on a board changes its name and columns or deletes it. Drag a column by the dots beside its name. Screen readers also find **Move up** and **Move down** buttons for tasks, cards and columns, which are not shown, and they say the new place after a move.

Use the desktop for the Trash, and to archive boards or mark them as favourites. The page does not show calendar events, templates or period notes.

After you have signed in once, the page also opens and works without a connection. It shows the planner as it last was, with today’s date, and keeps your edits in the browser until the server can be reached. A line at the top says how many are waiting. They are sent in order when the page is open and the server answers, however long that takes. An edit that no longer fits, for example because the task was deleted elsewhere, is shown at the top with its text until you dismiss it.

Add the page to your home screen if you rely on it offline: some phones delete what a page has stored if you do not open it for a while. A private window may not store anything, and then the page asks you to keep it open until your edits are sent.

If your sign-in ends, the page hides the planner, keeps unsent edits, and sends them after you sign in again.

Away from the server’s own computer the page needs an `https://` address. Signing in stores a cookie that lasts up to 400 days. The cookie does not contain the key and cannot be used to sync. **Sign out** needs the server. It removes the cookie and everything the page has stored in that browser, and asks first if that would delete edits the server does not have.

If a phone or the key gets into the wrong hands, stop the server, run it once with `--new-key`, and start it again. Every browser is then signed out. On each desktop, turn sync off and set it up again with the new key; it carries on from where it was.

## Join, leave and restore

- The first device to join an empty server fills it. A device that joins later takes the server’s planner. If that would discard anything, Bearing asks first, and it always makes a **before sync** backup.
- **Turn off sync** stops all contact. Setting it up again with the same server carries on from there, including edits made in between.
- After you restore a backup, sync pauses. **Bring it up to date** adds what changed since. **Use the backup everywhere** makes the other devices match it.
- A copied profile folder gets its own identity at its first sync, so its edits are not mistaken for the original’s.

Local edits are sent within a few seconds. Changes from other devices are fetched every 30 seconds and when you return to the window. They wait while you are editing. Undo keeps working for everything they did not touch.

## What happens to conflicting edits

| Edits made apart | Result |
| --- | --- |
| Different fields of one task | Both are kept |
| The same field | The later edit wins |
| Notes on both devices | Both texts are kept until you tidy them |
| The same repeating task completed twice | One next task |
| Links that form a parent loop | The later link wins |
| Two boards with the same name | One gets “ (2)” |
| A task deleted on one device and edited later on another | The task is kept, or comes back from Trash. Its steps may stay independent |
| A board deleted on one device and renamed later on another | The board is kept |

Preferences, saved searches and calendar connections stay on each device. Tags count as one field.

The phone page follows the same rules, using the time you made the edit and not the time it arrived. It differs in one way: it cannot bring back a task that was removed elsewhere, so it shows you the edit instead.

## How it works

The merge lives in [`bearing_core::sync`](../crates/bearing-core/src/sync/mod.rs) and has no network code. Database triggers note each edited field, whichever way it was edited. The desktop and the server run the same merge, so they reach the same planner in any order. [Its tests](../crates/bearing-core/src/sync/tests/) show each rule and compare random edit histories.

[`bearing-server`](../crates/bearing-server/src/http.rs) answers four requests from devices. Each needs the key as a bearer token.

| Request | Purpose |
| --- | --- |
| `GET /v1/status` | The server’s ID, and whether it is still empty |
| `GET /v1/planner` | Everything, for a device that joins |
| `POST /v1/hello` | Starts a sync and spends a one-time token. A copied profile is answered with 409 and takes a new identity |
| `POST /v1/exchange` | Sends local changes and returns the missing ones |

[`web.rs`](../crates/bearing-server/src/web.rs) serves the page in [`web/`](../crates/bearing-server/web/) and answers its requests, which need the cookie. Edits go through the same `MutationService` as the CLI, with fewer permissions. The browser sends its offset from UTC, so “today” is the phone’s day even if the server is in another time zone.

Without a connection the page relies on three parts:

- [`outbox.js`](../crates/bearing-server/web/outbox.js) stores each edit before it is shown, and explains why none is lost or made twice. What you see is the server’s last copy with the unsent edits applied by [`edits.js`](../crates/bearing-server/web/edits.js).
- Each request carries an `origin`: when the edit was made, the day it counts for, and the ID the page chose for a new task. The ID is final, so subtasks and addresses made offline stay valid.
- [`sw.js`](../crates/bearing-server/web/sw.js) keeps the page’s own files. Scripts and styles have a hash of the build in their address, so a page never mixes two versions.

The page repeats some of `bearing-core`’s rules in JavaScript. [`edits.json`](../crates/bearing-server/web/tests/edits.json) and [`rules.json`](../crates/bearing-server/web/tests/rules.json) are checked against both, so change them together.

On the desktop, [`sync_client.rs`](../src/sync_client.rs) makes the requests on a worker thread and [`board/sync.rs`](../src/board/sync.rs) shows the results when nobody is editing.
