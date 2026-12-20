<div align="center">

<img src="assets/chalzdock-logo.png" alt="ChalzDock Logo" width="128" height="128" />

# ChalzDock

**One of the most advanced, deeply optimized docks ever built for Windows 10 & 11 — written in pure Rust (`3.75 MiB`).**

*v1.7.0 · Direct3D 11 HLSL Liquid Glass · 11-Module Dynamic Island · Free & Open Source (GPL-3.0) · Zero Electron / .NET*

[Website (`chalzdock.vercel.app`)](https://chalzdock.vercel.app) · [Download `v1.7.0`](https://github.com/chals1029/ChalzDock/releases/tag/v1.7.0) · [Privacy Policy](PRIVACY.md) · [License](LICENSE)

</div>

---

## Visual Showcase (`v1.7.0` Real Windows Captures)

<div align="center">
  <img src="site/public/screens/v170_dock_bar.png" alt="ChalzDock v1.7.0 Liquid Glass Dock Bar" width="100%" />
  <br />
  <sub><b>Liquid Glass Dock Bar</b> — 4-edge positioning, 60/120 Hz cosine magnification, Follow Display multi-monitor DPI, Control Center, live CPU/RAM/GPU telemetry, Clock, System Tray, Colorful Stacks, and Recycle Bin.</sub>
</div>

<br />

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_hub.png" alt="11-Module Bento Home Hub" width="100%" />
      <br />
      <sub><b>11-Module Bento Home Hub</b> — 600 × 306 DIP Home Hub (660 DIP detail views inside a 680 × 460 DIP host surface) with smoked Liquid Glass, live statuses, unread alerts, and 1-click Settings.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_ai.png" alt="ChatGPT / Codex 7D & Claude Local CLI Telemetry" width="100%" />
      <br />
      <sub><b>ChatGPT / Codex 7D &amp; Claude CLI Analytics</b> — Local session tracking showing <code>161.5M</code> tokens, <code>1,421</code> tool calls, <code>$118.92</code> API-equiv, <code>4d</code> streak, and 5H / Weekly quota bars.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_weather.png" alt="Atmospheric Weather" width="100%" />
      <br />
      <sub><b>Atmospheric Weather</b> — Dynamic starry sky &amp; daylight canvas, instant <code>°C/°F</code> toggle, UV index, wind, hourly strip, and 7-day thermal bars.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_stats.png" alt="Off-Thread System Stats" width="100%" />
      <br />
      <sub><b>Off-Thread System Stats</b> — CPU/RAM rings, live Network/Disk, CPU History curve, Battery health &amp; cycles, Peak Hours heatmap, and Energy &amp; Load top apps.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_converter.png" alt="Glass Prism Studio File Converter" width="100%" />
      <br />
      <sub><b>Glass Prism Studio Converter</b> — Offline batch JPG / PNG / HEIC / PDF conversion with <code>10–100%</code> quality slider, <code>4K/2K/1080p</code> scaling, Strip EXIF, and custom save folder.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v170_island_screentime.png" alt="Local Screen Time" width="100%" />
      <br />
      <sub><b>Local Screen Time</b> — 100% on-device <code>Day/Week/Month</code> analytics (<code>2h 50m</code>, <code>175</code> app switches, 5 categories, Most Used apps with native Win32 icons).</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center" valign="top">
      <img src="site/public/screens/v170_island_ticker.png" alt="Island Message Ticker" width="68%" />
      <br />
      <sub><b>Island Message Ticker</b> — Live Idle Pill banner preview, 4 fonts including procedural platinum Dot Matrix, Marquee / Static motion, and countdown timers.</sub>
    </td>
  </tr>
</table>

---

## Why ChalzDock Is So Fast & Advanced

ChalzDock replaces sluggish web-wrapped Windows docks with a single **3.75 MiB (`3,934,208` bytes)** native Rust executable compiled directly against **Direct3D 11 HLSL**, **Direct2D**, **DirectComposition**, and **DirectWrite** — with **zero Electron, Chromium, WebView2, or .NET**.

1. **Build-Time Compiled D3D11 HLSL Shaders (`.cso`) & DirectComposition (`src/gfx/dcomp.rs`):** Renders Liquid Glass refraction, smoked transparency, and per-pixel alpha swapchains (`WS_EX_NOREDIRECTIONBITMAP`) with precompiled bytecode — no browser DOM, no JS bridge, no GC pauses, and no runtime shader stutter.
2. **3-Tier Adaptive Event Pacing (`DwmFlush` → `55ms` → `150ms`):** Locks to `DwmFlush` VSync only during active springs or drags, steps down to `55ms` (~18 fps) for media visualizers, and drops into `150ms` `MsgWaitForMultipleObjects` deep idle sleep when static.
3. **10-Second Lazy GPU Surface Reaping (`LazyPopup<T>` in `src/main.rs`):** Popup windows (Start, Spotlight, Audio, Clock, Stats/Storage, Tray, Settings) allocate GPU swapchains on first open, then release GPU surfaces and trim DXGI staging buffers **10 seconds after closing** (2s poll).
4. **Off-Thread Background Workers (`src/sys/`):** `StatsWorker` (PDH/DXGI/ACPI), `ScreenTimeService`, `FileConverter`, `AiAnalyticsManager` (local Codex/ChatGPT & Claude CLI logs), `MultiMonitorController` (Win32 DDC/CI), GSMTC media polling, WASAPI audio meters, and weather caching run completely off the UI thread.
5. **Self-Hosted `~2 MB` Kernel-Wait `--watchdog` + Game-Mode Guard (`src/shell/taskbar.rs`):** `ChalzDock.exe` spawns a lightweight child watchdog blocked in kernel `WaitForSingleObject(INFINITE)` so Explorer's taskbar restores instantly on crash, while Fullscreen Game-Mode suppresses overlays automatically during games.
6. **Windows 10 LTSC Dynamic PDF DLL (`PDF_DLL_STATIC_IMPORT=NONE`) & `625/625` Passing Tests:** Loads optional PDF libraries dynamically so Windows 10 & 11 machines boot cleanly, backed by a verified **625/625** Rust test suite.

---

## Complete `v1.7.0` Desktop Suite & Shortcuts

| Capability | Shortcut | Highlights |
| :--- | :--- | :--- |
| **Dynamic Island Bento Hub** | Hover Pill / Scroll | 11 native modules, collapsed pill scroll cycling, clickable toast banners, independent visibility (`Follow Dock`, `Always`, `Auto-Hide`, `Activity`) with browser-tab click-through |
| **Multi-Monitor DDC/CI Displays** | Control Center | Native Win32 DDC/CI per-monitor Brightness, Contrast, and Speaker Volume sliders, Sync Brightness, and Extend / Copy / PC / 2nd projection |
| **Follow Display Multi-Monitor Dock** | Cursor Edge | Cursor-edge dock follow across displays at native per-monitor DPI on a single swapchain + Per-App Dock Notification Badges |
| **Liquid Glass Clipboard Manager** | `Ctrl+Alt+V` | 40-item / 8-image in-memory history honoring Windows clipboard exclusion formats, live search, filter pills, pin/delete/clear, and auto-paste |
| **DWM Keyboard Window Snapping** | `Ctrl+Alt+Arrows / 1–4 / 0 / Enter` | Flush halves, quadrants, center, and maximize/restore with DWM invisible-border compensation |
| **3D Liquid Glass Alt-Tab Cinema Wall** | `Alt+Tab` | Hardware-accelerated curved D3D11 3D window switcher with live GPU thumbnails and custom tilt/scale/dim/reflections |
| **Spotlight Unit Converter & Commands** | `Alt+Space` | Offline unit, data, and CSS conversions, system actions, web search, and verified `kill <app>` |
| **Screen OCR / Color Picker / Region Snip** | `Ctrl+Alt+O` · `P` · `S` | Offline native WinRT OCR text extraction, pixel-accurate HEX/RGB Color Picker, and Region Snip directly to Island Shelf |
| **Privacy, Tray & Self-Updater** | Built-in | Live mic privacy alerts + iPhone-style orange dot + 1-click mute all mics, Win10 native `ToolbarWindow32` tray support, and 1-click self-updater |

---

## Measured Footprint & Architecture Comparison

Sampled on Windows 11 (`ChalzDock.exe`, release build; memory rows from historical `v0.1.0` `Get-Process PrivateMemorySize64` sample — current `v1.7.0` with native D3D11 HLSL Liquid Glass runs `~52–64 MB` cold idle / `~2.3 MB` `--watchdog` — binary size & idle pacing reflect `v1.7.0`):

| Area | `ChalzDock.exe` (Local Win11 Sample) | `--watchdog` Child Process | .NET / WPF Architecture (Illustrative) | Electron / JS Architecture (Illustrative) |
| :--- | :--- | :--- | :--- | :--- |
| **Private Memory (5s Cold Idle)** | **35.87 MB** (`v0.1.0` sample; `~52–64 MB` `v1.7.0` HLSL) | **1.81 MB** (`~2.3 MB` `v1.7.0`) | Managed CLR heap (~60–90 MB typical) | Multi-process Chromium (~150–300+ MB typical) |
| **Private Memory (Active Popups)** | **51.55 MB** (`v0.1.0` `PrivateMemorySize64`) | **1.71 MB** | Retained visual tree | Persistent Chromium renderer |
| **Executable Binary (`v1.7.0`)** | **3.75 MiB (`3,934,208` B, 1 EXE)** | Built into `ChalzDock.exe` | App + external .NET desktop runtime | App + bundled Chromium + Node.js runtime |
| **Idle Event Pacing** | **150 ms `MsgWaitForMultipleObjects`** | **Kernel `INFINITE` process wait** | Framework dispatcher ticks | Blink / Node event loop |

*Note: ChalzDock figures reflect a single-machine PowerShell `PrivateMemorySize64` sample (`working set` varies with Windows memory management); .NET/WPF and Electron entries describe typical architectural footprints rather than third-party benchmark runs.*

---

## Architecture

```text
ChalzDock.exe (3.75 MiB · 3,934,208 bytes · Single Native Rust EXE)
 ├── --watchdog mode     → Early branch before UI/mutex · WaitForSingleObject(INFINITE) · Restores Shell_TrayWnd
 └── Main UI thread
      ├── Win32 Event Loop  (DwmFlush VSync → 55ms Visualizers → 150ms MsgWait idle sleep)
      ├── DirectComposition (Dock Bar, 11-Module Dynamic Island, D3D11 HLSL .cso Glass, 10s LazyPopup<T> reap)
      ├── Physics Springs   (60/120 Hz cosine magnification + spring convergence)
      └── Off-Thread Workers
           ├── StatsWorker            (PDH / DXGI / ACPI telemetry + Peak Hours)
           ├── ScreenTimeService      (100% local foreground focus & app categories)
           ├── FileConverter          (Glass Prism batch JPG/PNG/HEIC/PDF + Win10 dynamic PDF DLL)
           ├── AiAnalyticsManager     (Local Codex/ChatGPT & Claude CLI logs + quota bars)
           ├── MultiMonitorController (Win32 DDC/CI per-monitor brightness/contrast/audio + Follow Display)
           └── GSMTC / WASAPI / Shelf (Media priority, per-app audio, 40-item Clipboard, OCR/Snip/Picker)
```

---

## Build from Source

```powershell
# Requires Rust (stable MSVC toolchain on Windows 10 / 11)
cargo build --release
```

The standalone release binary is written to `target\release\ChalzDock.exe`.

---

## Privacy & Release Verification (`v1.7.0`)

- **Local-first & zero telemetry:** See [PRIVACY.md](PRIVACY.md). ChalzDock collects no analytics or crash dumps; network calls occur only for Weather, GitHub update checks (toggleable), AI Quota (when signed in or reading local CLI credentials), and user-submitted Web Search.
- **Reproducible CI builds:** Tagged releases (`v*`) are built on GitHub-hosted `windows-latest` runners via [`.github/workflows/release.yml`](.github/workflows/release.yml) with SHA-256 checksums published on [GitHub Releases](https://github.com/chals1029/ChalzDock/releases).
- **`v1.7.0` Binary Checksum (`ChalzDock.exe` — Unsigned GPL-3.0 CI Release):**
  - **Signing status:** Unsigned binary (free & open-source GPL-3.0) — verify the official SHA-256 checksum below or on [GitHub Releases](https://github.com/chals1029/ChalzDock/releases/tag/v1.7.0) before running.
  - **Size:** `3,934,208` bytes (`3.75 MiB`)
  - **SHA-256:** `F530AF294A2BAE5C033518D704979917E6010FB02A5A8DF0F90B7E6C1172EC36`

---

## License

ChalzDock is free and open-source software licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**.

See [LICENSE](LICENSE) for the full text. You are free to use, study, modify, and redistribute ChalzDock, provided any distributed modifications are also released under GPL-3.0.

### Third-Party Assets
- **3D Weather Icons (`assets/weather_icons/*.png`):** Sourced/derived from [Microsoft Fluent Emoji](https://github.com/microsoft/fluentui-emoji) under the MIT License — see [assets/weather_icons/LICENSE-MIT.txt](assets/weather_icons/LICENSE-MIT.txt).
