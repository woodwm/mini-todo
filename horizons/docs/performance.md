# Horizons performance at 10,000 tasks

The largest desktop cost was constructing offscreen rows. Inbox and Completed now use GPUI's variable-height list with 160 logical pixels of overscan. Task details read the target, its immediate family and their boards in the revision transaction. Lists, search and the desktop refresh after a changed IPC response still use a coherent full snapshot.

## Reference and method

- Apple M1, 16 GiB, macOS 27.3 arm64, external display at 2560 × 1440 logical and 60 Hz. Rust 1.100.1. Default Cargo release settings for core and native preview. CLI process tests and headless draws require debug test builds. Compilation excluded.
- Started at `4c58cb7`. The GUI baseline included the concurrent row alignment commit `c69df5c`. Core and CLI sources were identical across those two revisions. Candidate measurements use Phase 4 working changes on `c69df5c`.
- [Raw samples](performance-samples.csv) are sorted microseconds per case. One warm-up then 30 samples for routine calls. Median is the middle pair's mean, p95 the 29th value. Expensive cases use five independent runs with median and range. Compare like builds only. Investigate repeatable changes over 10% outside baseline variation. Keep timing thresholds off shared CI.
- No random seed is needed. The migrated fixtures use sequential IDs, duplicate titles, UTC and 2028-02-29. The mixed planner has archived and deleted boards, cross-board children, deadlines, completed work, recurrence, a dense leap day, spans into March and a long Markdown note. The second workload uses 4 KiB per note. Each covers 0, 100, 1,000 and 10,000 tasks. Native Demo uses the host day in UTC, 10,000 total tasks including built-in examples, 100 board cards, alternating parent links and 4 KiB notes on added rows. The initial demo launch creates the daily backup before seeding. Timed launches reuse that backup.
- The original migration diagnostic runs once per fresh profile at each scale. The paired runs alternate old and new binaries five times. Routine read and process comparisons are separate runs. The initial desktop baseline overlapped builds and was paused during other measurements. Its raw tail includes those pauses. Use its order of magnitude and the work bounds below, not its p95, for comparison.

## Native macOS demo

Times in milliseconds. Launch measures process creation through the second GPUI frame callback. The other intervals start when the probe updates the view or field and end at the next frame callback. These include event-loop scheduling. They cannot establish when the display presented the pixels.

| Checkpoint | Median | p95 or range | Proposed budget |
|---|---:|---:|---|
| Migrated Inbox launch | 675 | 620–724 | Median ≤ 2,000 |
| Inbox | 16.67 | 16.70 | p95 ≤ 150 |
| Today | 16.67 | 16.71 | p95 ≤ 150 |
| Calendar | 16.65 | 18.54 | p95 ≤ 150 |
| Board | 19.53 | 21.35 | p95 ≤ 150 |
| Capture field echo | 16.67 | 16.70 | p95 ≤ 50 |
| Search results | 16.66 | 17.52 | p95 ≤ 200 |
| Narrow / wide resize request | 4.05 / 4.25 | 4.38 / 5.19 | Presentation pending |
| Scroll 300 rows down and back in 15 seconds | 16.66 | 17.32 | 898 of 898 callbacks within 33.33 ms |

The repeat run used a copy of the same preview binary under a temporary path. Its five launch times were 692, 14,823, 828, 853 and 806 ms in order. The median stayed under the proposed two-second target. One launch was much slower and the trace cannot localize the delay before the second callback. All 901 scroll intervals were below 33.33 ms. The raw file labels these samples and the follow-up reads as `repeat`.

The preview runner peaked at 162.5 MiB resident according to macOS time. The editor regression checks five open, edit, save and close cycles. Every weak note-input handle expired and every changed title persisted. The live editor parsed Markdown once per cycle. The isolated debug process held 45,792, 46,032, 46,096, 46,096 and 46,112 KiB RSS after successive closes. The 320 KiB increase includes framework caches. This checks ownership independently of allocator behavior. The maximum resident set for the headless list probe was 111.9 MiB.

### Rendering work

| Forced debug draw | Before median (ms) | After median / p95 (ms) |
|---|---:|---:|
| Inbox, 1,000 | 1,248 | 7.79 / 8.12 |
| Completed, 1,000 | 517 | 5.07 / 5.35 |
| Inbox, 10,000 | 11,265 | 9.19 / 10.41 |
| Completed, 10,000 | 5,272 | 6.40 / 8.61 |

An offscreen row 100 remains unmeasured until keyboard navigation reveals it. The test checks title wrapping, range selection, resize, an earlier row disappearing and changing pages. At all three scales the draw probe constructed at most 10 Inbox rows and 13 Completed rows including headers. The visible list still derives order from the current items. The selection retains IDs and layout, never cloned notes. Header rows remain inside the scroll area.

Kanban now groups columns and the first two children per parent in one pass, including cross-board children. Compact calendar dots scan tasks once with spans clipped to the visible 28–42 days. Deadline-only items remain absent from placement dots. Search resolves parents for at most 100 displayed results in one additional pass. These structures are rebuilt each render, so they need no persistent invalidation protocol. Tests compare columns, child order and dots with the former scans. No history limits or draft changes.

## Core and process measurements

Warm release calls in milliseconds, median / p95.

| Case | Before | After |
|---|---:|---:|
| 4 KiB reopen | 4.887 / 6.275 | 5.542 / 6.580 |
| 4 KiB versioned task | 8.984 / 9.510 | 0.056 / 0.079 |
| 4 KiB versioned task with notes | 22.053 / 24.455 | 0.061 / 0.075 |
| 4 KiB first page | 9.289 / 9.718 | 9.117 / 9.503 |
| 4 KiB title search | 9.662 / 10.190 | 9.438 / 9.756 |
| Planner reopen | 4.706 / 5.130 | 4.534 / 5.262 |
| Planner versioned task | 11.312 / 11.514 | 0.087 / 0.111 |
| Planner versioned task with notes | 11.457 / 11.805 | 0.087 / 0.090 |
| Planner first page | 11.735 / 12.203 | 11.168 / 24.215 |
| Planner title search | 11.894 / 12.282 | 11.867 / 12.002 |

Fresh-profile migration diagnostic in milliseconds, median [range]. All operations within one run use the same disposable profile in the order shown.

| Case | Before | After |
|---|---:|---:|
| Open + v8 migration | 7.110 [7.010–7.970] | 7.810 [7.710–8.190] |
| Single create | 27.090 [25.250–28.490] | 10.020 [9.390–10.200] |
| Receipt replay | 8.800 [8.320–8.920] | 8.160 [8.130–8.960] |
| Versioned task | 8.680 [8.460–9.350] | 0.160 [0.130–0.220] |
| Single update | 27.630 [25.970–29.010] | 9.370 [9.190–10.200] |
| 100 creates | 41.640 [41.100–46.050] | 26.520 [26.440–27.650] |
| Preview 100 schedules | 74.850 [72.770–80.160] | 67.280 [66.640–77.860] |
| Apply 100 schedules | 49.000 [46.590–49.760] | 33.060 [32.480–33.650] |
| Undo 100 schedules | 42.940 [41.590–43.440] | 17.840 [17.740–19.970] |
| Snapshot | 164.310 [149.400–178.980] | 157.670 [151.440–191.850] |
| Restore | 515.890 [506.470–626.360] | 505.470 [500.550–551.170] |

Separately, opening a new empty database took 29.206 [28.643–32.835] ms. Creating a daily backup took 159.578 [142.298–206.239] ms. Checking again that day took 0.081 [0.079–0.113] ms. The recovery fixture verified the row count and one daily backup.

A preliminary run showed undo of 100 schedules taking 50.39 ms versus 44.97 ms. The service discarded a full refreshed snapshot after writing the inverse. It now uses the ordered write outcomes directly. Generation, actor, revision and receipt checks still run in the same transaction. Desktop commands retain their refresh.

The full snapshot remains the reference for policy parity, stable order and pagination. A single-task lookup no longer loads unrelated notes. Details writes fetch old bodies only for named existing edit targets. New and recurring rows still come from transaction-local refresh. Preview compares bodies when details edits or completion might affect notes. No schema, receipt, generation, IPC or CLI format changed.

The deterministic SQL test uses a migrated 1,000-task profile. SQLite reports completed top-level statements including transaction boundaries. The batch and edit counts cover the mutation engine inside a rolled-back transaction, excluding receipt handling. Task counts refer to Rust item decodes.

| Case | Statements | Task rows | Note bytes |
|---|---:|---:|---:|
| Versioned get, unlinked | 7 | 1 | 0 |
| Same with notes | 7 | 1 | 4,096 |
| List or title search | 8 | 1,000 | 0 |
| 100 creates | 708 | 1,100 | 0 |
| Title edit | 16 | 1,001 | 8,192 |
| Title inverse and rollback | 4 | 0 | 0 |

### Isolated CLI processes

Each process includes startup, profile ownership or socket routing, response encoding and test-side JSON decoding. IPC uses a real listener backed by a workspace. It includes a full snapshot on an effective write. GPUI dispatch and drawing are excluded. Status gives a baseline for process overhead. The read-only release core measurements above isolate query time.

| Debug command | Direct before → after median (ms) | Live IPC before → after median (ms) | Direct / IPC after p95 (ms) |
|---|---:|---:|---:|
| Status | 18.09 → 16.86 | 25.20 → 25.18 | 19.84 / 25.40 |
| Task get | 52.25 → 16.77 | 62.06 → 25.40 | 19.48 / 45.10 |
| First page | 53.19 → 54.89 | 62.25 → 62.49 | 73.61 / 79.59 |

| One create, five fresh profiles per route | Direct median [range] (ms) | IPC median [range] (ms) |
|---|---:|---:|
| Preview | 161 [145–166] | 144 [142–163] |
| Guarded apply | 287 [251–477] | 312 [291–339] |
| Receipt replay | 50 [49–53] | 58 [54–58] |

Repeat checks showed substantial p95 variability. The direct and IPC first-page p95 values fell to 55.29 and 63.13 ms, while IPC get rose to 76.38 ms with a 25.53 ms median. In a second core run the planner first-page p95 fell from 24.22 to 14.66 ms. Median reopen for 4 KiB rows fell from 5.54 to 5.29 ms. Reopen still runs the full revision validation. No timing assertions were added.

A changed IPC response spent 46 ms [43–71] refreshing the desktop snapshot. Replay returned the same change set. The wire response lacks a complete set of changed rows for all operations, so full refresh remains appropriate.

## Reproduction

Run from `horizons/` on an idle Mac. Use the same harnesses on the baseline for comparisons. Capture stderr as well as stdout. Never run the process mutation harness with a release CLI.

```sh
export TZ=UTC
cargo test --locked --release -p horizons-core --test performance -- --ignored --nocapture
cargo test --locked --release -p horizons-core --test scale -- --ignored --nocapture --test-threads=1
cargo test --locked -p horizons-core --lib read_work_is_bounded -- --nocapture
cargo test --locked -p horizons-cli --test workflow measure_routes -- --ignored --nocapture
HORIZONS_TRACE=memory cargo test --locked -p horizons --features preview closing_five_documents -- --nocapture
cargo test --locked -p horizons --features preview measure_list_draws -- --ignored --nocapture
cargo build --locked --release -p horizons --features preview
/usr/bin/time -l python3 scripts/trace-macos.py
```

## Remaining verification

- Desktop owner — instrument process startup, database open and first frame separately to investigate the isolated 14.82 s wait. A fast median can hide a long launch for an individual user.
- Desktop owner — collect compositor presentation times during scroll, drag and resize. The target is 95% within two refresh intervals. Resize callbacks can fire before the new size is visible. Drag behavior is covered in the GPUI suite. Frame pacing under a physical drag is unverified.
- Desktop owner — use an allocation profiler to attribute retained bytes to the editor across longer sessions. RSS and weak inputs alone cannot exclude other retained state. Repeat native traces after navigation or rendering changes.
- Interfaces owner — repeat first-page process tails on a stable runner. The median stayed within baseline variability while some p95 samples rose. Separate process scheduling from actual query regressions before changing pagination.
- Coordinator — run native Windows and Linux CI on the integrated revision. Windows preview on macOS only exercises the alternate menu path.
