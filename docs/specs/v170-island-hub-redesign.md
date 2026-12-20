# ChalzDock v1.7.0 Spec — Dynamic Island Hub Redesign, Stats, Screen Time, Claude/ChatGPT Analytics & Notch File Converter

**Scope Tier:** `Standard` (`Fixed by Chalz`)  
**Target Delivery:** 2 verified batches (**Batch A** → Independent Review → **Batch B** → Independent Review)

---

## Plain-English Sign-Off Section (For Chalz)

### What You're Getting
A major Dynamic Island redesign inspired by your 5 screenshots, keeping ChalzDock's Smoked Obsidian & Liquid Glass identity (`DESIGN.md`) while using crisp semantic colors inside charts, rings, and the Weather sky.

- **New Wider Drill-Down Hub (`~660 × 440 DIP`):**
  - The compact floating Idle Pill stays untouched.
  - Expanding the Island opens a clean **Home Hub** with quick-launch tiles for all modules (**Media, Weather, Stats, Screen Time, AI, Shelf / Convert, Timer, Notifications, Search**) plus the icon-only Settings gear.
  - Clicking any module opens its full wide Bento view with a `<` back button in the top-left header. Existing features (Media, Notifications, Search, Shelf, Focus Timer) stay intact and accessible.

### Batch A — Hub Shell + Atmospheric Weather + System Stats + File Converter
1. **Hub Shell & Navigation:** Smooth spring morph between Idle Pill, compact/Home Hub, and full-width (`660 DIP`) detail views, clamped safely to screen work area at all DPIs.
2. **Atmospheric Weather Redesign:**
   - Sky-gradient hero card (starry night / sunny / overcast) with city picker dropdown, large temperature + High/Low, and 2×2 **Feels Like / Humidity / Wind / UV** cards.
   - **Hourly strip** (with Sunrise marker) + **7-Day Forecast** with thermal gradient bars and rain probability badges.
   - **`°C` / `°F` toggle** and icon-only Refresh in the header.
3. **System Stats View:**
   - Top Bento row: **CPU** (ring + core count), **Memory** (ring + used/total GB), **Network** (live Down/Up speed), **Disk** (free GB + % bar).
   - Center interactive **History Graph** (clicking CPU / Memory / Network / Disk switches the live curve).
   - Right column: **Battery** (% + health % + cycle count via existing Win32 IOCTL) and **System** (uptime + load status badge).
   - Bottom row: **Peak Hours** daily load heatmap (7-day rolling local history) and **Energy / Top Apps** (live battery discharge watts where laptop ACPI reports it + top CPU/power-impact apps). *Honest Windows caveat: Windows does not expose per-app milliwatts without admin kernel drivers, so top apps show live CPU/energy-impact % rather than fake watt numbers.*
4. **Notch File Converter (Integrated with Shelf & Drag-Drop):**
   - Dropping an image (`JPG`, `PNG`, `BMP`, `WEBP`, `HEIC`) or `PDF` onto the Dynamic Island shows both **Quick Shelf** and **Convert** drop targets (or click **Convert** inside the Shelf/Convert view).
   - Pick target format (**JPG / PNG / HEIC / PDF**), **Quality** (`Low` / `Med` / `High`), and **Size** (`Original` / `75%` / `50%` / `1080p`), then convert off-thread directly into your `Downloads` folder (auto-numbered, never overwrites existing files) with a one-click **"Open Folder"** action.
   - *HEIC note:* Uses Windows' built-in WIC HEIF codec if installed; if missing, shows a clear one-line notice rather than failing silently.

### Batch B — Local Screen Time + Claude & ChatGPT Analytics (Antigravity Removed)
5. **Local Screen Time View:**
   - Header with `<` back, date switcher (`< Today >`), and **Day / Week / Month** pill switch.
   - Left: **Stacked hourly/daily bar chart** color-coded by 5 categories (**Productivity, Social, Browsing, Entertainment, Other**) + 3 summary cards (**Unlocks**, **App switches**, **Longest focus**).
   - Right: **Most Used** card with **Apps / Types** toggle, real app icons, duration, and color-coded progress bars.
   - Tracks active foreground apps locally (`%LOCALAPPDATA%\ChalzDock\screen_time.json`, pauses when idle > 2 min, keeps 35 days, zero network calls). Includes a toggle in Settings → Island/Widgets to turn Screen Time tracking off or reset data.
6. **AI Analytics — Remove Antigravity, Redesign Claude & ChatGPT:**
   - **Removes Antigravity completely** from AI provider enum, UI, quota polling, OAuth flow, and `build.rs` (`ANTIGRAVITY_CLIENT_SECRET` removed, eliminating that release security caveat!).
   - Clean provider switcher between **Claude** (Claude Code) and **ChatGPT** (Codex / ChatGPT).
   - Full dashboard layout matching your screenshot: **Tokens**, **Prompts**, **Tool Calls**, and **API-equivalent Spend** KPI cards (with vs-yesterday % deltas), **Activity** dual-bar chart (`Messages` vs `Tool calls`, `1D / 7D / 1M / 1Y`), **Session 5H** quota bar (from existing quota service), **Today** active timeline strip + streak pill, and live **Working · `<project>`** status badge derived from local `~/.claude/projects/**/*.jsonl` and `~/.codex/sessions/**/*.jsonl` logs.

### Key Decisions & Tradeoffs
| Call | Status | Notes |
| :--- | :--- | :--- |
| Wider `~660 DIP` drill-down Hub + ChalzDock Glass (semantic color in charts/Weather sky only) | `Fixed by Chalz` | Balances Notch Pocket density with `DESIGN.md` obsidian-platinum identity. |
| Standard scope across 2 verified batches (A then B) | `Fixed by Chalz` | Keeps diffs focused, reviewable, and independently verified per batch. |
| Remove Antigravity completely (including `ANTIGRAVITY_CLIENT_SECRET` in `build.rs`) | `Fixed by Chalz` | Simplifies AI tab to Claude & ChatGPT and cleans up OAuth secret embedding. |
| Windows Stats energy uses ACPI total watts + top CPU/impact apps | `Delegated` | Avoids requiring Administrator elevation or custom drivers. |
| Local-only Screen Time storage (`35` days in `%LOCALAPPDATA%\ChalzDock\screen_time.json`, opt-out toggle in Settings) | `Delegated` | Documented in `PRIVACY.md`; zero telemetry. |
| Native Windows WIC + WinRT `Windows.Data.Pdf` + pure-Rust PDF writer for File Converter | `Delegated` | Keeps `ChalzDock.exe` compact (~3.5–4.0 MB) with zero external CLI binaries. |

### Completion Criteria
- Both batches pass `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets` (0 warnings in touched files), `cargo test --workspace -- --test-threads=4`, and cross-vendor Independent Review (`codex / gpt-6.3-astra` `high`, `sandbox: read-only`) with `VERDICT: PASS`.
- Both Smoked Obsidian and Liquid Glass themes render cleanly with legible text and icon-only universal action buttons (`<`, Refresh, Reset, Close, Gear).
- Idle CPU remains low (telemetry polls only when Stats/System Monitor is visible).
- `PRIVACY.md` updated to disclose local Screen Time storage and local Claude/Codex JSONL log reading.

---

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) — Clear smoked glass surfaces, Liquid Glass text micro-shadows, icon-first chrome, DPI scaling.
- [storage-cleaner-and-shelf-ux.md](../benchmarks/storage-cleaner-and-shelf-ux.md) — `IDropTarget` Island drag-and-drop safety, off-thread file operations.
- [island-hub-telemetry-and-converter-ux.md](../benchmarks/island-hub-telemetry-and-converter-ux.md) — Drill-down hub geometry, `1 Hz` telemetry polling budget, data-viz contrast & category palette, local Screen Time tracking, local Claude/Codex JSONL parsing, and native WIC / WinRT PDF conversion.

## Skill Routing (UI & Motion)
- `anti-ui-slop` (dense dashboard states, empty/loading/error coverage, finish gate) + `emil-design-eng` (spring morph transitions, hover/press polish).
- **Precedence:** `AGENTS.md` + `DESIGN.md` > `emil-design-eng` > `anti-ui-slop`.

---

## Agent Technical Architecture Section

### Island Host Geometry & Surface Scaling
- Update `ISLAND_HOST_W` from `460` → `680` and `ISLAND_HOST_H` from `410` → `460` (DIP), with expanded detail width `EXPANDED_DETAIL_W = 660.0` and hub/compact views smoothly morphing within the host surface.
- Clamp physical window position to `primary_monitor()` work area; update `HIT_STATE` pill bounds and `SetWindowRgn` dynamically per frame so unused host margin remains click-through.
- Keep `IslandPage` modularized: extract large view renderers out of `src/island/mod.rs` (currently 11,140 lines!) into dedicated submodules:
  - `src/island/weather_view.rs` (Batch A)
  - `src/island/stats_view.rs` (Batch A)
  - `src/island/converter_view.rs` (Batch A)
  - `src/island/screentime_view.rs` (Batch B)
  - `src/island/ai_view.rs` (Batch B)

### Batch A — Backend & UI Ownership
1. **Wave A1 (Backend — `codex / gpt-6.3-astra` `high`, exclusive files):**
   - `Cargo.toml`: add `Data_Pdf` (and `Win32_NetworkManagement_IpHelper` if needed for `GetIfTable2`) to `windows` crate features.
   - `src/sys/weather.rs`: extend Open-Meteo request with `current=uv_index`, `daily=sunrise,precipitation_probability_max`, and add `uv_index: f32`, `sunrise_label: String`, `DailyForecast.precip_prob_pct: u8`, plus `°C`/`°F` display formatting helper (`AppConfig.weather_use_fahrenheit: bool`).
   - `src/sys/stats.rs` & `src/sys/power.rs`: add logical core count (`GetSystemInfo`), live network rx/tx bytes/sec (`GetIfTable2` ignoring loopback/tunnel), primary system drive free/used GB (`GetDiskFreeSpaceExW`), rolling `45`-sample histories for CPU/RAM/Net/Disk, top CPU-impact processes (`GetProcessTimes` delta), 7-day × 6-bucket hourly peak-load persistence (`%LOCALAPPDATA%\ChalzDock\stats_peaks.json`), and ACPI battery rate (`rate_mw: Option<i32>`) in `BatteryHealth`.
   - `src/sys/converter.rs` (new) + `src/sys/mod.rs`: off-thread `FileConverter` supporting `JPG`, `PNG`, `HEIC` (WIC codec check + encode/decode + bilinear/Fant scaler), `PDF → PNG/JPG` (`Windows.Data.Pdf.PdfDocument`), and `Image → PDF` (pure-Rust PDF 1.4 image wrapper with Flate/DCT stream), writing collision-safe outputs to `FOLDERID_Downloads` with size/page safety caps (`50 MB`, `25` pages, `8192 px`) and unit tests.
   - `src/config.rs`: add `weather_use_fahrenheit: bool` (`false`), `screen_time_enabled: bool` (`true`, ready for Batch B).
2. **Wave A2 (UI & Integration — `antigravity / gemini-4-neon` `high`, exclusive files):**
   - `src/island/mod.rs`, `src/island/weather_view.rs`, `src/island/stats_view.rs`, `src/island/converter_view.rs`, `src/main.rs`:
     - Widen host surface (`680 × 460` DIP) and implement drill-down Home Hub + `<` back header navigation (keeping all existing pages working).
     - Build the redesigned Atmospheric Weather view, System Stats Bento view (clickable metric cards switching the central history graph), and Notch File Converter UI + dual drop zone (`Shelf` / `Convert`) on drag-over.
     - Gate `1 Hz` extended telemetry polling strictly on Stats view or System Monitor visibility.
3. **Batch A Gate:** Independent Reviewer (`codex / gpt-6.3-astra` `high`, `access: full-access`, `sandbox: read-only`) → fix any findings → `VERDICT: PASS`.

### Batch B — Backend & UI Ownership
1. **Wave B1 (Backend — `codex / gpt-6.3-astra` `high`, exclusive files):**
   - `src/sys/screentime.rs` (new) + `src/sys/mod.rs`: local foreground-app tracker (`GetForegroundWindow` + `GetLastInputInfo` 120s idle cutoff + `WTS_SESSION_UNLOCK` counter + app switches + longest continuous focus streak + 5-category rule classifier + 35-day rolling JSON persistence in `%LOCALAPPDATA%\ChalzDock\screen_time.json` with atomic write & reset).
   - `src/ai/store.rs`, `src/ai/oauth.rs`, `src/ai/quota.rs`, `src/ai/analytics.rs` (new), `src/ai/mod.rs`, `build.rs`:
     - Remove `AiProvider::Antigravity` and `ANTIGRAVITY_CLIENT_SECRET` completely (gracefully ignoring legacy `"antigravity"` keys when loading old `quota_cache.json` / account stores).
     - Add `AiAnalyticsManager` (`src/ai/analytics.rs`) with incremental background parsing of `~/.claude/projects/**/*.jsonl` (Claude Code) and `~/.codex/sessions/**/*.jsonl` (ChatGPT / Codex) producing Tokens, Prompts, Tool calls, API-equivalent Spend, vs-yesterday deltas, `1D/7D/1M/1Y` Messages vs Tool calls buckets, `TODAY` active timeline blocks, streak days, and active project status.
2. **Wave B2 (UI & Integration — `antigravity / gemini-4-neon` `high`, exclusive files):**
   - `src/island/screentime_view.rs` (new), `src/island/ai_view.rs` (new), `src/island/mod.rs`, `src/overlays/settings_popup.rs`, `src/main.rs`, `PRIVACY.md`:
     - Build Screen Time Bento view (`Day/Week/Month`, `< Today >`, stacked category bar chart, `Most Used` Apps/Types with real cached app icons, Unlocks/App switches/Longest focus cards).
     - Build redesigned Claude & ChatGPT Analytics view (KPI strip, Activity dual-bar chart `1D/7D/1M/1Y`, `SESSION 5H` quota bar, `TODAY` timeline strip, `Working · <project>` badge, streak pill, account switcher/sign-in popover).
     - Register `WTSRegisterSessionNotification` on the hidden/main window for `WM_WTSSESSION_CHANGE` (`WTS_SESSION_UNLOCK`), add Screen Time enable/reset controls in Settings → Island/Widgets, and update `PRIVACY.md`.
3. **Batch B Gate:** Independent Reviewer (`codex / gpt-6.3-astra` `high`, `access: full-access`, `sandbox: read-only`) → fix any findings → `VERDICT: PASS`.
