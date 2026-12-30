<p align="center"><img src="assets/chalzdock-logo.png" alt="ChalzDock logo" width="96" /></p>

<h1 align="center">ChalzDock</h1>

<p align="center">One of the best, most optimized docks &amp; Dynamic Islands for Windows 10 &amp; 11 — written in pure Rust.</p>

<p align="center">
  <a href="https://github.com/chals1029/ChalzDock/releases/latest"><img src="https://img.shields.io/github/v/release/chals1029/ChalzDock?color=2ea043&label=release" alt="Latest Release" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg" alt="License: GPL-3.0-only" /></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D4.svg" alt="Platform: Windows 10 / 11" />
  <img src="https://img.shields.io/badge/rust-edition%202021-orange.svg" alt="Rust Edition 2021" />
  <a href="https://chalzdock.vercel.app"><img src="https://img.shields.io/badge/website-chalzdock.vercel.app-18181b.svg" alt="Website: chalzdock.vercel.app" /></a>
</p>

<p align="center">
  <img src="site/public/screens/v196_island_hub.png" alt="ChalzDock Home Hub with media, weather, live stats, AI usage, Creator Pulse, and eight more modules" width="100%" />
</p>
<p align="center">
  <img src="site/public/screens/v196_dock_bar.png" alt="ChalzDock dock with Exposé fanning out three sample windows" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/chals1029/ChalzDock/releases/latest"><b>Download</b></a> ·
  <a href="#visual-showcase-v1100">Showcase</a> ·
  <a href="#benchmarks">Benchmarks</a> ·
  <a href="#features--keyboard-shortcuts">Features &amp; Shortcuts</a> ·
  <a href="#building-from-source--architecture">Build</a> ·
  <a href="#privacy--license">Privacy &amp; License</a>
</p>

- **Dock:** Direct3D 11 HLSL Liquid Glass with Floating App Exposé. Click an icon with several windows to fan out live previews over your wallpaper.
- **Island:** a **13-module Dynamic Island** plus QR Drop local Wi-Fi file transfer, shown as a floating pill or a flush **Top Notch**.
- **Small:** one **~4.85 MiB** Rust executable (`ChalzDock.exe`) with no Electron, Chromium, WebView2, or `.NET` runtime.
- **Quiet:** frees idle popup GPU surfaces after `10s`, pauses overlays in fullscreen games, and guards the Windows taskbar with a `~2.5 MB` kernel-wait `--watchdog`.
- **Yours:** free, open source (`GPL-3.0-only`), and local-first, with no telemetry, cloud accounts, or ads.

---

## Download & Requirements

1. Download `ChalzDock.exe` from [GitHub Releases](https://github.com/chals1029/ChalzDock/releases/latest) or [chalzdock.vercel.app](https://chalzdock.vercel.app).
2. Run `ChalzDock.exe` directly on **Windows 10 or Windows 11 (x64)** — no installer, admin prompt, Electron, WebView2, or `.NET` runtime required (uses standard Windows system and Microsoft VC++ runtime DLLs).

| Feature | Network / Requirement |
| :--- | :--- |
| **Dock Bar, 3D Alt-Tab, Window Snapping, Clipboard, OCR, Color Picker, Region Snip, Glass Prism Converter, Screen Time, System Stats, Battery &amp; Bluetooth/USB Devices** | **100% Offline** — works standalone out of the box. |
| **QR Drop (PC ↔ Phone File Transfer)** | **Local Wi-Fi Only** — ephemeral tokenized LAN HTTP server (`128-bit` token, `5m` auto-stop, zero cloud or mobile app). |
| **Weather, AI Quota, Creator Pulse, Update Check** | **Optional Online** — Weather, Creator Pulse, and Update Check are toggleable in Settings (Creator Pulse makes zero requests until configured); AI Quota checks configured providers when signed in. See [PRIVACY.md](PRIVACY.md). |

---

## Benchmarks

<p align="center">
  <img src="docs/assets/benchmark-memory.svg" alt="Private Memory Footprint comparison chart" width="860" />
</p>

<p align="center">
  <img src="docs/assets/benchmark-overhead.svg" alt="Binary Size and Runtime Engine Profile" width="860" />
</p>

### System Overhead

| Condition | Measured Value | Notes |
| :--- | :--- | :--- |
| **Cold Idle (D3D11 HLSL Glass)** | **~49–56 MB** private | Live Windows 11 `PrivateMemorySize64` sample (`35.9 MB` on historical `v0.1.0` 5s cold idle). |
| **`--watchdog` Child Process** | **~2.5 MB** private | Blocked in kernel `WaitForSingleObject(INFINITE)`; restores `Shell_TrayWnd` instantly on crash. |
| **Fullscreen Game-Mode** | **0%** overlay GPU | Automatically suppresses dock &amp; Island overlays when fullscreen DirectX/Vulkan games run. |
| **Idle Popup Reap** | **10s** (`LazyPopup<T>`) | Frees popup swapchains and trims DXGI staging buffers 10 seconds after closing. |
| **Windows 10 LTSC Compatibility** | `PDF_DLL_STATIC_IMPORT=NONE` | Loads optional WinRT PDF libraries dynamically so Windows 10 &amp; 11 systems boot cleanly. |

<details>
<summary>How the low footprint works &amp; how to reproduce</summary>

- **Build-time HLSL Shaders (`.cso`) &amp; DirectComposition (`src/gfx/dcomp.rs`):** Liquid Glass refraction and smoked transparency compile to bytecode at build time and render over per-pixel alpha swapchains (`WS_EX_NOREDIRECTIONBITMAP`) without a browser DOM or GC runtime.
- **3-Tier Adaptive Event Pacing (`src/main.rs`):** Locks to `DwmFlush` VSync only during active springs or drag gestures, steps down to `55ms` (~18 Hz) for audio visualizers, and sleeps in `150ms` `MsgWaitForMultipleObjects` when idle.
- **5+ Off-Thread Background Workers (`src/sys/`):** `StatsWorker` (PDH/DXGI/ACPI/Battery), `ScreenTimeService`, `FileConverter`, `AiAnalyticsManager`, `MultiMonitorController` (DDC/CI), QR Drop LAN server, GSMTC media polling, and WASAPI audio meters stay completely off the UI thread.

Reproduce local private memory sampling in PowerShell while `ChalzDock.exe` is running:

```powershell
Get-Process ChalzDock | Select-Object Id, @{N='PrivateMB';E={[math]::Round($_.PrivateMemorySize64/1MB,2)}}, @{N='WorkingSetMB';E={[math]::Round($_.WorkingSet64/1MB,2)}}
```

*Note: Memory measurements reflect single-machine Windows 11 `PrivateMemorySize64` samples; `.NET/WPF` and `Electron` rows in the chart represent illustrative architectural baselines rather than third-party benchmark runs.*

</details>

---

## Visual Showcase (v1.10.0)

**Introduced in `v1.9.6`**

<p align="center">
  <img src="site/public/screens/v196_island_hub.png" alt="3-tier Bento Home Hub" width="100%" />
  <br />
  <sub><b>3-Tier Bento Home Hub</b> — Media and a 4-hour forecast on top, live Stats, AI, and Creator Pulse in the middle, and two compact rows for Screen Time, Battery, Timer, Alerts, Shelf, Convert, Ticker, and Search. QR Drop sits in the header.</sub>
</p>

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_pulse.png" alt="Creator Pulse with a 12-month GitHub heatmap and YouTube and X counters" width="100%" />
      <br />
      <sub><b>Creator Pulse</b> — Twelve months of GitHub contributions, plus YouTube and X counters that open your profile when clicked.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_settings_island.png" alt="Settings, Island tab, with Island Style set to Top Notch" width="100%" />
      <br />
      <sub><b>Island Style</b> — Switch between <code>Dynamic Island</code> and <code>Top Notch</code> with a live preview in <code>Settings → Island</code>.</sub>
    </td>
  </tr>
</table>

<sub>Every image here is rendered by the app's own drawing code with sample data. The windows inside Exposé are drawn samples.</sub>

**More modules**

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_battery.png" alt="Battery and Bluetooth Device Rings" width="100%" />
      <br />
      <sub><b>Battery &amp; Bluetooth Device Rings</b> — Live laptop battery health, wattage, cycle count, Bluetooth peripheral rings, and 7-day local charge curve.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_qr.png" alt="QR Drop local Wi-Fi file transfer" width="100%" />
      <br />
      <sub><b>QR Drop — Zero-Wire PC ↔ Phone Wi-Fi Transfer</b> — Two-way Send &amp; Receive over local LAN via phone browser with a 128-bit token and 5-minute auto-stop.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_ticker.png" alt="Ticker with 10 vector icons and 5 glass moods" width="100%" />
      <br />
      <sub><b>Ticker — 10 Modern Vector Icons &amp; Glass Moods</b> — Live idle pill banner with 10 monochrome vector glyphs, 5 glass moods, 4 fonts (including Dot Matrix), and quick timers.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_ai.png" alt="ChatGPT Codex 7D and Claude CLI Telemetry" width="100%" />
      <br />
      <sub><b>ChatGPT / Codex 7D &amp; Claude CLI Telemetry</b> — Local token, prompt, tool-call, streak, and 5-hour / weekly quota tracking across 1D–1Y windows.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_weather.png" alt="Atmospheric Weather" width="100%" />
      <br />
      <sub><b>Atmospheric Weather</b> — Dynamic sky renderer, instant <code>°C/°F</code> toggle, UV index, wind, hourly strip, and 7-day thermal bars.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_stats.png" alt="Off-Thread System Stats" width="100%" />
      <br />
      <sub><b>Off-Thread System Stats</b> — CPU/RAM rings, live Network/Disk, CPU history curve, battery cycles, Peak Hours heatmap, and Energy &amp; Load top apps.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_converter.png" alt="Glass Prism Offline File Converter" width="100%" />
      <br />
      <sub><b>Glass Prism Offline File Converter</b> — Batch JPG / PNG / HEIC / PDF conversion with 10–100% quality slider, 4K–1080p scaling, and Strip EXIF.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="site/public/screens/v196_island_screentime.png" alt="Private Local Screen Time" width="100%" />
      <br />
      <sub><b>Private Local Screen Time</b> — On-device Day/Week/Month focus analytics, app switches, categories, and Most Used leaderboard with native Win32 icons.</sub>
    </td>
  </tr>
</table>

---

## Features & Keyboard Shortcuts

**Flagship in `v1.10.0` (Live Activities, Spotlight Files &amp; Open Windows, and Leaner Runtime Memory):**
- **Live Activities (Windows Taskbar Progress):** Downloads, file copies, installers, and terminal jobs from apps that report standard Windows taskbar progress automatically appear as live brushed-platinum progress rings in the Dynamic Island (with completion celebration pop &amp; click-to-focus) and Liquid Glass progress fills on Dock icons — works across all 4 Dock edges and both Floating Pill &amp; Top Notch modes with zero idle overhead.
- **Spotlight Files &amp; Open Windows:** Fast local file search (sub-millisecond measured warm-index queries) across your user folders and recent files (`Enter` to open, `Ctrl+Enter` / right-click / icon to reveal in Explorer) plus live Open Windows switching right inside `Alt+Space` Spotlight — lazy-indexed on fixed local drives with zero startup impact and 5-minute idle release.
- **Leaner Runtime Memory:** Precompiled `alt_tab_3d.hlsl` shaders at build time (eliminating runtime `d3dcompiler_47.dll` residency) plus automatic GPU/CPU icon-cache pruning for closed unpinned apps and idle Start/Spotlight popups.

**Earlier highlights:**
- **Optional Dock Clock Date Display (`v1.9.12` — thanks JPR):** Adds a **Clock Date** toggle (default `Off`) paired beside **Clock** in `Settings → Widgets` (`DOCK ELEMENTS`), displaying stacked Time + localized Date (`Wed, Dec 30` / `12月30日 周三`) on Bottom/Top docks inside the existing `96px` slot and compact `Dec 30` / `12/30` on Left/Right docks (`48px` slot), with automatic midnight redraw and instant EN/中文 switching.
- **Windows 11 Missing Tray Icons, Multi-Script Scoping &amp; External-Only Brightness/Volume Polish (`v1.9.11` — `#9`, `#10`, thanks `@windwingtech`):** Adds targeted `HWND_MESSAGE` `TaskbarCreated` discovery for message-only tray apps skipped by `HWND_BROADCAST`, expands `REG_EXPAND_SZ` / `%ENV%` / 8.3 short paths / NTFS junctions &amp; symlinks cleanly (skipping UNC/network and non-fixed drives to avoid UI stalls), hardens `Shell_NotifyIcon` wire parsing (`NIF_TIP` bounds &amp; zero-HWND protection), preserves multiple distinct tray icons sharing one executable (such as multiple AutoHotkey scripts) with strict per-PID open/wake/quit scoping, and adds `extract_icon` fallback if a registry `IconSnapshot` fails to decode; detects active internal panels via `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)` so laptops in external-only mode route the Control Center brightness slider directly to active external DDC/CI monitor(s), auto-mutes speaker/mic endpoints at `0%`, and adds Windows system volume feedback sound (`PlaySoundW("SystemNotification")`) on output slider release and `180ms`-throttled output scroll-wheel steps.
- **3D Alt+Tab Cinema Wall Redesign, GPU Tile-Glitch Fix &amp; Low-RAM Minimized Previews (`v1.9.10` — thanks Kayden):** Eliminates intermittent green/tiled GPU corruption flashes during `Alt+Tab` by rendering the D3D11 3D pass into an isolated offscreen texture (`SwapDeviceContextState` RAII guard, freed on close = `0 MB` idle) composited in one uninterrupted Direct2D pass (including pre-rendered Liquid Glass pill), removes duplicate per-tick renders, and adds soft ambient + contact shadows, top-lit hairline rims, non-overlapping floor reflections, opaque GPU-drawn minimized cards, cropped screenshot crossfades, crisp `190ms`/`160ms` springs respecting Windows animation settings, and a redesigned bottom info pill with icon well + tabular `N / Total` counter; plus a RAM-only minimized window preview cache (`<= 768 KiB` total, up to `16` WIC-JPEG thumbnails `<= 80 KiB` each, `0` disk / `0` GPU idle) with `(HWND, PID)` matching, `WDA_EXCLUDEFROMCAPTURE` / `WDA_MONITOR` exclusion &amp; revalidation, and immediate clear on disable, Windows session lock/sleep, or app exit.
- **Maximized Window Restore, Chromium Blank-Screen Stability &amp; Tiny Spotlight Math (`v1.9.9` — `#6`, `#7`, `#8`):** Preserves maximized window restore across Dock, Preview, Exposé, Spotlight, System Tray, and Alt+Tab via non-blocking `ShowWindowAsync` + `WPF_RESTORETOMAXIMIZED` without dropping maximize or spawning duplicate launches (thanks `@StraySole`); skips destructive `PrintWindow(PW_RENDERFULLCONTENT)` on Chromium windows in 3D Alt+Tab, waits for WGC teardown before activation, releases DXGI Desktop Duplication while auto-hidden, stops `1.8s` `HWND_TOPMOST` Z-order pulses while hidden, and handles `WM_POWERBROADCAST` display sleep/resume cleanly (thanks `@bvaught-21` &amp; Kayden); formats tiny Spotlight calculator outputs (`< 0.0001`, e.g., `5 / 10000000` → `5e-7`) in compact scientific notation while keeping floating-point noise at `0` (thanks `@fwmu`).
- **AI Usage Redesign &amp; Tray-Resident App Wake Fix (`v1.9.8` — `#5`):** Limits-first Claude &amp; ChatGPT panels with live 5-hour and weekly reset countdowns, exact timezone- and DST-aware local reset dates/times, event-driven `ReadDirectoryChangesW` credential watching (no timer-based credential reads between refreshes), strict per-account salted SHA-256 cache binding, and a click-only Claude **Banked resets** shortcut (`https://claude.ai/settings/usage`); plus native `NIN_SELECT` / left-click tray wake with a `450ms` COM-safe fallback and safe hidden-main-window restore for WeChat 4.x, QQ NT, and Discord — fixing duplicate launches, `open_tray_app()`, and hiding dead `Quit` entries when no visible windows exist.
- **Radial Window Manager (`Ctrl+Alt+W`) &amp; Native Store/MSIX App Launching (`v1.9.7`):** 2-ring Liquid Glass circular snapping wheel at cursor (Center Maximize, Inner 8 halves/quarters, Outer 8 thirds, Center, Prev/Next Monitor, Undo Snap, Minimize) with live translucent desktop snap-zone preview, customizable hotkey (`Ctrl+Alt+W` | `Alt+W` | `Ctrl+Shift+W`) in **Settings → Switcher**, and `0%` idle CPU (`10s` lazy GPU reap); replaces `cmd /c start` with native `ShellExecuteExW` + `IApplicationActivationManager` fallback, self-healing legacy `WindowsApps` / `TaskBar` Store pins (such as Spotify) to `shell:AppsFolder\<AUMID>` and deduplicating Start Menu entries.
- **3-Tier Dynamic Island Bento Home Hub, Island Style &amp; Creator Pulse (`v1.9.6`):** Redesigned `318 DIP` smoked-glass Bento layout with dynamic reflow; live `Island Style` switching (`Dynamic Island` default | `Top Notch` flush bezel with `104×6` idle handle); and opt-in **Creator Pulse** with a 12-month GitHub heatmap plus clickable YouTube &amp; X counter cards.
- **Simplified Chinese (`zh-CN`) Localization Polish (`v1.9.5` — Issue #4):** Refined opacity labels (`不透明度`), unified Dock terminology (`程序坞`), compact battery pill countdowns (`剩 {h}时{m}分` / `剩 {m} 分`), and half-width Keep Awake parenthesis formatting.
- **Lossless Static Wallpaper Picker &amp; ChalzWall Bridge (`Settings → Surface`):** Non-blocking WIC image picker with EXIF auto-rotation (`WICBitmapCacheOnLoad`), `32bppPBGRA` alpha compositing, and atomic transcoding to a lossless 24-bpp BMP for Windows without running a background wallpaper renderer — applying `Fill` | `Fit` | `Center` via native `IDesktopWallpaper::SetPosition` (preserving solid-color, slideshow, and multi-monitor setups), instant Liquid Glass refresh, and 1-click **ChalzWall** live-video companion launch (with `chalzwall.vercel.app` fallback).
- **Embedded UI Localization (i18n) &amp; Simplified Chinese (`v1.9.3`, `zh-CN` — Issue #4):** Compile-time embedded `en.json` and `zh-CN.json` catalogs (**1,074 keys**, exact key &amp; placeholder parity, zero runtime files or network reads, single standalone EXE preserved) with automatic Windows OS language detection (`GetUserDefaultUILanguage()`), instant live switching (**Auto | EN | 中文**) in `Settings → General → SYSTEM` with no restart, authentic `zh-cn` DirectWrite glyph shaping, CJK-aware Ticker width estimation, and full localization across Settings, Dock, App Menu, Start Menu, Spotlight, Dynamic Island (all 8 subviews), Control Center, System Monitor, Clock, Tray, Run, Stack, Exposé, Preview, Clipboard, and toasts.
- **Hide/Show Dock Elements:** Toggle `System Monitor`, `Clock`, `Start Button`, `Search`, `Control Center`, `System Tray`, and `Recycle Bin` in `Settings → Widgets → DOCK ELEMENTS` (plus right-click shortcut on Dock widgets jumping straight to Widgets), cleanly collapsing width/height across all 4 Dock edges with zero orphan dividers or icon overlap.
- **Richer App Right-Click Menu (Dock, Start Menu &amp; Spotlight):** Added `Run as Administrator` (preserving `.lnk` arguments &amp; working directory), `Open File Location` (Explorer `/select`), and `Pin to ChalzDock Start` / `Unpin from ChalzDock Start` across Dock icons, Start Menu tiles, and Spotlight app rows — with cursor-anchored high-DPI clamping, target-scoped pin identity, and atomic config save/rollback.
- **Customizable Dynamic Island Hub &amp; Auto-Reflow:** Per-module visibility toggles in `Settings → Widgets → ISLAND HUB MODULES` (`Stats`, `Screen Time`, `File Converter`, `Alerts`, `Web Search`, `Status Ticker`, `Battery Health`) plus honoring `LIVE WIDGETS` (`Off`/`Dock`) in Hub; auto-reflows into 1–3 compact rows, skips hidden modules on scroll, keeps Dock-only widget clicks working cleanly, and adds an empty-Hub recovery card.
- **Clearer Status Ticker &amp; Native UWP/Store App Icons:** Clarified Status Ticker (`"Custom pill banner"` + non-overlapping `LIVE PREVIEW` caption) and resolved hosted `ApplicationFrameWindow` child `CoreWindow` processes &amp; `shell:AppsFolder\<AUMID>` icons/launch targets so running Store/UWP apps (Settings, Media Player, Photos, etc.) display their real logos on the Dock with bounded `25ms` fallback and automatic icon retry redraw.
- **System Tray Native Context Menus (Windows 11 &amp; 10, Zero DLL Injection):** Right-clicking any System Tray icon now opens the app's real native tray context menu directly via a lightweight local `Shell_TrayWnd` proxy (supporting legacy and `NOTIFYICON_VERSION_4` apps like Discord, Edge, Steam, and Yappity), with a clean Liquid Glass context menu (`Open App`, `Windows Tray Menu`, and 2-step `Quit App`) as automatic fallback — no accidental instant Stop prompts.
- **Floating App Exposé (Multi-Window Dock Click):** Click any Dock icon with 2+ open windows to fan out live zero-copy DWM window previews directly over your wallpaper (`2-up`, `1+2 pyramid`, `2×2`, `2+3 pyramid`, `2×3`) with frosted title pills, hover/selection `×` close, and full keyboard navigation (`Arrows`/`Tab`/`Enter`/`Esc`).
- **Battery 7-Day Curve &amp; BT Rings:** Tracks laptop battery health, voltage, wattage, cycle count, 7-day local charge history, and live Bluetooth device battery rings.
- **QR Drop Wi-Fi Transfer:** Ephemeral two-way PC ↔ Phone file transfer over local Wi-Fi — scan with your phone camera, no app or cable needed.
- **Control Center → Devices:** Displays Bluetooth battery rings alongside live connected status for wired and 2.4 GHz USB peripherals (`TK68`, `X11 Mouse`, `2.4G` receivers).
- **Ticker Vector Icons &amp; Moods:** Upgraded idle pill banner with 10 monochrome vector icons, 5 glass mood tints, 4 fonts, and countdown presets.

<details>
<summary>Complete module &amp; keyboard shortcut reference</summary>

| Capability | Shortcut | Highlights |
| :--- | :--- | :--- |
| **Floating App Exposé** | Left-click multi-window Dock icon | Live zero-copy DWM window grid (`2-up` to `2×3` + `+N more`), frosted `icon + title` pills, hover `×` close, `Arrows`/`Enter`/`Esc` nav |
| **Dynamic Island Bento Hub** | Hover Pill / Scroll | 13 native modules + QR Drop, collapsed pill scroll cycling, clickable toast banners, independent visibility with browser-tab click-through |
| **Control Center → Displays &amp; Devices** | Dock Control Center | Native Win32 DDC/CI per-monitor brightness/contrast/audio, projection modes, Bluetooth battery rings, and connected USB/2.4G peripherals |
| **Follow Display Multi-Monitor Dock** | Cursor Edge | Cursor-edge dock follow across monitors at native per-monitor DPI on a single swapchain + Per-App Dock Notification Badges |
| **Spotlight Files, Open Windows &amp; Commands** | `Alt+Space` | Instant local file search, Open Windows switcher, offline unit/CSS conversions, system actions, web search, and verified `kill <app>` |
| **3D Liquid Glass Alt-Tab Cinema Wall** | `Alt+Tab` | Hardware-accelerated curved D3D11 3D window switcher with live GPU thumbnails and custom tilt/scale/dim/reflections |
| **Liquid Glass Clipboard Manager** | `Ctrl+Alt+V` | 40-item / 8-image in-memory history honoring Windows clipboard exclusion formats, live search, pin/delete, and auto-paste |
| **Radial Window Manager** | `Ctrl+Alt+W` | 2-ring Liquid Glass snapping wheel at cursor (halves, quarters, thirds, center, prev/next monitor, undo, minimize) with live translucent desktop snap-zone preview |
| **DWM Keyboard Window Snapping** | `Ctrl+Alt+Arrows / 1–4 / 0 / Enter` | Flush halves, quadrants, center, and maximize/restore with DWM invisible-border compensation |
| **Screen OCR / Color Picker / Region Snip** | `Ctrl+Alt+O` · `P` · `S` | Offline WinRT OCR text extraction, pixel-accurate HEX/RGB Color Picker, and Region Snip directly to Island Shelf |
| **Privacy, Tray &amp; Self-Updater** | Built-in | Live mic privacy alerts + orange indicator dot + 1-click mute all mics, Win10 native tray support, and 1-click self-updater |

</details>

---

## Known Limitations

- **USB / 2.4 GHz dongle peripherals:** Standard Windows HID does not expose battery `%` for wired or 2.4 GHz USB-dongle mice/keyboards, so Control Center → Devices shows their live connected status without `%` (Bluetooth devices with `DEVPKEY_Bluetooth_Battery` show live `%`).
- **Apple AirPods on Windows:** Windows exposes a single battery reading when supported over HFP; separate left/right/case percentages are not exposed natively.
- **QR Drop local Wi-Fi transfer:** Both devices must share the same local Wi-Fi/LAN; Windows Defender Firewall may prompt once on first session. Local HTTP is unencrypted over LAN and protected by an ephemeral 128-bit URL token with a 5-minute auto-stop.
- **Release signing (`GPL-3.0-only`):** CI builds are unsigned unless code-signing secrets are configured; always verify the official SHA-256 checksum on [GitHub Releases](https://github.com/chals1029/ChalzDock/releases/latest) before running.

---

## Star History

<a href="https://www.star-history.com/?repos=chals1029%2FChalzDock&type=date&legend=top-left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=chals1029/ChalzDock&type=date&theme=dark&legend=top-left" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=chals1029/ChalzDock&type=date&legend=top-left" />
    <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=chals1029/ChalzDock&type=date&legend=top-left" />
  </picture>
</a>

---

## Building from Source & Architecture

```powershell
# Requires Rust (stable MSVC toolchain on Windows 10 / 11)
cargo build --release
```

The standalone release binary is written to `target\release\ChalzDock.exe`.

<details>
<summary>Runtime &amp; worker architecture</summary>

```text
ChalzDock.exe (~4.85 MiB · Single Native Rust EXE)
 ├── --watchdog mode     -> Early branch before UI/mutex · WaitForSingleObject(INFINITE) · Restores Shell_TrayWnd
 └── Main UI thread
      ├── Win32 Event Loop  (DwmFlush VSync -> 55ms Visualizers -> 150ms MsgWait idle sleep)
      ├── DirectComposition (Dock Bar, 13-Module Dynamic Island, D3D11 HLSL .cso Glass, 10s LazyPopup<T> reap)
      ├── Physics Springs   (60/120 Hz cosine magnification + spring convergence)
      └── Off-Thread Workers
           ├── StatsWorker            (PDH / DXGI / ACPI telemetry, 7-day Battery curve, BT & USB Devices)
           ├── QrDropServer           (Ephemeral LAN HTTP Send/Receive, 128-bit token, 5m auto-stop)
           ├── ScreenTimeService      (100% local foreground focus & app categories)
           ├── FileConverter          (Glass Prism batch JPG/PNG/HEIC/PDF + Win10 dynamic PDF DLL)
           ├── AiAnalyticsManager     (Local Codex/ChatGPT & Claude CLI logs + quota bars)
           ├── MultiMonitorController (Win32 DDC/CI per-monitor brightness/contrast/audio + Follow Display)
           └── GSMTC / WASAPI / Shelf (Media priority, per-app audio, 40-item Clipboard, OCR/Snip/Picker)
```

</details>

---

## Privacy & License

- **Local-first &amp; zero telemetry:** See [PRIVACY.md](PRIVACY.md). ChalzDock collects no analytics or crash dumps; network calls occur only for Weather, GitHub update checks (toggleable), AI Quota (when configured), Creator Pulse (opt-in, when configured), user-submitted Web Search, and local LAN QR Drop sessions you start.
- **Release verification (`v1.10.0`):** Tagged releases (`v*`) are compiled on GitHub-hosted `windows-latest` runners via [`.github/workflows/release.yml`](.github/workflows/release.yml).
  - **Official CI Binary (`ChalzDock.exe` — Unsigned `GPL-3.0-only` CI Release):** `~4.85 MiB` — verify the SHA-256 checksum against `SHA256SUMS.txt` on [GitHub Releases `v1.10.0`](https://github.com/chals1029/ChalzDock/releases/tag/v1.10.0).
- **License:** Free and open-source software licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)** — see [LICENSE](LICENSE).
- **Third-Party Assets:** 3D Weather Icons (`assets/weather_icons/*.png`) are sourced/derived from [Microsoft Fluent Emoji](https://github.com/microsoft/fluentui-emoji) under the MIT License — see [assets/weather_icons/LICENSE-MIT.txt](assets/weather_icons/LICENSE-MIT.txt).
