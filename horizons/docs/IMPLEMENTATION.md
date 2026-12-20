# Horizons implementation plan • Phases 1–5

**Status** — Phases 1–3 and the Phase 3.5 test cleanup implemented. Phase 4 native CI passed on the pre-rename branch (run 50630464532). Performance verification remains open. The Phase 5 Bearing candidate is implemented locally. See [the journey audit](ux-review.md) for verification scope and outstanding checks. See the verification records for platform coverage.
**Reviewed baseline** — `codex/horizons` at `4b1758591c899fdbea9367ad0f71aa59a11e7332`. Paths below are relative to `horizons/` unless prefixed with `../`.

**Goal** — Make profile changes safe, remove proven duplication, then separate the desktop from storage while preserving planning semantics. Measure and improve performance, then refine everyday workflows and accessibility.

## Decisions from the second review

- Fix recovery before refactoring. A failed reload after a successful restore currently reaches the ordinary error path in `src/settings.rs`. This is a code-path finding. Reproduce it with fault injection before changing it.
- Retain the deliberate protection against CLI writes during editing. Make hidden drafts discoverable and recoverable. Existing tests in `src/board/ipc.rs` already assert that hidden drafts block writes.
- Extend the existing `PreparedCommand`, `Committed`, `Commands`, `OperationOutcome` and `PlanningSnapshot` implementations. The desktop and mutation engine already share transactional execution. A second command framework would duplicate it.
- Preserve the four Cargo packages, SQLite schema, migration history, profile locations, CLI v1 JSON, IPC version and retry semantics. Keep Mini Todo storage inside core. Keep the GUI usable at every merge.
- Keep all user-facing views and integrations. During Phases 1–3, defer major navigation changes, broad file moves, persistent drafts, new schema work and performance optimization. Keep this document at `docs/IMPLEMENTATION.md` and update the checklist only after verification. Record measured bottlenecks for Phase 4 and product questions for Phase 5.

## How to run the work

Use one coordinator and up to three implementation agents. Start each wave from the last integrated green commit. Assign one isolated worktree per active worker, using branches such as `codex/horizons-p1-recovery`. Check `git worktree list` first. The original Mini Todo checkout may be on another branch with unrelated edits.

| Role | Responsibility |
|---|---|
| Coordinator | Own contracts, integration branch, shared wiring, merge order, phase gates and this checklist |
| A · Core | Store, recovery, domain, command execution and core tests |
| B · Desktop | GPUI state, drafts, rendering, native integrations and desktop tests |
| C · Interfaces | CLI, IPC transport, contract tests, CI and documentation |

**Ownership rule.** Each cell below is an exclusive write assignment. A dash means review or wait. The coordinator owns shared manifests, lockfile and module registration unless explicitly delegated to one worker for the wave. Workers propose shared edits in their handoff. For new module declarations, include coordinator wiring in the same buildable change. Once merged, run affected tests before releasing the next wave. Split a wave if two changes require the same file. Avoid simultaneous Cargo builds against a shared target directory. Reuse one out-of-tree build cache for sequential integration checks to limit disk growth.

| Wave | Agent A | Agent B | Agent C | Coordinator merge order |
|---|---|---|---|---|
| 1a | R1 core failure fixtures | R2 desktop failure tests | R3 CI baseline | C, A, B with fix in 1b |
| 1b | R2 recovery API | R2 desktop recovery | R4 IPC error constructors and tests | A, B, C |
| 1c | R5 validation helpers | R4 draft lifecycle and desktop IPC gate | R4 CLI integration tests and docs | A, B, C |
| 1d | R5 mutation adapter | R5 editor adapter and blocking work | R6 end-to-end checks | A, B, C |
| 2a | C1 store cleanup | C2 launch options | C3 documentation and prototype audit | A, B, C |
| 2b | C4 core fixtures | C4 desktop fixtures and page names | C5 dependency and CI audit | A, B, C |
| 3a | A1 workspace API and error types | A2 desktop parity fixtures | A2 CLI and IPC parity fixtures | A, B, C |
| 3b | A3 core command consolidation | A1 desktop migration | A1 IPC and CLI migration | A, C, B |
| 3c | A4 query and domain boundaries | A5 desktop state extraction | A6 dependency and compatibility checks | A, B, C |
| 3d | A4 query parity review | A4 desktop adoption, then A5 platform isolation | A6 release verification | B, C, final gate |
| 3.5a–c | Core test consolidation and fixtures | Desktop test consolidation and fixtures | CLI and IPC workflow consolidation and fixtures | Inventory, A, B, C |
| 3.5d–e | Review | Review | Review | CI timings, full gate and coverage record |
| 4a | P1 scale fixtures and core baseline | P1 interaction traces | P1 CLI and IPC baseline | A, B, C, agree budgets |
| 4b | P2 targeted reads and P3 lookup support | P3 measured rendering changes | P2 direct and IPC comparison tests | A, B, C |
| 4c | P4 correctness comparisons | P4 native traces | P4 performance report | A, B, C, full gate |
| 5a | U1 journey fixtures | U1 baseline walkthrough | U1 evidence and task scripts | A, B, C, select issues |
| 5b | U2 date and count parity tests | U2 navigation and headers | U2 help and shortcut consistency | A, B, C |
| 5c | U3 schedule and recovery cases | U3 editor, drafts and feedback | U3 independent journey checks | A, B, C |
| 5d | U4 data and performance regression checks | U4 layout and input tests | U4 native verification and docs | A, B, C, full gate |

For 4a and 4c, run timing measurements sequentially on an idle reference device. Before 5b, freeze the navigation labels under evaluation and assign menu and help files separately.

Before 1b, agree on the recovery outcome and IPC refusal types. Before 1d, integrate the validation helpers from 1c. Before 3b, freeze the workspace interface, including the bridge needed while clients migrate. Keep intentionally failing reproduction tests on the worker branch until paired with the fix. Agent C can prepare black-box tests against the agreed contract before the corresponding implementation lands.

**Worker handoff template**

> Implement [ID and wave] from [base SHA]. Edit only [owned paths]. Read this plan and the relevant tests first. Return the commit SHA, changed paths, tests run and results, compatibility implications, remaining risks and any coordinator edits. Flag contract conflicts before changing another worker's files.

## Phase 1 • Reliability

### [x] R1–R3. Establish the baseline and protect restore

**A** — `crates/bearing-core/src/store/recovery.rs` and recovery tests. **B** — `src/settings.rs`, `src/board.rs`, `src/board/{ipc,view,effects}.rs`, `src/main.rs`. **C** — `../.github/workflows/horizons-ci.yml`.

1. Replace the macOS preview test name filters with the complete preview command in the verification section. The reviewed run had 169 workspace tests passing, 5 ignored and 87 preview tests passing. The preview suite overlaps the workspace suite. Of 50 additional preview tests, the old filters missed 23. Track coverage by scenario as tests move.
2. Use temporary profiles and a deterministic test seam between database replacement and UI reload. Test an invalid backup, failed safety copy, failed replacement, successful replacement followed by failed reload, and successful retry. Keep test hooks out of production builds.
3. Serialize restore against in-flight backups, autosaves and IPC writes. Preserve staging validation, safety copy and atomic replacement. Distinguish failure before commit, committed with fresh data, and committed with stale data. Load a coherent snapshot including tasks, boards, period notes and required preferences. Report optional backup-list or Trash display failures separately.
4. Generalize the existing IPC stale state. Once replacement commits, invalidate old undo history, selection, editors, pending callbacks, draft destinations and cached board data. Resolve unsaved drafts before replacement under R4. Guard against old asynchronous results by checking the active profile generation or a session epoch.
5. On reload failure, block edits, quick capture, undo and IPC operations. Show what succeeded and offer **Retry reload** or **Quit**. Retry reads the committed profile only. It must never perform the restore or mutation again. A rejected restore preserves the old workspace and history.
6. Keep successful external edits on the current page where valid. Clear undo only for an effective external commit. Preserve it on rejected, replayed and unchanged requests. Check the listener cannot start queued writes after quit is accepted.

**Gate** — Inject each failure, reopen the profile independently and compare persisted rows, generation, safety copies and visible state. Verify repeated retry cannot duplicate work. Confirm quit remains possible after a failed reload.

### [x] R4. Make draft handling and IPC predictable

**B** — `src/board/drafts.rs`, desktop IPC, settings, navigation, Inbox, Kanban, footer and quit handling. **C** — `crates/bearing-ipc/src/lib.rs`, CLI tests and CLI README.

- Inventory active capture text and pending drafts together. Ignore whitespace-only text. Show a count and a keyboard-accessible list with destination, Resume and Discard. If a destination disappears, allow explicit recovery to Inbox. Preserve the text until the chosen action succeeds.
- Preserve inline drafts on navigation and Escape. Keep native Quick Capture's existing Escape-to-discard behavior. When a save finishes, clear only the submitted draft if its destination and content still match. Test typing the next task during a save, switching columns, deleting a board, undoing deletion and crossing midnight.
- Before restore or quit, let users review drafts, cancel, or explicitly discard them. For restore, stage the discard until replacement commits. A failed restore must leave draft text recoverable. Keep autosaved documents and period notes on their existing flush paths.
- Centralize edit detection. Return the existing `desktop_editing` or `profile_busy` code and exit status 3, with actionable copy. Add optional reason and count only if v1 compatibility tests allow it. Never include draft text or private task data in diagnostics.

| Desktop state | Read or preview | Apply |
|---|---|---|
| Idle or browsing | Allow | Allow |
| Editor or pending draft | Saved state with `desktop_edits_excluded` | Refuse as editing |
| Saving, backup, restore, active drag or pending promised email | Busy | Busy |
| Recovery required | Busy with restart or reload guidance | Same |

**Gate** — Exercise direct CLI and live desktop IPC on temporary profiles. A hidden draft is discoverable, resolvable and no longer blocks writes after resolution. Preserve `outcome_unknown`, original request ID and generation on ambiguous outcomes. Verify identical retries have one effect.

### [x] R5–R6. Align validation and verify the complete workflow

**A** — core domain, `application/document.rs`, `application/planning.rs`, `mutation/validation.rs`. **B** — editor, note, settings and capture adapters. **C** — CLI lifecycle and workflow tests.

- Write paired cases for whitespace, Unicode, tag normalization, dates, time blocks, spans, recurrence, board membership and parent cycles. Share domain checks. Keep client-specific syntax, authorization and wire-size limits separate. Test editing unrelated fields on legacy records.
- Trace document flush, note commit, Trash loading and snapshot enumeration under a slow test fixture. Move measured blocking work off the GPUI thread. Await required saves before navigation, restore or quit. Preserve the one-write guarantee when debounce and explicit flush overlap.
- Verify create → schedule → complete → undo → reopen, including a repeating child and bulk changes. Test two concurrent clients, profile lock contention, IPC disconnect after commit, and restart after restore.

**Phase 1 exit** — Run the full gate below. No silent draft loss, editable stale state, duplicate retry effects or unexplained write refusal. Record any untested native paths.

## Phase 2 • Remove duplication and clarify ownership

### [x] C1. Reduce the store API

**A** — `crates/bearing-core/src/store/{mod,mutations,tests}.rs`. Search the entire repository and examples again after Phase 1. The baseline has only test callers of `commit_for_board` and only a test consumer of `Saved.occurrences`. Move incremental-refresh assertions to the production command path or a private test helper. Assert ordered outcomes for repeated operations on one task before removing the redundant map. Preserve parent progress, generated IDs and full versus incremental refresh semantics.

Keep `Saved.created`, `commit_inner` and the compatibility `store::open` wrapper until their distinct semantics and callers are accounted for. Deprecate or retain public APIs with unresolved external consumers. Record each decision.

### [x] C2–C3. Centralize launch options and retire stale guidance

**B** — `src/main.rs`, `src/board.rs` and a small launch parser. Parse once. Characterize existing precedence, saved startup preferences and profile isolation first. Preserve `--demo`, `--board-demo`, navigation flags, demo-only `--review` and `--find`, and feature-gated rendering behavior. Test conflicting flags and default launch. Never let a demo option silently open Personal.

**C** — `README.md`, `PLAN.md`, `INTERACTIONS.md`, `CALENDAR-INTEGRATION.md`, `prototype.html` and supporting docs. Separate current user instructions from historical proposals. Preserve the CLI README's operation-reference links. Move still-useful design decisions to current docs. Retire the prototype only after checking references, unique assets and packaged outputs. Keep this implementation plan as the execution checklist.

### [x] C4–C5. Simplify tests, naming and build maintenance

- **A and B** each own fixtures within their package. Replace repeated temporary-directory setup with fixtures that clean up on failure. Keep migration, process-lock and regression coverage. Avoid moving tests solely to reduce line counts.
- **B** owns page naming across the desktop. Map Hours → Day, Days → Week, Weeks → Month, Months → Year, Upcoming → Agenda and Calendar → CalendarGrid. Use a separate mechanical commit. Check menu bindings, calendar parent navigation, shortcuts, compact mode, startup flags, drag destinations and displayed labels. Keep persisted and external names stable.
- **C** audits Cargo features, native build scripts, test dependencies and CI triggers. Check platform-specific usages before removing dependencies. Keep pinned GPUI versions and shared path triggers. Retain branch coverage unless maintainers confirm retirement. Document optional local build-cache placement outside synced folders. Avoid automatic cache deletion or machine-specific paths in repository configuration.

**Phase 2 exit** — Full gate, launch matrix and documentation links pass. Record retained compatibility APIs and reasons. Preserve all views, backup formats, public CLI behavior and packaged artifacts. Keep structural moves separate from behavior changes.

## Phase 3 • Establish application boundaries

### [x] A1–A2. Define the workspace contract and capture parity

**A** — `crates/bearing-core/src/{lib,store,application,service,mutation}` and new workspace/error modules. **B** — desktop adapters and parity fixtures. **C** — IPC and CLI adapters and contract tests.

1. Capture equivalent desktop and mutation-service operations on separate temporary profiles. Compare normalized rows, revisions, ordering, parent progress, completion dates, generated occurrences and rollback. Map generated IDs by logical role. Fix the reference date for boundary cases.
2. Introduce a core-owned workspace handle around the existing database and lock. Expose profile opening, existing-only opening, snapshot reads, commands, query and mutation services, backup, restore, profile paths and ID creation. Keep the underlying connection private. Preserve the CLI's missing-profile behavior, lock lifetime and desktop ownership fallback.
3. Define typed boundary errors for validation, storage, conflict, busy, editing, denied and recovery. Preserve error causes internally. Map them to existing v1 codes, exit statuses and GUI actions. Preserve the distinction between a known failure and an uncertain outcome.
4. Migrate IPC request execution, then CLI routing, then desktop startup, board state, recovery, templates, IDs and calendar preference paths. Clean up test-only imports too. Keep calendar selection separate from SQLite backups and inaccessible to demo profiles.
5. The coordinator removes direct `mini-todo-core` and `rusqlite` dependencies from desktop and IPC when imports and fixtures have migrated. Preserve transitive storage dependencies through core. Avoid exposing raw SQL handles via the new API.

### [x] A3. Consolidate effective writes

**A** — `application/{mod,history,document}.rs`, `execution.rs`, `store/mutations.rs` and `mutation/engine.rs`. Preserve the workspace boundary agreed in 3a.

- Trace create, edit, schedule, complete, undo, bulk, document autosave and period-note writes. Reuse existing transaction-local validation and ordered outcomes. Share result application and revision rules where behavior matches.
- Preserve per-operation visibility inside batches, atomic rollback, receipt replay, preview staleness, authorization, generated occurrence tracking and undo grouping. Keep the optimized document save path when it satisfies those invariants.
- Use incremental refresh for known changes and full reads for structural changes or replacement. Compare each incremental result with a fresh snapshot. Keep local undo history session-owned and retry receipts durable.

### [x] A4. Share planning rules and strengthen types

**A** owns core logic in 3c. **B** adopts it in 3d. Reuse existing agenda helpers and `PlanningSnapshot` for matching semantics. Share date, progress, placement and relationship logic while retaining GUI presentation and external policy filtering. Cover archived boards, hidden parents, note permissions, overdue work, multi-day ranges and deadlines. Test actual differences in GUI Agenda and CLI range queries explicitly.

Reuse `TaskId`, `ProjectId` and `ColumnId` where suitable. Column zero is valid. Replace ambiguous assignment tuples at touched boundaries with named types. Validate schedule constructors, preserve recurrence anchors and keep deadlines independent. Require round-trip tests before changing any internal representation. Avoid a wholesale schedule rewrite.

### [x] A5. Reduce desktop state coupling

**B** — `src/board.rs`, `src/board/`, editors, navigation and platform adapters. Extract one cohesive state group per commit, starting with operation/recovery state and draft management from Phase 1. Follow with navigation, selection, editor and calendar state where ownership becomes clearer. Preserve legitimate simultaneous inspector, document and picker states. Retain the GPUI entity and focus lifecycle.

Isolate EventKit, Quick Capture, menus and email drops behind small platform modules. Keep native callbacks on the required threads, release observers on shutdown, reject stale calendar results after zone or profile changes and use sample providers for tests. Keep unsupported platforms functional. Coordinate native source-path changes with `build.rs` and packaging.

### [x] A6. Enforce boundaries and verify release behavior

**C** — CI and CLI integration tests. Coordinator owns manifest changes. Check direct normal dependencies using Cargo metadata or depth-one trees. Check the entire core and CLI dependency trees for GPUI. Exercise both desktop-owned and directly opened profiles. Verify v1 fixtures, release CLI, default and EventKit-disabled macOS builds, Windows menu tests and existing Linux packaging checks.

**Phase 3 exit** — Core owns persistence and shared planning rules. Desktop and IPC have no direct storage dependency. Existing profile fixtures migrate and reopen. Database, CLI and GUI parity tests pass. Record platform results and any deferred work in the handoff.

## Phase 3.5 • Simplify tests

### [x] Inventory and ownership

Baseline `aae748b` has 257 Rust test declarations across all configurations plus two core documentation examples. These are source counts. The same test can run under several configurations. Keep each scenario at the layer that can detect its failure. Retain cross-layer tests where dispatch, state refresh, serialization or ownership could change the outcome.

| Owner | Baseline | Coverage to retain |
|---|---:|---|
| Core unit | 71 | Domain dates and ordering, application history and document saves, mutation validation and policy, parsing and search, SQLite transactions, migration, recovery and workspace ownership |
| Core integration | 50 | Public service queries and permissions, revision and approval contracts, receipts, undo, concurrent access and cross-process locking |
| Desktop | 106 | Board state, focus and navigation, layout, editor and draft interactions, calendar rendering and providers, menu dispatch, imports, recovery and live refresh |
| CLI | 23 | Dependency boundaries, v1 arguments, JSON and exit status, privacy, profile lifecycle, retries, direct and IPC workflows |
| IPC | 7 | Refusal codes, framing, malformed requests, listener ownership, shutdown and platform-specific socket protections |

Four ignored cases are manual timing probes for snapshot reads, refresh, mutations and CLI workflows. The fifth is the child process for the profile-lock tests. Keep it out of the normal test runner. Its parent tests exercise normal and abrupt exit.

### [x] Consolidate overlapping scenarios and simplify fixtures

| Consolidated checks | Surviving coverage |
|---|---|
| Last service retains the lock | `workspace/tests.rs` verifies the live query, busy errors at both APIs and reopening after drop. Process exit tests remain separate. |
| Stale approval | `tests/preview.rs` checks both the in-memory plan and serialized token against actor, clock, offset and workspace changes. |
| Inbox details and placement | `store/tests.rs` reopens and schedules a child, checking its title, notes, tags and parent. |
| Failed batch after an insert | `tests/command_validation.rs` checks rollback of new rows and edits. |
| CLI middle-operation failure | `tests/workflow.rs` checks preview and apply on direct and IPC routes, including exit status, error index, row count and unchanged revision. |
| Editor tags | `details/tests.rs` checks all four inputs for normalization, display and round trip. |
| Agenda overlap | Desktop exercises actual grouping of deadlines and ongoing spans. Core `tests/service_agenda.rs` checks range inclusion. |

The contention and undo suites share a fixed clock and mutation fixture. Desktop completion uses a fixed leap day. Windows menu tests share window setup while retaining separate temporary profiles. The desktop IPC test reuses one request through refusal, resolution and replay.

### [x] Verify CI coverage and timings

CI runs core, CLI and IPC independently of the desktop. The subsequent workspace command excludes those three packages and includes any future members. The coordinator still runs the full unfiltered workspace test locally. Keep both complete macOS preview suites. Enabling Windows menus changes the title bar, event dispatch and available layout space in shared scenarios. Test-name filters previously missed 23 preview tests.

## Phase 4 • Performance at realistic scale

**Outcome** — Keep everyday work responsive as profiles grow. Start from the integrated Phase 3 revision. The source paths below identify the reviewed implementation. Remap them to their new owners before assigning work.

See [measurements, reproduction steps and remaining checks](performance.md). The local demo measures GPUI frame callbacks. Presentation timing and allocation attribution remain open.

### [ ] P1. Establish reproducible measurements and budgets

**A** owns core fixtures and `crates/bearing-core/tests/performance.rs`. **B** owns desktop instrumentation and repeatable GPUI journeys. **C** owns the CLI/IPC runner, environment manifest and `docs/performance.md`.

1. Run the existing ignored release benchmark first. It times one operation per case on a synthetic migration fixture. Keep that diagnostic separate from steady-state timings on already migrated profiles.
2. Generate deterministic disposable profiles at 100, 1,000 and 10,000 tasks. Use the existing 4 KiB note workload plus a mixed planner fixture with boards, linked children, deadlines, completed and archived work, recurring tasks and spans crossing a month boundary. Include a dense single day, long Markdown document and empty profile. Pin the seed, date and timezone. Restore the same starting data between mutation runs.
3. Record commit, hardware, OS, display refresh, Rust version, build flags, fixture, sample count, cold or warm state and exact commands. Time release builds without compilation. Separate first launch, migration and daily backup from ordinary reopen. Use test-only probes for frame and allocation counts. Exclude real task contents from traces.
4. For routine interactions collect at least 30 samples per case after warm-up, reporting median and p95. For scrolling record frame times and missed frames over an identical 15-second path. For expensive operations use at least five independent runs and report median and range. Alternate baseline and candidate on the same machine. Record peak memory and retained memory after five open/edit/close cycles.

```sh
cargo test --locked --release -p bearing-core --test performance -- --ignored --nocapture
```

| Journey | Metric and checkpoint | Initial target for the reference machine |
|---|---|---|
| Open a migrated profile | Process start to first usable board, backup state recorded | Median within 2 s at 10,000 tasks |
| Switch workload | Inbox → Today focus → Calendar → board, input to visible result | p95 within 150 ms |
| Type and search | Input echo and time to results, measured separately | p95 within 50 ms and 200 ms respectively |
| Scroll, resize and drag | Presented frame intervals during interaction | At least 95% within two display refresh intervals |
| CLI and IPC | Status, one task, first page, preview, apply and receipt replay | Report launch, core and round-trip costs separately |
| Recovery and memory | Backup, restore, undo, repeated editor cycles | No missing rows, stuck UI or sustained growth in retained editor state |

These targets are proposals. Establish actual results in wave 4a. In wave 4a the coordinator records the reference device, baseline variability and agreed thresholds before optimization. Flag a repeatable regression above 10% and outside baseline noise for investigation. Use deterministic work-count assertions in routine CI and reserve timing gates for a stable runner. The earlier debug CLI sample is exploratory only.

### [x] P2. Reduce unnecessary database reads

**A** — core service, store queries, command results and tests. **C** measures direct and live IPC routes with isolated profiles.

- Profile `service/versioned.rs`, `service/mod.rs`, `store/queries.rs` and `mutation/engine.rs`. At the reviewed baseline, even one versioned task loads all visible candidates. Count rows decoded, note bytes loaded and SQL statements for get, list, search and a 100-operation batch.
- Optimize the largest measured cost first. For one task, fetch only the relationships and board data needed for visibility, progress and the response. Keep data, generation and revision in one transaction. Avoid fetching notes when excluded. Preserve stable order, totals and pagination after policy filtering.
- Compare optimized results with the Phase 3 reference query across archived and deleted boards, hidden parents, denied notes, duplicate titles, stale revisions and replay. Retain full snapshots for multi-query consistency. Propose schema changes separately only if measurements justify them.
- Measure refresh after external writes. Use existing change information only where complete. Preserve a full reload for replacement, ambiguous changes and recovery. Never trade away durable receipts, backups or transactional checks.

### [x] P3. Reduce rendering work and retained memory

**B** — desktop views, search, editor and calendar tests. **A** owns shared indexes and their parity tests if needed. Agree on the lookup interface before wave 4b.

- Profile `src/kanban.rs` child previews, `src/calendar/compact.rs` per-cell scans, `src/actions/search.rs` parent lookups and long Inbox or Completed lists. Count scans, Markdown parses and constructed rows per frame. Target the most expensive confirmed paths.
- Reuse ID, children and board-column lookups. Derive visible-period summaries once per relevant update. Cover deadline-only, ongoing and boundary-crossing tasks without expanding long spans into unbounded per-day entries.
- Verify invalidation after edit, undo, reorder, completion, recurring occurrence, CLI refresh, restore, day rollover and timezone change. Compare displayed counts and row order against uncached results.
- If long lists dominate, render only visible rows with overscan. Verify variable-height titles, scroll anchors, keyboard ranges, drag targets and restored focus. Preserve undo semantics and drafts. Investigate retained references before considering history limits.

### [ ] P4. Verify the integrated result

**C** publishes before/after measurements, raw result locations, trade-offs and reproduction steps in `docs/performance.md`. **A** runs data and policy parity tests. **B** repeats native interaction traces. The coordinator retains changes with measured benefit or demonstrated bounds on work and drops speculative complexity.

**Phase 4 exit** — Full integration gate passes. Every agreed budget has a recorded result. Document exceptions with evidence, user impact, owner and follow-up before sign-off. Re-run the affected measurements after any Phase 5 change to rendering or navigation.

## Phase 5 • UX refinement and accessibility

**Outcome** — Users can capture, schedule, review and recover work in wide and compact windows without losing context. Preserve the recognizable Horizons board, five planning lanes, existing shortcuts and available views.

### [ ] U1. Audit end-to-end journeys before changing layouts

**B** records baseline screenshots and interaction steps with synthetic data. **C** maintains `docs/ux-review.md` with observations, keyboard paths, expected results and before/after evidence. **A** provides deterministic edge-case data and verifies planning semantics.

| Journey | Success condition |
|---|---|
| Capture → plan | Add an Inbox task, schedule it for today, add a separate deadline and find the same task in the relevant views |
| Review → focus | From an overdue item, reschedule or complete it and explain the resulting Today and Agenda counts |
| Plan across scales | Select a date, move between calendar grid, Week and monthly planning, then return to the same date |
| Edit → resume | Edit a long note, open scheduling, cancel, return and verify text, caret, focus and scroll position |
| Board → child | Add a child, move it, complete it and undo while preserving parent progress and board assignment |
| Recover | Find a hidden draft, resolve a blocked CLI write, reopen Trash and recover after an injected reload failure |

Record clicks or keystrokes, completion, mistaken destinations, hidden actions and lost context. Mark observations from automated walkthroughs separately from feedback by real users. Prioritize lost work, inaccessible controls and blocked workflows ahead of cosmetic inconsistencies.

### [ ] U2. Clarify navigation and calendar intent

**B** owns navigation, shared controls and page headers. **C** owns shortcut and help text after the coordinator assigns exact files. Keep changes to shared native menus with one worker.

- Preserve Inbox, Today focus, Horizons and Calendar as primary destinations. Keep boards, Completed and Settings discoverable in both sidebar and compact navigation. Keep the current startup choice and sidebar disclosure preference.
- Make the calendar grid and monthly planning view distinguishable. Trial **Month grid** for navigating dates and **Month plan** for organizing weekly goals. Keep Calendar as the parent destination. Test whether users can choose the right view before adopting new labels. Retain current labels if evidence is inconclusive.
- Keep Today focus for priorities and overdue work, Day for timed availability, and Agenda for future work. Show selected date, current scale and an unambiguous route back to today. Explain when a deadline keeps a rescheduled task in review.
- Preserve Cmd/Ctrl+1–5, Go to Today, search, Quick Capture and command-line aliases. Verify native menu checkmarks, compact switcher, shortcuts overlay and README agree. Avoid changing stored names or external flags for a label change.

### [ ] U3. Make editing and recovery consistent

**B** owns editor, capture, scheduling, recovery and empty-state views. **A** verifies calculations and fixtures. **C** owns external journey checks and help copy.

- Label placement and deadline separately. Preview consequences of moving a timed or repeating task to a broader period. Ensure users can cancel before losing schedule details. Preserve independent child dates and multi-day offsets.
- Align the behavior of Save, Apply, Done, Back and Escape with what is actually persisted. Distinguish autosaved notes from unsubmitted task drafts. Return focus to the trigger or nearest surviving row after dismissal.
- Keep draft counts and recovery actions reachable at minimum size. Give each failure a next action and preserve input on retry. Provide useful empty states for an empty Inbox, no search matches, no calendar selection, a filtered board and no upcoming work.
- Expose important actions through keyboard and pointer. Provide a keyboard alternative to drag-based rescheduling. Make focus, completion, selection, urgency and today distinguishable without color alone. Check readable names and roles in the native accessibility tree. Record any framework limitations and a tested fallback.

### [ ] U4. Verify layouts, input methods and platform behavior

Use logical pixels. At the reviewed baseline the minimum is 480 × 440, the narrow preview is 560 × 680 and the initial wide window is 1180 × 680. Confirm the current thresholds after Phase 3. Exercise one pixel below, at and above each active breakpoint.

| Surface | Required cases |
|---|---|
| Minimum and compact | Six-week month, long labels, large draft count, editor footer, open picker, error banner |
| Day and calendar grid | Content widths around 720 and 900, overlapping events, untimed overflow, month boundary |
| Horizons and sidebar | Window widths around 1180, sidebar hidden and visible, horizontal scrolling, lane focus after resize |
| Wide and high-density | 1440 × 900, light and dark appearance, scaled text, mixed-language titles and long Markdown |
| Input and accessibility | Keyboard-only journeys, pointer, trackpad, visible focus, screen-reader smoke checks on supported native platforms |

**Phase 5 exit** — Each U1 journey works with the supported inputs. No unreachable primary action, clipped confirmation, lost draft, focus trap or unexplained schedule change. Compare before/after steps and screenshots. Add regression tests for each fixed interaction, rerun Phase 4 measurements for touched paths and complete the full gate. Record remaining native checks separately. Leave any feature removal or larger redesign as an explicit product decision.

## Verification and integration gates

Run from `horizons/`. Workers run focused tests after each change. The coordinator runs the full gate after each phase on the integrated revision. Use disposable profiles outside personal data directories. Run subprocess mutation tests in debug mode only. The release CLI ignores BEARING_CLI_TEST_ROOT. Never use a real profile for restore, fault injection or CLI writes. Keep personal calendars disconnected.

```sh
cargo fmt -p bearing -p bearing-core -p bearing-cli -p bearing-ipc --check
cargo test --locked -p bearing-core
cargo test --locked -p bearing-cli -p bearing-ipc
cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --locked --release -p bearing-cli
cargo tree --locked -p bearing-core -e normal
cargo tree --locked -p bearing-cli -e normal
cargo tree --locked -p bearing -p bearing-ipc -e normal --depth 1
```

Additional macOS checks, with no test-name filters:

```sh
cargo test --locked -p bearing --features preview
cargo test --locked -p bearing --features windows-preview
cargo check --locked -p bearing --no-default-features
./bundle-macos.sh --release
codesign --verify --strict target/release/Bearing.app
```

For native smoke testing, launch the debug demo with an isolated temporary home on macOS. Quit the demo before removing the fixture. Verify the profile location before editing.

```sh
./bundle-macos.sh
demo_home="$(mktemp -d)" || exit 1
HOME="$demo_home" target/debug/Bearing.app/Contents/MacOS/Bearing --demo
```

Check wide and compact layouts, keyboard navigation, inline creation, Markdown autosave, calendar dragging, repeated-task completion, undo, draft recovery and restart. Run native Windows and Linux checks through the existing CI matrix. A preview on macOS does not establish native Windows results.

**Coordinator sign-off** — Record integrated SHA, passed/failed/ignored counts, platform, fixture and exact reproduction for failures. Inspect the diff for unrelated files, changed public contracts and accidental profile data. If a gate fails, isolate the offending commit and fix or revert that change before dependent work begins. Never reset a shared worktree or replace user data to roll back code.

| Milestone | Integrated SHA | Automated checks | Native checks | Remaining issues |
|---|---|---|---|---|
| Phase 1 | `1cdca7c` | Workspace 179 passed, 5 ignored. Preview 93 passed. Windows preview 97 passed. No failures. | macOS 27.3 arm64, debug demo, release signing | [CI passed](https://github.com/woodwm/mini-todo/actions/runs/50620906165) on Windows, macOS and Ubuntu, including Ubuntu 26.04 package launches. |
| Phase 2 | `a2d9f9b` | Workspace 183 passed, 5 ignored. Preview 98 passed. Windows preview 102 passed. No failures. | macOS 27.3 arm64, four demo render comparisons and release signing | [CI passed](https://github.com/woodwm/mini-todo/actions/runs/50622067352) on Windows, macOS and Ubuntu, including Ubuntu 26.04 package launches. |
| Phase 3 | `499da27` | Workspace 192 passed, 5 ignored. Preview 102 passed. Windows preview 106 passed. No failures. | macOS 27.3 arm64, isolated demo, release signing | [CI passed](https://github.com/woodwm/mini-todo/actions/runs/50624469939) on Windows, macOS and Ubuntu, including Ubuntu 26.04 package launches. |
| Phase 3.5 | `ff99b2c` | Workspace 186 passed, 5 ignored. Preview 101 passed. Windows preview 105 passed. | macOS 27.3 arm64, isolated demo and release signing | Updated CI pending push. |
| Phase 4 | Working changes on `c69df5c` | Workspace 191 passed, 8 ignored. Preview 105 passed, 1 ignored. Windows preview 109 passed, 1 ignored. | macOS 27.3 arm64, isolated Demo launch, navigation, search, resize and scroll | Native Windows and Linux, compositor timings and allocation profiling pending. |
| Phase 5 | Pending | Pending | Pending | |


### Phase 1 verification record

The workspace total excludes the nested run of the profile-lock helper. Four manual benchmarks and the helper were ignored in the top-level run. The two preview suites overlap the workspace and each other. Formatting, focused core and CLI/IPC tests, Clippy with warnings denied, dependency trees, release CLI, EventKit-disabled check, macOS bundles and strict signature verification passed. Cargo reported a future compatibility warning for `block 0.1.6`.

- Reproduced the committed restore failure at `160644c` with `cargo test --locked -p bearing --features preview failed_reload_after_restore_blocks_stale_edits`. The old view remained editable after replacement. The integrated test uses a disposable database and verifies failed and successful retries, preserved safety copies and stable generation.
- Exercised a hidden draft against a live desktop listener and repeated the same request after resolution. The write produced one task. CLI subprocess tests used isolated debug profiles.
- Held a disposable database connection for 120 ms. Synchronous document, note, Trash and snapshot calls took 122–126 ms. With background work, dispatch returned in under 1 ms in the same local probe. This measures dispatch only. The regression test `flush_and_tools_return_while_the_profile_is_locked` uses a synchronization channel to verify the UI returns before unlocking.
- Launched the native debug demo with an isolated home and checked its Demo database path before editing. Checked the wide layout, keyboard navigation, draft recovery, inline capture, undo, restart and Markdown autosave. Compact layout, calendar dragging and repeated-task completion were covered by automated tests only. Personal calendars stayed disconnected.

### Phase 2 verification record

- The full local gate above passed. The focused core, CLI and IPC suites passed 141 top-level tests. Counts exclude the nested lock helper. The five ignored workspace cases are unchanged from Phase 1. The CLI and core normal dependency trees remain free of GPUI. The release app passed strict signature verification and retained the EventKit framework and calendar usage description.
- The unpublished core package had no repository consumers of `commit_for_board` or `Saved.occurrences` outside tests. Removed both after checking repeated operations against ordered outcomes. Kept `Saved.created` for generated IDs on creation and standalone recurring completion, `commit_inner` for the transactional path and incremental tests, and `store::open` for existing callers expecting string errors. The CLI and IPC formats, schema and migration history did not change.
- Checked saved launch preferences, flag precedence, demo isolation, menu labels, parent navigation and feature gating. On macOS, rendered `--demo --calendar`, `--demo --calendar --days --narrow`, `--board-demo --demo --settings` and `--demo --find --review --inbox --narrow` with `--preview` in separate temporary homes. All four PNGs matched byte for byte before and after the page rename. Only the expected demo profiles were created. Compact interactions and drag destinations were tested in the GPUI harness.
- Checked 19 local links including the CLI operation reference. The historical proposals and unique prototype logo live in `docs/history/`. The browser mock-up had no packaging or runtime consumers.
- Scoped temporary directories replaced 22 manual core fixtures and three desktop fixtures. Kept macOS runtime `tempfile` for calendar preferences and promised email drops. Desktop tests now depend on it across platforms. Core owns the SQLite backup feature. The pinned GPUI versions, native source inputs, branch coverage and shared path triggers remain intact.

### Phase 3 verification record

- The local gate passed, including 148 focused core, CLI and IPC tests. Counts exclude the nested lock helper. The release CLI built. The default app passed strict signature verification with EventKit and its calendar usage description. The desktop also linked with default features disabled.
- Desktop, IPC and CLI use `Workspace`. Older core entry points remain available for compatibility. In-process IPC dispatch now borrows a workspace. The wire protocol, CLI v1 JSON, schema and profile locations are unchanged. Cargo metadata checks direct storage dependencies and CI checks the full core and CLI trees for GPUI.
- Compared independent profiles across leap day, recurring completion and rollback. Compared direct and desktop-owned CLI writes, revisions and retry receipts. Checked incremental results against fresh reads. An autosave that finds the requested values already stored leaves undo history alone.
- Desktop Agenda groups open tasks by the first upcoming date. CLI range queries also match ongoing spans and later deadlines. Tests exercise these differences and distinguish column zero from an omitted column. The domain command representation remains unchanged.
- Separate operation, draft and editor state preserves inspector and document coexistence. Selection already had its own state. Navigation and GPUI focus stay on the board. Quick Capture releases the native hotkey on quit. Profile replacement drops pending calendar reads without changing saved selections.
- Repeated the four Phase 2 renders in temporary homes and compared them with the pre-migration images. Both compact renders matched byte for byte. Differences in the wide renders were confined to one calendar cell and one card border and matched their hover colors. Launched the signed debug demo at both widths and checked CLI status during ownership and after quit. The first run timed out running the Swift quit helper. A precompiled AppKit helper quit each demo by PID and both runs passed. Keyboard, editor, drag, repeated completion, undo and draft recovery used automated tests. Calendar tests used sample data. Live EventKit access, global shortcut conflicts and native mail drops remain manual checks.

### Phase 3.5 verification record

- The cleanup reduced 257 Rust test declarations to 251 and removed 182 net lines of test code. The five ignored cases and two documentation examples are unchanged. No runtime code changed.
- On the original revision, `cargo test --workspace --locked --no-fail-fast` intermittently failed at `crates/bearing-cli/tests/workflow.rs:236` with `WorkspaceError::Busy`. The desktop parity fixture opened a profile immediately after releasing its first handle. It now keeps the first handle. Twelve consecutive runs of `cargo test --locked -p bearing-cli --test workflow` passed without retries inside the tests.
- On macOS the isolated suites passed 115 core and 28 CLI/IPC tests. The remaining workspace command passed 43. Their combined test names, multiplicities and ignored cases matched the full workspace run. Counting the two previews, CI runs 392 enabled test cases instead of 548, a 28.5% reduction in executions. Counts exclude the nested lock helper.
- With the cache warm on `aae748b`, the full workspace step took 28.4 seconds locally versus 2.2 seconds excluding already tested packages. This comparison uses the same source revision and excludes compilation warm-up. Hosted end-to-end savings require a new CI run.
- Formatting, Clippy, dependency checks, release CLI, strict app signature verification and the EventKit-disabled build passed. Both demo widths passed the isolated live CLI, quit and reopen check.

### Phase 4 verification record

- The [performance report](performance.md) separates the v8 migration benchmark from migrated fixtures, debug subprocess timings and native macOS traces. The [raw samples](performance-samples.csv) contain only aggregate case names and elapsed times.
- Focused core tests passed 118 cases and CLI/IPC passed 28. Workspace counts exclude the nested profile-lock helper. The three additional ignored workspace cases measure steady reads, first open and daily backup, and process routes. Each preview adds an ignored long-list draw probe. All four new probes ran separately.
- Compared task detail with the full snapshot under both note and archive policies. Counted transaction statements, decoded tasks and note bytes. Confirmed ordered outcomes and conflict checks for undo without a discarded service snapshot. The desktop still reloads after an effective external change.
- Formatting, Clippy with warnings denied, dependency checks, the EventKit-disabled check, release CLI, debug and release app bundles and strict signature verification passed. The existing Cargo future compatibility warning for `block 0.1.6` remains. The debug Demo passed live CLI status, clean quit and direct reopen on Inbox and Calendar with a temporary home.
- Verified variable-height rows, keyboard range selection, scroll anchoring after removal and resize, cross-board child order, month-boundary dots, recurring completion and undo. Five edit cycles released all tested note inputs. The native demo used synthetic data with personal calendars disconnected. Keep final sign-off open for the remaining checks in the report.
