# Spec: Dynamic Island Live Windows Notifications (Standard)

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) & [DESIGN.md](../../DESIGN.md):
  - **WCAG 2.1 SC 1.4.3 / 1.4.11:** High-contrast white title, muted silver message body, crisp subtle app badge on smoked obsidian glass.
  - **Apple Dynamic Island Notification Ergonomics:** Compact floating pill (`368 × 58` DIP) with circular `34px` sender/app avatar on the left, bold sender/title + quiet app tag on line 1, single-line ellipsized message body on line 2, 4.5s auto-dismiss (paused while hovered), click to dismiss immediately.
  - **Icon-First & Restrained Palette:** Monochrome obsidian glass with subtle platinum rim; avatar carries the natural app/sender color without loud decorative borders.

---

## Plain-English Sign-Off

### Decisions
- **Source & Scope (`Fixed by Chalz` → Standard, Option A):** Watch Windows' local notification database (`%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`) using Windows' built-in `winsqlite3.dll` (zero new dependencies or permissions).
- **Dynamic Island Notification HUD:** Incoming Windows toasts (Discord, Snipping Tool, browser/system alerts, etc.) slide smoothly out of the Dynamic Island just like Volume and Charging, showing:
  - Circular sender/app avatar (from the notification's `appLogoOverride` or `hero` image, with a clean bell/app fallback icon if none).
  - Sender/title + subtle app name tag (e.g., `Chinay · Discord`) and single-line message preview.
  - Auto-dismisses after `4.5s` (or click anywhere on the toast pill to dismiss immediately).
- **Suppress Duplicate Native Banners (`Fixed by Chalz`):** Hide Windows 11's transient bottom-right `"New notification"` banner (`ShellExperienceHost` `CoreWindow`) when enabled so notifications appear ONLY in the Dynamic Island while remaining accessible in Windows Notification Center (`Win+N`).
- **Settings Controls:** Add two clean switches in **Settings → Island**:
  - `Notifications` (show Windows notifications in Dynamic Island, default `ON`)
  - `Hide Win Toasts` (suppress duplicate bottom-right Windows banners, default `ON`, dimmed when Notifications is off)
- **Cost / Risk / Maintenance:** Zero new Cargo crates (uses OS-built-in `winsqlite3.dll`). Polls `wpndatabase.db` directly via a read-only transactional SQLite WAL connection (`PRAGMA busy_timeout = 100; PRAGMA query_only = ON`) every `250ms` using an indexed `Id > ?1` query (~0.05ms, ~0% idle CPU, consistent across WAL reuse and checkpoints). Startup watermarks existing notification IDs so old history never replays on boot. Safe fallback (disabling native banner suppression) if `winsqlite3.dll` or `wpndatabase.db` is unavailable.

### Completion Criteria
1. Live Windows toast notifications (e.g., Discord or PowerShell test toast) appear in the Dynamic Island within ~300ms with avatar/fallback icon, app name, title, and body, then auto-dismiss cleanly.
2. Duplicate native bottom-right Windows toast banner is hidden when `Hide Win Toasts` is ON, and restored immediately when toggled OFF.
3. No old notifications replay on startup; rapid bursts queue/update smoothly without stalling the UI loop.
4. `Settings → Island` exposes both toggles cleanly within window bounds (`DESIGN.md` monochrome-platinum rules).
5. `cargo check --workspace --tests`, `cargo test --workspace`, `cargo build --release --workspace` pass with real pasted output, plus cross-vendor Codex read-only review and live desktop screenshot verification.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`src/sys/notifications.rs`** (NEW) & **`src/sys/mod.rs`** (Core — Codex `gpt-6.2-sol`):
   - Load `winsqlite3.dll` via `LoadLibraryW` + `GetProcAddress` (pure FFI wrapper for `sqlite3_open_v2`, `sqlite3_prepare_v2`, `sqlite3_step`, `sqlite3_column_int64`, `sqlite3_column_text`, `sqlite3_column_blob`, `sqlite3_column_bytes`, `sqlite3_finalize`, `sqlite3_close`).
   - Background `NotificationService`:
     - Opens `wpndatabase.db` directly via read-only SQLite WAL mode (`SQLITE_OPEN_READONLY`, `PRAGMA busy_timeout = 100; PRAGMA query_only = ON`) for consistent MVCC reads across WAL reuse and checkpoints.
     - On startup (and whenever re-enabled), queries `COALESCE(MAX(Id), 0)` to watermark `high_water_id` so existing alerts never replay.
     - Queries new rows every `250ms` where `Type IN ('toast', 'toastCondensed') AND Id > high_water_id ORDER BY Id ASC LIMIT 16`, joining `NotificationHandler` for `PrimaryId`.
     - Pure XML parser `parse_toast_xml(xml: &str, primary_id: &str) -> Option<SystemNotification>` extracting:
       - `app_name`: friendly name derived from `PrimaryId` (e.g. `com.squirrel.Discord.Discord` → `"Discord"`, `Microsoft.ScreenSketch_...` → `"Snipping Tool"`, `Windows.Defender.SecurityCenter` → `"Windows Security"`, fallback clean last segment).
       - `title`: first `<text>` element (XML-unescaped: `&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, numeric entities).
       - `body`: remaining `<text>` elements joined with `" · "`.
       - `image_path`: `<image placement="appLogoOverride" src="..."/>` preferred over `hero`/other `<image>`, resolving `file:///` URLs and percent-decoding (`%20`, `%3A`, `%5C`) into a local `PathBuf` (verified to exist on disk; read into `Option<Vec<u8>>` capped at 2 MB immediately while temp image still exists!).
     - Native toast suppressor helper `suppress_native_toast_windows()`: enumerates top-level visible `Windows.UI.Core.CoreWindow` windows whose exact title is `"New notification"` and owning process image ends with `ShellExperienceHost.exe` (via `QueryFullProcessImageNameW`), hiding them with `ShowWindow(hwnd, SW_HIDE)` (called on a fast `50ms` tick inside the background thread ONLY while `suppress_native` atomic bool is `true`!).
   - Public API:
     - `pub struct SystemNotification { pub id: i64, pub app_name: String, pub title: String, pub body: String, pub image_bytes: Option<Vec<u8>> }`
     - `pub struct NotificationService` with `start(enabled: bool, suppress_native: bool) -> Self`, `set_enabled(&self, enabled: bool)`, `set_suppress_native(&self, suppress: bool)`, `drain(&self) -> Vec<SystemNotification>`.
   - Unit tests: XML entity unescaping, Discord `appLogoOverride` + Snipping Tool `file:///` URL decoding, `PrimaryId` → friendly app name mapping, empty/silent payload skipping.
2. **`src/config.rs`** (Core — Codex `gpt-6.2-sol`):
   - Add `pub island_notifications_enabled: bool` (default `true`) and `pub island_suppress_native_toasts: bool` (default `true`) to `AppConfig`.
   - Update unit tests to verify defaults and legacy JSON backward compatibility.
3. **`src/island/mod.rs`** (UI — Antigravity `gemini-4-neon`):
   - Extend `IslandToast` with `pub is_notification: bool`, `pub app_name: Option<String>`, and store cached `toast_avatar: Option<ID2D1Bitmap1>` on `DynamicIslandView` (decoded via `gfx.load_bitmap_from_bytes` when `post_notification(&mut self, gfx: &GfxContext, notif: &SystemNotification)` is called).
   - Use a sleek `368 × 58` DIP pill for notification toasts (`TOAST_NOTIF_W = 368.0`, `TOAST_NOTIF_H = 58.0`) with:
     - Circular clipped `34×34` avatar on the left (using `push_rounded_clip` radius `17.0`, subtle `1px` rim; or crisp monochrome vector bell badge if `toast_avatar` is `None`).
     - Line 1: bold `title` (`#F5F7FB`) + subtle right-aligned `app_name` tag (`#8C919E`, `10.5px`).
     - Line 2: clean single-line ellipsized `body` (`#B2B7C4`, `11.5px`).
     - Auto-dismiss after `4500ms` (extended smoothly while hovered); click dismisses immediately.
4. **`src/overlays/settings_popup.rs`** (UI — Antigravity `gemini-4-neon`):
   - Add `SettingsAction::ToggleIslandNotifications` and `SettingsAction::ToggleSuppressNativeToasts`.
   - Add `Notifications` and `Hide Win Toasts` (dimmed when Notifications is OFF) rows cleanly inside the `Island` tab (keeping all bounds `<= 462.0` and zero text clutter per `DESIGN.md`).
5. **`src/main.rs`** (Integration — Codex `gpt-6.2-sol`):
   - Start `NotificationService::start(cfg.dynamic_island_enabled && cfg.island_notifications_enabled, cfg.dynamic_island_enabled && cfg.island_notifications_enabled && cfg.island_suppress_native_toasts)`.
   - Drain notifications each frame loop and call `island_view.post_notification(&gfx, &notif)` + `force_island_render = true`.
   - Wire `ToggleIslandNotifications`, `ToggleSuppressNativeToasts`, `ToggleIslandEnabled`, and `ResetDefaults` to update `cfg` and sync `notif_svc.set_enabled(...)` / `notif_svc.set_suppress_native(...)`.
