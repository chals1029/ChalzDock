# Spec: AI Account Limit (3 Max), Dynamic Island Sizing & ChalzDock Settings App

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md):
  - **WCAG 2.1 SC 1.4.3 / 1.4.11** (W3C): >= 4.5:1 text contrast and >= 3:1 icon/control contrast on dark smoked translucent glass (`alpha 0.78–0.86` scrim + elevated control cards).
  - **Microsoft Fluent 2 Acrylic / Smoked Glass** (Microsoft Learn): Translucent backdrop with readable dark tint and `1px` specular edge highlight.
  - **Apple HIG Settings & Control Center** (Apple Developer): Icon-first rows, 1–2 word labels, live numeric badges, inset grouped cards, continuous drag sliders.
  - **Win32 Per-Monitor DPI Scaling** (Microsoft Learn): Unified `dpi_scale * user_scale` clamped to monitor work area.

---

## Plain-English Sign-Off

### Decisions
- **AI account cap (`Fixed by Chalz`):** Maximum `3` accounts per AI provider (`Antigravity`, `Codex`, `Claude`). Once a provider has 3 accounts, the `+` button stays visible but **dimmed/disabled** (no dead clutter, clear limit cue).
- **Dynamic Island sizing (`Fixed by Chalz`):** Add an Island Size slider (`80%` to `125%`, default `100%`) that cleanly scales the entire Dynamic Island (idle notch, compact pill, expanded panels, icons, and click targets) without blur or overflow.
- **ChalzDock Settings window (`Fixed by Chalz`):** Built-in translucent dark-glass Settings window opened from a button in the Dynamic Island (and a `ChalzDock Settings` Start Menu shortcut + right-click Dock chrome). Icon-first layout with minimal copy — crisp icons + short 1–2 word labels + live values, no long descriptions.
- **Settings icon (`Fixed by Chalz`):** Styled after `chalz-settings-bot.svg` — our ChalzDock mascot subtly holding a bright, prominent platinum settings gear so the gear icon and `"Settings"` text clearly stand out ahead of the mascot.
- **Scope tier (`Delegated` → Standard + draggable window):**
  - Left icon rail with 3 sections: **Dock**, **Island**, **General**.
  - **Dock controls:** Height (`38–64 px`), Corner Radius (`6–22 px`), Bottom Gap (`0–24 px`), Opacity (`35–95%`), Magnify toggle + Max Scale (`1.1x–1.8x`), Smart Auto-Hide toggle, Material toggle (`Smoked Glass` / `Acrylic`).
  - **Island controls:** Show Island toggle, **Island Size (`80–125%`)**, Island Opacity (`45–95%`), Hide in Fullscreen toggle.
  - **General controls:** Start with Windows toggle (syncs `HKCU\...\Run\ChalzDock`), Blur AI Emails toggle, Reset Defaults button, Quit button.
  - Smooth click-and-drag sliders with instant live preview on Dock & Island, plus draggable header bar.
- **Cost / Risk / Maintenance:** Zero extra background processes or RAM overhead (lazy-created Direct2D window inside `ChalzDock.exe`). Single `config.json` with safe backward-compatible defaults (`#[serde(default)]`). Existing saved AI accounts (<= 3 per provider) are preserved untouched.

### Completion Criteria
1. Adding accounts stops at `3` per provider; `+` renders dimmed and non-actionable at 3; unit test proves the cap.
2. Adjusting Island Size (`80%–125%`) resizes the live Dynamic Island smoothly and stays clamped within the screen at any DPI.
3. Clicking the Settings button in the Dynamic Island opens the translucent, high-contrast, icon-first ChalzDock Settings window; dragging any slider updates the Dock/Island live and persists across restart.
4. New mascot-holding-gear icon is generated, visible in the Settings window header and `ChalzDock Settings` Start Menu shortcut (launching `--settings` opens the running window).
5. `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo build --release --workspace` pass with real pasted output, followed by cross-vendor Codex read-only review and live desktop screenshot verification.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`src/ai/store.rs`** (Backend/Core):
   - Change `MAX_SLOTS_PER_PROVIDER` from `12` to `3`.
   - Keep `get_slots` safe (never delete user data on disk, cap new creation at `MAX_SLOTS_PER_PROVIDER`).
   - Add unit test verifying `create_slot` allows up to 3 total slots (`default` + 2 extra) and rejects a 4th.
2. **`src/config.rs`** (Backend/Core):
   - Add `pub dynamic_island_scale: f32` (default `1.0`, clamped `0.80..=1.25`) to `AppConfig`.
   - Add `AppConfig::clamped(&self)` / helper clamping all numeric ranges safely on load.
   - Add unit test for default + deserializing legacy `config.json` without `dynamic_island_scale`.
3. **`assets/chalzdock-settings-icon.png` & `assets/chalzdock-settings.ico`** (Image Generator / Build Asset):
   - Generate crisp icon modeled on `D:\ChalzBot\landing\assets\chalz-settings-bot.svg`: dark squircle, subtle Chalz mascot holding a large bright platinum gear in foreground so gear reads first at small sizes; convert to multi-size `.ico` for Start Menu shortcut and embed PNG via `include_bytes!` for Settings header.
4. **`src/overlays/settings_popup.rs`** & **`src/overlays/mod.rs`** (UI — Antigravity only):
   - New `SettingsWindowView` (`SETTINGS_W = 580`, `SETTINGS_H = 420`) rendered with Direct2D smoked glass (`draw_smoked_glass` + optional DWM acrylic via `enable_acrylic_backdrop`), inset grouped cards, WCAG-compliant text/icon contrast.
   - Header (`48px`, draggable via `WM_NCHITTEST` / custom drag delta): embedded mascot-gear icon, `"ChalzDock Settings"` title, close `×`.
   - Left icon rail (`124px`): `Dock`, `Island`, `General` buttons with crisp Direct2D vector glyphs + 1-word label.
   - Right pane: icon-first rows with capsule sliders supporting `on_mouse_down` / `on_mouse_move` (active slider drag capture) / `on_mouse_up`, pill toggles, and bottom Reset/Quit actions.
   - Emits `SettingsAction` enum applied live in `main.rs`.
5. **`src/island/mod.rs`** (UI — Antigravity only):
   - Import `MAX_SLOTS_PER_PROVIDER`; dim/disable `+` button (and omit its `HitBox`) when `slots.len() >= MAX_SLOTS_PER_PROVIDER`; update unit test for 3-account window.
   - Add `IslandAction::OpenAppSettings` and a clean icon-first `"Customize"` / gear button on the Island Settings page (both Quick & App tabs or top header bar) that opens the full ChalzDock Settings window.
   - Support dynamic resizing via `DynamicIslandView::set_scale(&mut self, gfx, hwnd, scale)` (updating surface + DPR cleanly).
6. **`src/main.rs`** (Integration):
   - Register custom Win32 message `ChalzDock_OpenSettings` so launching `ChalzDock.exe --settings` wakes the running instance and opens the Settings window (instead of exiting silently on single-instance mutex).
   - Compute `island_scale = fitted_popup_scale(ISLAND_HOST_W, ISLAND_HOST_H, dpi_scale * cfg.dynamic_island_scale, screen_w, screen_h)` and apply dynamically when `dynamic_island_scale` changes (updating `HIT_STATE`, `island_hwnd` size/position, `island_view`, and hit region).
   - Wire `LazyPopup<SettingsWindowView>`, its `settings_wnd_proc` (supporting pointer drag, titlebar window drag, Escape to close, live `AppConfig` mutations + save, and Windows Startup registry toggle `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\ChalzDock`).
   - Update toast string in `AddAiAccount` to `format!("Up to {} accounts per provider", MAX_SLOTS_PER_PROVIDER)`.
   - Create/update Start Menu shortcut `ChalzDock Settings.lnk` pointing to `ChalzDock.exe --settings` with `assets\chalzdock-settings.ico`.
