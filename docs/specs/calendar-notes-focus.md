# Spec: Calendar Notes Click-to-Focus, Typing Indicator & Frosted Contrast (Standard)

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) & [DESIGN.md](../../DESIGN.md):
  - **Real Frosted Glass + WCAG Contrast:** Pair Calendar's translucent outer glass (`cfg.dock_opacity.clamp(0.32, 0.86)`) with Windows 11 DWM Acrylic blur (`apply_dwm_acrylic(hwnd, true)`), smoked obsidian wells behind tiles/notes/input, and brushed-platinum accents (`#E4E4E7`) so it matches ChalzDock's transparent theme while remaining readable over sunlit wallpapers.
  - **Input Focus & Caret Affordance (Apple HIG / WCAG Focus Visible):** Interactive text fields must respond immediately to pointer click (`WM_LBUTTONDOWN` / `WM_LBUTTONUP`), take Win32 keyboard focus (`SetForegroundWindow`), display a clear focus border, and show a live text cursor (`|`) when focused.

---

## Plain-English Sign-Off

### Decisions
- **Click-to-focus `"Add note..."` (`Fixed by Chalz`):** Clicking the `"Add note..."` box activates `note_focused`, highlights the input pill with a crisp focus border, and displays a visible blinking cursor (`|`) even before the first letter is typed.
- **Reliable keyboard focus:** Clicking inside the Calendar popup (or opening it from the Dock) cleanly activates Win32 keyboard focus (`SetForegroundWindow` + focus state), so typing immediately enters text into `"Add note..."`.
- **Keyboard convenience:** Pressing `Enter` or clicking `+` adds the note; pressing `Escape` closes the popup cleanly. Clicking anywhere else inside the popup (e.g., a calendar date) leaves `"Add note..."` cleanly unfocused unless clicked again, while still allowing direct typing if focused.
- **Frosted Calendar backdrop (`DESIGN.md` — `Standard`):** Always enable real Windows 11 DWM Acrylic blur on `clock_hwnd` with a readable frosted dark scrim (`alpha >= 0.74`) and boosted ink contrast for muted dates, `"No notes yet"`, and `"Add note..."` over bright wallpapers (consistent with our redesigned Settings window).
- **Cost / Risk / Maintenance:** Small localized changes in `src/overlays/clock_popup.rs` and `src/main.rs`. Existing notes persistence (`calendar_notes.json`) and popup scaling stay untouched.

### Completion Criteria
1. Clicking `"Add note..."` visibly focuses the input (focus ring + blinking `|` caret) and typing works immediately without extra clicks.
2. Text and input placeholders on Calendar remain crisp and easy to read over sunlit wallpapers thanks to real Windows 11 frosted Acrylic blur.
3. `cargo check --workspace --tests`, `cargo test --workspace`, `cargo build --release --workspace` pass, plus cross-vendor Codex read-only review and live desktop screenshot verification.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`src/overlays/clock_popup.rs`**:
   - Add `CalAction::FocusInput` and `CalAction::BlurInput` (or handle input click explicitly) + `input_focused: bool` (initialized `true` on open/reset or set on click; specifically start `false` or `true`? Wait: if `reset_to_today` sets `input_focused = false` vs `true` — wait: if someone opens the calendar and clicks `"Add note..."`, clicking turns `input_focused = true`! Even better: start `input_focused = true` OR activate on click + focus? Wait: if `"Add note..."` shows a subtle `"Click to type"` vs blinking caret immediately ONLY when focused, or auto-focused on open? Wait — starting `input_focused = false` until clicked gives a clear click transition, OR auto-focusing `"Add note..."` on open *also* shows the caret immediately AND clicking focuses/keeps it focused! Let's check: when Chalz clicked `"Add note..."`, there was *no* caret anywhere. Auto-focusing `input_focused = true` on open when keyboard focus succeeds—OR better, always `input_focused = true` when clicking `input_r`, and on open `reset_to_today()` sets `input_focused = true` so the blinking caret `|` is immediately visible right inside `"Add note..."`, AND clicking anywhere outside blurs it (`false`), clicking `input_r` sets `input_focused = true`!).
   - Also keep `render()` displaying:
     - When `self.input_focused`: bright crisp focus ring (`(0.28, 0.74, 1.0, 0.65)` or platinum highlight) + live blinking `|` caret (blink period `530ms` driven by `GetTickCount64` or `Instant`!) right before `"Add note..."` when empty (or after `self.draft` tail when non-empty).
     - When `!self.input_focused`: clean unfocused pill border (`rgba(255,255,255,0.16)`), brighter readable placeholder (`0.72` alpha).
   - Enable always-on DWM Acrylic (`apply_dwm_acrylic(hwnd, true)`) with `radius = 10.0` matching `DWMWCP_ROUND`, and enforce minimum readable scrim `alpha = cfg.dock_opacity.clamp(0.74, 0.90)` so `"No notes yet"` and muted calendar dates stay legible over bright wallpapers.
   - Add `pub fn set_focused(&mut self, focused: bool)` and unit test verifying `CalAction::FocusInput` toggles `input_focused` and typing updates `draft`.
2. **`src/main.rs`**:
   - On `UiEvent::ClockClick(x, y)` (or `WM_LBUTTONDOWN` on `clock_hwnd`): call `let _ = SetForegroundWindow(clock_hwnd);` so Win32 always routes keyboard `WM_CHAR` / `WM_KEYDOWN` to `clock_hwnd` when clicked!
   - Also allow `ToggleClockPopup` to pass `AllowSetForegroundWindow` + `SetForegroundWindow(clock_hwnd)` reliably, keep `apply_dwm_acrylic(clock_hwnd, true)` when `ToggleAcrylic`/`ResetDefaults` runs, and ensure the `Clock` popup re-renders gently at ~2Hz (or `500ms`) only while visible and `input_focused` so the caret blinks smoothly without wasting CPU when closed!
