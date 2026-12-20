# Domain Benchmark — Island Hub, Telemetry, Screen Time & File Converter UX

Reference sheet for Dynamic Island drill-down hubs, live telemetry charts, local screen-time analytics, AI CLI session analytics, and native Windows image/PDF conversion.

## 1. Drill-Down Notch Hub & Progressive Disclosure
- **Source:** Apple Human Interface Guidelines — *Dynamic Island & Progressive Disclosure* (`developer.apple.com/design/human-interface-guidelines/live-activities`) and *macOS Popover/Panel Navigation*.
- **Applied rules:**
  - Idle Pill stays compact (`~30 DIP` tall) and non-intrusive; clicking or hovering expands to a **Home Hub** or directly into the last active module.
  - Drill-down detail views use a consistent top bar: `<` back button (icon-only), module glyph + title on the left, compact controls (segmented range switch, `°C`/`°F`, icon-only Refresh, Settings gear) on the right.
  - Keep expanded hub dimensions bounded (`<= 680 × 450 DIP`, clamped to monitor work area at high DPI) so the Island never consumes the center workspace or collides with Settings.
  - Preserve ChalzDock Glass surfaces (`DESIGN.md` Smoked Obsidian + Liquid Glass) while reserving semantic colors strictly for **data encodings** (chart categories, temperature range bars, telemetry rings, atmospheric weather sky) rather than generic saturated chrome.

## 2. System Telemetry & Polling Budgets
- **Source:** Microsoft Learn — *Performance Data Helper (PDH)*, *GetIfTable2 / IP Helper*, *GetDiskFreeSpaceExW*, *IOCTL_BATTERY_QUERY_INFORMATION / IOCTL_BATTERY_QUERY_STATUS*, and *GetProcessTimes* (`learn.microsoft.com/en-us/windows/win32/`).
- **Applied rules:**
  - Never block the UI message pump on WMI, PDH, or disk/network enumeration; sample at `1 Hz` **only when Stats view or System Monitor is open** (and `0.2 Hz` or paused when collapsed) to protect ChalzDock's `< 0.02s / 2s` idle CPU budget.
  - Use `GetIfTable2` (or `GetIfTable`) delta bytes over elapsed monotonic `Instant` for Network Down/Up speeds; ignore loopback and tunnel pseudo-adapters to prevent double-counting.
  - Read battery discharge/charge rate (`BATTERY_STATUS.Rate` in mW) via existing `IOCTL_BATTERY_QUERY_STATUS` where ACPI exposes it; gracefully omit wattage on desktops or drivers returning `BATTERY_UNKNOWN_RATE` (`0x80000000`).
  - On Windows without admin kernel energy drivers (`powermetrics` does not exist), rank **Top Power/CPU Apps** by rolling per-process CPU time delta (`GetProcessTimes` across `CreateToolhelp32Snapshot`) rather than fabricating fake milliwatt numbers.
  - Keep charts scannable: `45–60` point sparklines with subtle fill gradient, tabular numerals (`tabular-nums` style aligned labels), and interactive metric card selection (clicking CPU / Memory / Network / Disk switches the central history graph).

## 3. Data Visualization & Typography on Translucent Glass
- **Source:** Tufte *The Visual Display of Quantitative Information* & Apple Screen Time / Activity Monitor guidelines.
- **Applied rules:**
  - Use crisp hierarchical typography: `22–28 pt` bold KPI figures, `10–11 pt` uppercase muted labels (`#9EA3B0`), subtle hairline axes (`rgba(255,255,255,0.08)`), and `<= 5` distinct semantic category colors (Teal = Productivity, Blue = Social, Purple = Browsing, Amber = Entertainment, Zinc = Other).
  - Never nest heavy borders inside borders; group bento cells with `#16171C` / translucent glass wells (`12px` radius, `1px` `rgba(255,255,255,0.07)` rim).
  - Maintain `>= 4.5:1` contrast for all body labels and numerals over both Smoked Obsidian and Liquid Glass (using `draw_text_themed` micro-shadows in Liquid Glass mode).

## 4. Local Screen Time Tracking & Privacy
- **Source:** Microsoft Learn — *GetForegroundWindow*, *GetLastInputInfo*, *WTSRegisterSessionNotification (`WM_WTSSESSION_CHANGE`)* (`learn.microsoft.com/en-us/windows/win32/termserv/wm-wtssession-change`).
- **Applied rules:**
  - Sample foreground executable + idle state (`GetLastInputInfo` idle threshold `120s`) at low frequency (`1–2s` tick), accumulating per-hour, per-app, per-category seconds locally in `%LOCALAPPDATA%\ChalzDock\screen_time.json` with atomic write-and-rename every `60s` and on clean exit.
  - Track **Unlocks** via `WTS_SESSION_UNLOCK`, **App switches** on foreground exe change (ignoring ChalzDock's own overlays), and **Longest focus** as the max continuous active run on a single app.
  - Retain rolling `35 days` of daily/hourly aggregates so Day / Week / Month views work offline with bounded disk size (`< 256 KB`). Zero network transmission; document clearly in `PRIVACY.md`.

## 5. Local AI Session Analytics (Claude Code & ChatGPT / Codex)
- **Source:** Claude Code local transcript schema (`~/.claude/projects/**/*.jsonl`) and OpenAI Codex CLI local session logs (`~/.codex/sessions/**/*.jsonl`), plus existing `src/ai/quota.rs` 5h/weekly quota endpoints.
- **Applied rules:**
  - Scan local JSONL files incrementally on a background worker thread using `(path, mtime, file_len)` caching so unchanged logs are never re-parsed; cap per-file scan work and handle malformed/partial trailing JSON lines gracefully.
  - Extract tokens (input/output/cache), prompt counts, tool-call counts, hourly/daily activity buckets (`1D` / `7D` / `1M` / `1Y`), active-run spans (`TODAY` timeline), streak days, active project name, and transparent API-equivalent spend estimate (clearly labeled `API-equivalent`).
  - Never send local transcript contents over the network; read strictly local metadata/usage fields.

## 6. Native Windows File Conversion (Images & PDF)
- **Source:** Microsoft Learn — *Windows Imaging Component (WIC)* (`IWICImagingFactory`, `CLSID_WICJpegEncoder`, `CLSID_WICPngEncoder`, `GUID_ContainerFormatHeif`) and WinRT `Windows.Data.Pdf.PdfDocument` (`learn.microsoft.com/en-us/uwp/api/windows.data.pdf.pdfdocument`).
- **Applied rules:**
  - Run all decode/resize/encode work on a dedicated background worker thread (never on the UI thread) with atomic output naming (`<stem>-converted.<ext>`, auto-incrementing `(1)`, `(2)` so existing files in Downloads are never overwritten).
  - Support `JPG`, `PNG`, `HEIC` (read/write via installed Windows HEIF codec, reporting a clear inline notice if the optional Microsoft HEIF Image Extension is missing), and `PDF` (PDF → PNG/JPG via WinRT `Windows.Data.Pdf` page rendering; Image → PDF via pure-Rust zero-dependency JPEG/Flate PDF 1.4 stream builder).
  - Enforce hard safety guards: reject symlinks/special devices if unsafe, validate input size caps (`<= 50 MB` per file, `<= 25` PDF pages per batch), and clamp output dimensions (`<= 8192 px`) to prevent OOM.
