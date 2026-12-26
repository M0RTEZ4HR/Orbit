# Engineering notes

## Why a native popup

Orbit combines one Rust application, a single writer for provider operations and a UI thread that consumes display-only reports. It draws into a cached GDI+ bitmap, uses the same geometry for painting and hit testing, and hosts a native Win32 edit control for labels. The application icon is produced by build.rs from two sampled arcs. No Swift host, managed runtime, browser engine or hosted service is required.

Each CLI read gets a fresh private home. A bounded line reader accepts JSON replies by request ID and ignores unrelated notifications. The only alternative encoding is one retry without parameters for invalid-parameter errors on two read methods. Operations use finite deadlines. Polls run sequentially to limit child processes. Automatic polling starts on launch and runs at five-minute intervals from the home view. The visible UI calculates countdowns from a single wall-clock reading per frame. A due window loses its percentage until refreshed. Optional timestamps use Windows local time rules for the target instant.

## Floating launcher

A separate topmost Win32 tool window draws a quota ring without taking focus. The panel closes only on an explicit hide action. Orbit retries tray registration and keeps the panel accessible if Windows cannot display either launcher. Positioning uses monitor work areas, including negative coordinates and DPI scaling.

The geometry test compares three drag behaviors on a grid of points. Fixed edge centers lose the desired position along the edge. Snapping continuously preserves that coordinate but increases the distance between the pointer and button during a drag. Snapping on release gives the same minimum final distance with zero tracking error inside the tested area. The UI test also moves the real demo button to each edge, opens the panel, and verifies its bounds.

Orbit 1.2.1 replaces the binary window region with a layered window. The renderer draws at four times the output width and height, then averages premultiplied color and alpha before compositing. The cached frame updates when the displayed value, theme, threshold, press state, refresh animation or pixel size changes.

An eight-sample comparison on Windows x64 measured the sum of absolute BGRA channel differences from an 8× reference at 56 px. Rendering at 1× scored 1,023,777, at 2× scored 486,464 and at 4× scored 196,202. Lower is closer to the reference. These are raster differences on one machine, not a measurement of perceived quality. To reproduce, set `ORBIT_PREVIEWS` to a temporary folder and run `cargo test --locked compare_button_samples -- --ignored --nocapture`. The regular tests cover alpha and line thickness at 100%, 125%, 150% and 200% in all four themes. The Windows UI check verifies that switching demo profiles changes the visible ring.

## Measured storage comparison

A local Windows x64 run with Rust 1.101.0 used 21 full-batch writes for each combination, 4096 synthetic bytes per profile. Each method encrypts with current-user DPAPI. Independent files and the snapshot use flushed replacements. The append journal encrypts each entry and flushes once per batch. Timings are microseconds in the default test build, reported as median / 95th percentile. Run `cargo test --locked compare_layouts -- --ignored --nocapture` on the intended machine to repeat.

| Batch | Separate files | One snapshot | Append journal |
| ---: | ---: | ---: | ---: |
| 1 | 5609 / 6057 | 5337 / 5891 | 3340 / 3663 |
| 8 | 41265 / 44746 | 6909 / 7711 | 7786 / 9123 |
| 32 | 186563 / 247187 | 14173 / 20078 | 20098 / 22573 |

The snapshot won both multi-profile cases on this run. It also provides a single commit point for the registry, active metadata, labels and preferences. The journal won the one-profile case but needs replay and eventual compaction. A snapshot rewrites the full vault even for a single small change. The comparison measures full-batch persistence only. It excludes network, UI and parsing costs and does not predict single-profile polling throughput. Limits are 128 profiles, 256 KiB per credential and 16 MiB per encrypted vault.

The Windows EXE in the supplied repository was 101,364,246 bytes. The unsigned Orbit 1.2.0 x64 build measured about 1.02 MiB including the static CRT and multi-size icon. The distributions differ in runtime and feature coverage. This compares disk footprint only. No claim of universal performance leadership is made.

## Validation

- Unit tests exercise an unmanaged login, wrong workspace, shared refresh conflicts, inactive removal, reordering, failed commit rollback, credential rotation, invalid vault input, direction mirroring, four themes and settings persistence.
- The separate Rust fixture in `checks/mock.rs` replies over stdin/stdout in a temporary home. It simulates an older CLI, unsolicited events, both read fallbacks, a renewal and quota data. No real credential enters this test.
- A separate desktop fixture records the synthetic profile it sees after launch. Tests cover an open app, a tray process, cancellation, a closed app, a CLI-only setup, an unrelated process and recovery from a failed save.
- The optional installed-CLI test initialized a local Codex 0.180.0-alpha.5.1 server and read an empty account in an isolated home. A separate opt-in process check recognized the installed Desktop without closing it.
- The demo UI check uses only the launched demo instance. It switches sample accounts, changes theme and language, hides to tray, reopens through a second launch and quits. An isolated Codex EXE check registered a synthetic login and displayed the percentages from the CLI fixture. A local isolated test also ran the regular Windows executable against temporary file-only Antigravity fixtures, imported one profile, switched and checked persistence across two launches.
- Screenshots use fictional profiles. Generate new samples by setting `ORBIT_PREVIEWS` to an output directory and running `cargo test --locked render_previews -- --ignored`.
- No live browser sign-in, authenticated quota request, real account change, Desktop restart or real Credential Manager write was performed during local validation. Run the offline checks with `scripts/verify.ps1`. An optional [Windows workflow template](windows.yml) is provided for maintainers.

## Source boundaries

The independent storage, switching, state, deadline, quota interpretation and layout code lives in Rust. The windows-sys crate supplies OS bindings. Serde and serde_json are used for standard data interchange, base64 for token metadata and time for RFC 3339 conversion. Authentication, credential protection and OS integration use provider and system facilities.

The implementation references the [Codex app-server](https://developers.openai.com/codex/app-server/), [CryptProtectData](https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) and [MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw). Version-specific response shapes were checked against the schema generated by the installed CLI.
