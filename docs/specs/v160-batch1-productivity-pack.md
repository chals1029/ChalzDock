# Spec — ChalzDock v1.6.0 Batch 1 Productivity Pack (Standard)

**Status:** Pending Chalz Sign-Off · **Scope:** `Standard` (`Fixed by Chalz`) · **Bundles with:** Completed Multi-Monitor `Displays` Control Center

## Benchmarks Applied
- [multi-monitor-ddc-ux.md](../benchmarks/multi-monitor-ddc-ux.md) — Win32 multi-monitor enumeration (`EnumDisplayMonitors`, `GetDpiForMonitor`), zero extra D3D11 swapchain overhead, primary-safe `Shell_TrayWnd` taskbar guarding.
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) & [DESIGN.md](../../DESIGN.md) — Strict `462px` Settings tab budget, icon-only universal controls, crisp tabular badges, offline-first privacy (`PRIVACY.md`).

---

## Plain-English Sign-Off (For Chalz)

### 3 Features in Batch 1 (Bundled with Your Finished `Displays` Control Center for `v1.6.0`)

1. **Multi-Monitor Dock (`Follow Display` toggle):**
   - When turned ON in **Settings → Dock**, moving your cursor to the active Dock edge (Bottom / Left / Right / Top) on *any* connected monitor smoothly moves the Dock (and its anchored popups like Control Center, System Monitor, Start, Stacks) onto that display at its native DPI.
   - Uses **one** Dock swapchain (zero extra GPU/RAM overhead) and keeps primary taskbar hiding strictly safe on the primary monitor.
   - Defaults to **OFF** so existing single/multi-monitor setups behave identically until opted in.

2. **Per-App Dock Notification Badges (`App Badges` toggle):**
   - Uses ChalzDock's existing Windows Notification Listener (`NotificationService`, zero extra permissions) to count unread notifications per app (Discord, Slack, Chrome, Teams, Mail, etc.).
   - Draws a clean macOS-style circular red unread badge (`1..99` / `99+`) on the top-right corner of matching pinned/running Dock icons.
   - Automatically clears an app's badge when you click/focus that app on the Dock or clear notifications in Dynamic Island. Defaults to **ON**.

3. **Spotlight Offline Unit Converter & Quick System Commands (`Alt+Space`):**
   - **Offline Unit & Data Converter:** Instant copyable answers for length (`km/mi/m/ft/in/cm`), weight (`kg/lb/g/oz`), temperature (`c/f/k`), digital storage (`b/kb/mb/gb/tb/kib/mib/gib`), and CSS (`px/rem/em/pt`) — e.g. `10 km to mi`, `32 c to f`, `2048 mb to gb`, `24 px to rem` (100% offline, zero network calls).
   - **Quick System Commands:** Type `sleep`, `lock`, `restart`, `shutdown`, `empty bin`, `settings`, `control center`, `system monitor`, `keep awake`, `dnd`, `color picker`, `snip`, `ocr`, or `kill <running-app>` right inside Spotlight (`CMD` / `KILL` badges).

### Key Decisions & Tradeoffs
| Call | Status | Choice |
| :--- | :--- | :--- |
| Multi-monitor Dock architecture | `Delegated` | **Cursor-edge follow** (single swapchain, ~0 extra RAM) rather than cloning a second D3D11 Dock window per monitor (~25+ MB each). |
| Settings → Dock placement | `Delegated` | Place `Follow Display \| App Badges` in `Settings → Dock → BEHAVIOR` Row 2 (`Glass Bubble Lens` already lives in `Settings → Widgets`), keeping the exact `462px` height with zero scrolling. |
| Currency conversion in Spotlight | `Delegated` | Keep converter **100% offline** (length, weight, temp, data, CSS) so Spotlight stays instant and never adds unannounced network calls (`PRIVACY.md`). |
| Destructive Spotlight commands | `Delegated` | `kill <app>` only triggers on explicit `kill ` prefix matching a live running app; `empty bin` uses Win32 `SHEmptyRecycleBinW` with progress/silent flags safely. |

### Completion Criteria
1. All 3 features work cleanly in both **Liquid Glass** and **Smoked Obsidian** themes and horizontal + vertical Dock orientations.
2. Zero new network calls (`PRIVACY.md` stays accurate).
3. `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets` (0 warnings in touched files), `cargo test --workspace`, and cross-vendor Independent Reviewer (`codex / gpt-6.3-astra` `high`, read-only) all pass.

---

## Technical Agent Blueprint (Parallel Non-Overlapping Waves)
- **Wave 1 (Parallel):**
  - **Builder 1 (`codex / gpt-6.3-astra`, `high`):** `src/config.rs` (`dock_follow_cursor: bool` default `false`, `dock_badges_enabled: bool` default `true`), `src/shell/monitors.rs` (or `src/shell/mod.rs` `enumerate_monitors()` + `monitor_at_dock_edge(pt, pos)`), and `src/overlays/catalog.rs` (`evaluate_unit_conversion(q)` + `match_spotlight_commands(q)` + full unit tests).
  - **Builder 2 (`antigravity / gemini-4-hydrogen`, `medium`):** `src/dock/mod.rs` (add `app_badges: HashMap<String, u32>` rendering on horizontal & vertical app icons + `normalize_badge_app_key`, keeping badges inside magnified/unmagnified hit bounds) and `src/overlays/spotlight.rs` (render `CONV`, `CMD`, `KILL` rows and expose `SpotlightAction::{CopyConversion, RunCommand(SpotlightCommand), KillApp { pid, name }}`).
- **Wave 2 (`antigravity / gemini-4-hydrogen`, `medium`):**
  - `src/overlays/settings_popup.rs` (`Follow Display | App Badges` paired row in `Settings → Dock`, `SettingsAction::{ToggleDockFollowCursor, ToggleDockBadges}` + bounds/hit tests).
  - `src/main.rs` (wire cursor-edge monitor switching with DPI resize + anchored popup repositioning + `Shell_TrayWnd` primary-only safety; wire per-app badge counting from `NotificationService` + auto-clear on app focus/click/clear-all; wire Spotlight quick commands & `kill <app>`).
- **Wave 3 (`codex / gpt-6.3-astra`, `high`, read-only):** Independent adversarial review of all touched files.
