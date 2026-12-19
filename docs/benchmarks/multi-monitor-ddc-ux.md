# Multi-Monitor DDC/CI & Display Control UX Benchmarks

Applied to ChalzDock's centralized Multi-Monitor Control Center (`src/sys/monitors.rs`, `src/overlays/audio_popup.rs`).

## 1. Windows Display Enumeration & Hardware Control (Win32)
- **Topology & friendly names:** Pair `EnumDisplayMonitors` + `QueryDisplayConfig` / `DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME)` so external monitors show real hardware names (e.g., `"LG ULTRAGEAR"`, `"DELL U2723QE"`) instead of opaque `"\\.\DISPLAY2"`. *Source: Microsoft Learn — `QueryDisplayConfig`, `DISPLAYCONFIG_TARGET_DEVICE_NAME`.*
- **Internal laptop panels:** Keep existing `\\.\LCD` IOCTL (`IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS`) + WMI fallback (`src/sys/brightness.rs`) for `DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL` / `LVDS` / `DISPLAYPORT_EMBEDDED` panels because laptop eDP panels do not expose external DDC/CI. *Source: Microsoft Learn — Monitor Configuration API.*
- **External monitors (DDC/CI via `dxva2.dll`):** Use `GetNumberOfPhysicalMonitorsFromHMONITOR` / `GetPhysicalMonitorsFromHMONITOR` + `DestroyPhysicalMonitors` (strict RAII cleanup so physical monitor handles never leak) with:
  - **Brightness:** `GetMonitorBrightness` / `SetMonitorBrightness` (MCCS VCP `0x10`)
  - **Contrast:** `GetMonitorContrast` / `SetMonitorContrast` (MCCS VCP `0x12`)
  - **Monitor Speaker Volume:** `GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature` (MCCS VCP `0x62`, gated on successful probe so monitors without built-in speakers hide the volume row cleanly)
  - *Source: VESA Monitor Control Command Set (MCCS) v2.2a; Microsoft Learn — High-Level & Low-Level Monitor Configuration API.*
- **Display projection mode (`Extend / Duplicate / Primary Only / Second Only`):** Use `SetDisplayConfig(0, None, 0, None, SDC_APPLY | SDC_TOPOLOGY_*)` (`SDC_TOPOLOGY_EXTEND`, `SDC_TOPOLOGY_CLONE`, `SDC_TOPOLOGY_INTERNAL`, `SDC_TOPOLOGY_EXTERNAL`) directly via Win32 (`user32`) — zero PowerShell or `DisplaySwitch.exe` flash! *Source: Microsoft Learn — `SetDisplayConfig`.*

## 2. Threading, Latency & Reliability Budgets
- **Never call DDC/CI on the UI thread:** I2C/DDC transactions routinely take `40–120 ms` per call and can stall up to `1 s` on waking USB-C/HDMI hubs. All probe/read/write calls MUST run on a dedicated background worker thread with per-monitor latest-value coalescing (`120 ms` debounce during slider drag, instant optimistic UI feedback). *Source: Monitorian / Twinkle Tray engineering architecture.*
- **Graceful unsupported-DDC fallback:** Some external monitors disable DDC/CI in their OSD menu or sit behind non-compliant DisplayLink/USB-C adapters. Detect failure cleanly per display, keep the display card visible with a concise `"DDC/CI off"` muted pill, and never crash or freeze other displays.
- **Hot-plug refresh:** Re-enumerate displays cleanly on `WM_DISPLAYCHANGE` and when opening Control Center (throttled), destroying old physical monitor handles before creating new ones.

## 3. Desktop Control Center UX & Layout (`DESIGN.md` + macOS / Monitorian)
- **Zero clutter on single-monitor laptops:** Keep the main Control Center `Controls` view clean; show a compact chevron (`>`) on the `Display` row (or a `Displays` entry in the top segmented bar `[Controls | Displays | Devices]`) so single-monitor users keep 1-drag brightness while multi-monitor users jump directly into every screen from one panel.
- **Sync All Brightness (`Link` icon toggle):** Follows Monitorian & Twinkle Tray's proven ergonomic pattern — when enabled, dragging any monitor's brightness slider (or the main Control Center brightness slider) adjusts all DDC/CI + laptop displays together in lockstep.
- **Monochrome Obsidian + Brushed Platinum (`DESIGN.md`):** Slim `4px` slider rails, `14px` circular thumbs, icon-only action buttons (e.g., Link/Sync icon, Refresh icon, Display mode icons — never verbose text walls), tabular `%` readouts, and strict fit inside `768p` scaled work areas with smooth wheel scrolling if >2 monitors are attached.
