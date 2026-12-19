# Spec — Centralized Multi-Monitor Control Center (Standard)

**Status:** Pending Chalz Sign-Off · **Scope:** `Standard` (`Fixed by Chalz`)

## Benchmarks Applied
- [multi-monitor-ddc-ux.md](../benchmarks/multi-monitor-ddc-ux.md) — Win32 `QueryDisplayConfig` / `SetDisplayConfig`, `dxva2.dll` DDC/CI (`0x10` Brightness, `0x12` Contrast, `0x62` Monitor Speaker Volume), off-thread coalescing, Monitorian/Twinkle Tray Sync-All UX.
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) & [DESIGN.md](../../DESIGN.md) — Clear smoked / Liquid Glass surfaces, monochrome obsidian + brushed platinum palette, icon-only universal actions, `768p` scaled fit.

---

## Plain-English Sign-Off (For Chalz)

### What You Get
- **Centralized `Displays` tab in Control Center:** Control Center's top pill switcher expands cleanly from `[Controls | Devices]` to **`[Controls | Displays | Devices]`** (plus clicking the Display chevron on `Controls` jumps straight to `Displays`). You can control **every connected monitor** from whichever screen you're currently on — no need to move your mouse to another monitor.
- **Per-Monitor Controls (auto-detected with real monitor names):**
  - **Brightness slider** (`0–100%`) — works on built-in laptop screens (`\\.\LCD` / WMI) AND external monitors (via hardware **DDC/CI**).
  - **Contrast slider** (`0–100%`) — shown automatically for DDC/CI monitors that support it.
  - **Monitor Speaker Volume slider** (`0–100%`) — shown automatically if the monitor exposes DDC/CI speaker volume (`VCP 0x62`).
  - **Graceful fallback badge (`DDC/CI Off`):** If an external monitor or dock blocks DDC/CI, it stays listed with a clean muted badge and never freezes or errors out.
- **Sync All Brightness toggle (Link icon):** Turn on to move every supported monitor's brightness together from any slider (including the main `Controls` Brightness slider). Persists in `config.json`.
- **Display Mode selector (4 icon+short-label segments):** Instant 1-click **`Extend` · `Duplicate` · `PC Only` · `2nd Only`** (uses native Win32 `SetDisplayConfig`, only enabled when 2+ displays are connected).
- **Audio stays centralized:** All output/input switching, master/mic volume & mute, and per-app volume mixer remain right in Control Center (`Controls` & `Devices` tabs) with zero regression.

### Key Decisions & Tradeoffs
| Call | Status | Choice |
| :--- | :--- | :--- |
| Entry point in Control Center | `Delegated` | Add **`Displays`** as a 3rd top tab (`Controls · Displays · Devices`) + chevron on the main Display slider, keeping the main `Controls` view clean on 1-monitor laptops. |
| External monitor control backend | `Fixed by Chalz` | Native Win32 `dxva2.dll` DDC/CI on a background thread (`120 ms` drag debounce) — zero external dependencies, zero UI thread freezes. |
| Unsupported DDC/CI monitors | `Delegated` | Show a clean `"DDC/CI Off"` status pill instead of software gamma hacks that can wash out color profiles/HDR. |
| Display mode switching | `Delegated` | Native `SetDisplayConfig` (`Extend / Duplicate / PC Only / 2nd Only`) — instant, no Windows toast/shell flicker. |

### Known Constraints / Risks
- **Hardware dependency:** External monitor Brightness, Contrast, and Monitor Speaker Volume require DDC/CI enabled in the monitor's OSD menu and supported by the cable/GPU/dock.
- **Local testing caveat:** This dev laptop currently has 1 built-in panel unless a 2nd monitor is plugged in — all DDC/CI math, handle lifecycle, coalescing, layout, and `SetDisplayConfig` flag mapping will be thoroughly unit-tested, while physical 2-monitor DDC/CI verification requires testing with an external display attached.

### Completion Criteria
1. Single-monitor laptops see their real panel name, brightness slider, and disabled multi-display mode hint with zero visual clutter.
2. Multi-monitor setups list every connected display with real hardware names, live Brightness / Contrast / Speaker Volume sliders (per capability), Sync All Brightness toggle, and working `Extend / Duplicate / PC Only / 2nd Only` buttons.
3. Zero UI thread blocking during DDC/CI discovery or rapid slider dragging; zero `PHYSICAL_MONITOR` handle leaks.
4. `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets` (`0` warnings in touched files), `cargo test --workspace`, and Independent Reviewer (`codex / gpt-6.3-astra` `high`, read-only) all pass.

---

## Technical Agent Blueprint
- **`Cargo.toml`:** Add `"Win32_Devices_Display"` to `windows` crate features.
- **`src/config.rs`:** Add `#[serde(default)] pub sync_display_brightness: bool` (default `false`, persisted & reset cleanly).
- **`src/sys/monitors.rs` (new module):**
  - `MonitorCapability` & `MonitorSnapshot` (`id`, `name`, `is_primary`, `is_internal`, `ddc_supported`, `brightness: Option<u8>`, `contrast: Option<u8>`, `speaker_volume: Option<u8>`).
  - `DisplayTopology`: `Extend`, `Clone`, `InternalOnly`, `ExternalOnly`.
  - `MultiMonitorController`: background worker thread with `mpsc` command channel, `Arc<Mutex<Vec<MonitorSnapshot>>>` + `AtomicU64` version counter, `EnumDisplayMonitors` + `QueryDisplayConfig` friendly names, internal panel bridged cleanly with `BrightnessController`, external panels via RAII `PhysicalMonitorsGuard` (`GetPhysicalMonitorsFromHMONITOR` / `DestroyPhysicalMonitors`, `GetMonitorBrightness`/`SetMonitorBrightness`, `GetMonitorContrast`/`SetMonitorContrast`, `GetVCPFeatureAndVCPFeatureReply(0x62)`/`SetVCPFeature(0x62)`), `120 ms` per-monitor coalescing debounce, `set_topology(DisplayTopology)` via `SetDisplayConfig`.
- **`src/overlays/audio_popup.rs`:**
  - Upgrade `AudioTab` to 3 segments (`Controls`, `Displays`, `Devices`) with updated 3-slot `GlassTabs` traveling lens math (`tab_lens_x` `0.0 / 1.0 / 2.0`).
  - Add `Displays` tab renderer: `DISPLAY MODE` 4-way selector, header `Sync` icon-only toggle + `Refresh` icon-only button, scrollable per-monitor glass cards (name + Primary badge + Brightness/Contrast/Speaker Volume sliders or `DDC/CI Off` pill).
  - Add `DragTarget::MonitorBrightness(usize)`, `DragTarget::MonitorContrast(usize)`, `DragTarget::MonitorSpeaker(usize)` + `AudioAction::{SetMonitorBrightness, SetMonitorContrast, SetMonitorSpeakerVolume, ToggleSyncDisplayBrightness, SetDisplayTopology, RefreshDisplays}`.
  - Clicking the chevron on the main `Controls` Brightness row jumps straight to `AudioTab::Displays`.
- **`src/main.rs`:**
  - Instantiate `MultiMonitorController`, trigger refresh on `WM_DISPLAYCHANGE` and when Control Center opens, wire all new `AudioAction` arms (including synced brightness fan-out when `cfg.sync_display_brightness` is ON!), and pass `&[MonitorSnapshot]` + current topology into `audio_view.render(...)`.
