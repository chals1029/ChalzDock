<div align="center">

<img src="assets/chalzdock-logo.png" alt="ChalzDock Logo" width="128" height="128" />

# ChalzDock

**Hardware-accelerated macOS-inspired Dock & Dynamic Island for Windows 10 / 11 — written in pure Rust.**

*v1.4.0 · Free & Open Source (GPL-3.0) · Windows x64 · Zero Runtime Dependencies*

</div>

---

## Overview

ChalzDock replaces sluggish web-wrapped Windows docks with a single **2.95 MiB (`3,091,968` bytes)** native executable rendered directly on **Direct3D 11 HLSL**, **Direct2D**, **DirectComposition**, and **DirectWrite**.

It delivers **4-Edge Dock positioning** (`Bottom`, `Left`, `Right`, `Top`), **DockDoor-Style Live 60fps Window Preview Controls** (Always-on-Top Pin, flush Snap Left/Right, Minimize, Close), **Colorful Customizable Dock Stacks** (visual icon & color picker + custom `.ico`/`.png` icons), **Offline Screen Text Extractor / OCR (`Ctrl+Alt+O`)**, **Keep-Awake / Caffeine Mode (`30m` / `1h` / `∞`)**, **1-Click Audio Output Quick-Switcher** in the Dynamic Island Music tab, **Dedicated-Thread Win-Key Hook & Fullscreen/Gaming Solo-`Win` Blocker**, **Liquid Glass Color Picker (`Ctrl+Alt+P`)**, **Instant Region Snip → Dynamic Island Shelf (`Ctrl+Alt+S`)**, **Do Not Disturb / Focus Mode**, **Smart Windows Update button + pending-update badge** (`Update & Restart` / `Update & Shut Down`), **Global Shortcuts Suite** (`Win+A` & `Ctrl+Alt+C` Control Center, `Ctrl+Alt+M` Monitor, `Ctrl+Alt+T` Clock, `Ctrl+Alt+I` Island, `Ctrl+Alt+,` Settings), signature **Liquid Lift & Pulse** app-launch animations, **precompiled D3D11 HLSL Liquid Glass** across Control Center, System Monitor/Storage, and Settings, plus a **Glanceable Liquid Glass Dynamic Island** (floating Clock + Weather + Awake/DND idle pill, Alcove-style Brightness/Caps/Num Lock/Bluetooth/Charging/OCR/Awake HUDs, Media + Output Drawer, Notifications History + native toast suppression, Instant Web Search, Clipboard & Drag-Drop Shelf, Customizable City Weather, AI Quota, Focus Timer, and 1-click Settings gear) — all without Electron, Chromium, WebView2, or .NET.

<div align="center">
  <img src="assets/chalzdock-icon-dock.png" alt="Dock" width="64" />&nbsp;&nbsp;
  <img src="assets/chalzdock-icon-island.png" alt="Dynamic Island" width="64" />&nbsp;&nbsp;
  <img src="assets/chalzdock-icon-appearance.png" alt="Smoked Glass & Acrylic" width="64" />&nbsp;&nbsp;
  <img src="assets/chalzdock-icon-scan.png" alt="Smart Auto Scan" width="64" />&nbsp;&nbsp;
  <img src="assets/chalzdock-settings-icon.png" alt="Settings" width="64" />
</div>

---

## Measured Footprint & Architecture Comparison

Sampled on Windows 11 (`ChalzDock.exe`, release build; memory rows from historical `0.1.0` `Get-Process PrivateMemorySize64` sample — current `v1.4.0` with native HLSL Liquid Glass runs ~48–64 MB cold idle / ~2.1 MB watchdog — binary size & idle pacing reflect `v1.4.0`):

| Area | `ChalzDock.exe` (Local Windows 11 Sample) | `--watchdog` Child Process | .NET / WPF Architecture (Illustrative) | Electron / JS Architecture (Illustrative) |
| :--- | :--- | :--- | :--- | :--- |
| **Private Memory (5s Cold Idle)** | **35.87 MB** (`PrivateMemorySize64`) | **1.81 MB** | Managed CLR heap (~60–90 MB typical) | Multi-process Chromium (~150–300+ MB typical) |
| **Private Memory (Active Popups)** | **51.55 MB** (`PrivateMemorySize64`) | **1.71 MB** | Retained visual tree | Persistent Chromium renderer |
| **Executable Binary** | **2.95 MiB (`3,091,968` B, 1 EXE)** | Built into `ChalzDock.exe` | App + external .NET desktop runtime | App + bundled Chromium + Node.js runtime |
| **Idle Event Pacing** | **150 ms `MsgWaitForMultipleObjects`** | **Kernel `INFINITE` process wait** | Framework dispatcher ticks | Blink / Node event loop |

*Note: ChalzDock figures reflect a single-machine PowerShell `PrivateMemorySize64` sample (`working set` varies with Windows memory management); .NET/WPF and Electron entries describe typical architectural footprints rather than third-party benchmark runs.*

---

## How ChalzDock Stays Fast & Low-Memory

1. **Pure Win32 + DirectComposition (`src/gfx/dcomp.rs`):** Renders directly into per-pixel alpha DirectComposition swapchains (`WS_EX_NOREDIRECTIONBITMAP`) with no browser DOM, JS bridge, or GC pauses.
2. **10s Lazy GPU Surface Reaping (`LazyPopup` in `src/main.rs`):** Popup windows (Start, Spotlight, Audio, Clock, Stats/Storage, Tray, Settings) allocate GPU swapchains on first open and release them after **10 seconds closed** (sampled every **2 seconds**).
3. **Adaptive Pacing Loop (`DwmFlush` → `55ms` → `150ms`):** Locks to `DwmFlush` VSync only during active springs or drags, steps down to `55ms` (~18 fps) for media visualizers, and drops to `150ms` `MsgWaitForMultipleObjects` deep idle sleep when static.
4. **Fullscreen Game-Mode Guard (`src/shell/taskbar.rs`):** Detects true fullscreen apps/games and suppresses non-critical animations and notification overlays so GPU frames stay untouched.
5. **Single-EXE Self-Hosted Watchdog (`--watchdog`):** `ChalzDock.exe` spawns a `~1.8 MB` private-memory child watchdog blocked in kernel `INFINITE` wait; if the main process ever crashes or is killed, the native Windows taskbar restores immediately.
6. **Non-Blocking Background Workers:** GSMTC media polling (prioritizing actively playing sessions across Apple Music, Spotify, and browsers), WASAPI audio meters, DXGI/PDH hardware stats, weather caching, and storage scanning run off the UI thread.

---

## Architecture

```text
ChalzDock.exe
 ├── --watchdog mode     → Early branch before UI/mutex · WaitForSingleObject · Restores Shell_TrayWnd on crash
 └── Main UI thread
      ├── Win32 Event Loop  (Adaptive VSync / 150ms idle MsgWait)
      ├── DirectComposition (Dock Bar, Morphing Dynamic Island, LazyPopups)
      ├── Physics Springs   (Cosine-falloff magnification + spring convergence)
      └── Background Pollers
           ├── sys/media.rs         (GSMTC multi-session -> active Playing priority)
           ├── sys/audio.rs         (WASAPI per-app volume + endpoints)
           ├── sys/shelf.rs         (Clipboard + OLE drag/drop staging)
           ├── sys/storage.rs       (User-triggered safe cache scan & clean)
           └── sys/notifications.rs (Windows Toast listener -> Island banner)
```

---

## Build from Source

```powershell
# Requires Rust (stable MSVC toolchain on Windows 10 / 11)
cargo build --release
```

The standalone release binary is written to `target\release\ChalzDock.exe`.

---

## Privacy & Verification

- **Local-first & zero telemetry:** See [PRIVACY.md](PRIVACY.md). ChalzDock collects no analytics or crash dumps; network calls occur only for Weather, GitHub update checks (toggleable), AI Quota (when signed in or reading local CLI credentials), and user-submitted Web Search.
- **Reproducible CI builds:** Tagged releases (`v*`) are built on GitHub-hosted `windows-latest` runners via [`.github/workflows/release.yml`](.github/workflows/release.yml) with SHA-256 checksums published on [GitHub Releases](https://github.com/chals1029/ChalzDock/releases).

---

## License

ChalzDock is free and open-source software licensed under the **GNU General Public License v3.0 (`GPL-3.0-only`)**.

See [LICENSE](LICENSE) for the full text. You are free to use, study, modify, and redistribute ChalzDock, provided any distributed modifications are also released under GPL-3.0.
