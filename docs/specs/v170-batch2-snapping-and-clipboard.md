# Spec — ChalzDock Batch 2: Window Snapping Hotkeys & Searchable Clipboard Manager (Standard)

**Status:** Approved by Chalz (`2026-12-19`) · **Scope:** `Standard` (`Fixed by Chalz`) · **Target:** Bundles into next release after Batch 1

## Benchmarks Applied
- [window-snapping-and-clipboard-ux.md](../benchmarks/window-snapping-and-clipboard-ux.md) — DWM extended-frame border compensation, UIPI/desktop/non-resizable guards, Windows 11 conflict-free `Ctrl+Alt+*` hotkeys, password-manager clipboard exclusion, bounded RAM image cap, and off-thread focus-restoring `Ctrl+V` auto-paste.
- [storage-cleaner-and-shelf-ux.md](../benchmarks/storage-cleaner-and-shelf-ux.md) & [DESIGN.md](../../DESIGN.md) — `ShelfStore` sequence-number dedupe, clear smoked glass (`16px` radius, `apply_dwm_acrylic(hwnd, cfg.acrylic_backdrop)`), monochrome obsidian + brushed platinum palette, icon-only universal action buttons (`Pin`, `Delete`, `Clear`).
- **UI Skill Routing (Max 2):** `emil-design-eng` (keyboard/focus/popover feel) + `DESIGN.md` (takes priority on any conflict).

---

## Plain-English Sign-Off (For Chalz)

### 2 Features in Batch 2 (`Standard`)

1. **Keyboard Window Snapping Hotkeys (DWM Border-Compensated):**
   - Snap the active foreground window cleanly to its current monitor's work area with zero invisible 7px gaps:
     - **Halves:** `Ctrl+Alt+Left` (Left), `Ctrl+Alt+Right` (Right), `Ctrl+Alt+Up` (Top), `Ctrl+Alt+Down` (Bottom)
     - **Quadrants:** `Ctrl+Alt+1` (Top-Left), `Ctrl+Alt+2` (Top-Right), `Ctrl+Alt+3` (Bottom-Left), `Ctrl+Alt+4` (Bottom-Right)
     - **Center & Maximize:** `Ctrl+Alt+0` (Center `70% × 75%`), `Ctrl+Alt+Enter` (Maximize / Restore toggle)
   - Safely ignores desktop shell windows, ChalzDock's own overlays, non-resizable dialogs, and elevated windows (`ERROR_ACCESS_DENIED` handled cleanly without freezing).
   - Follows ChalzDock's existing **Global Shortcuts** toggle in Settings → General (with automatic conflict reporting).

2. **Searchable Liquid Glass Clipboard Manager (`Ctrl+Alt+V`):**
   - Opens a centered Liquid Glass / Smoked Obsidian popup (`560 × 440px`, matching Spotlight's craft) backed by ChalzDock's existing password-safe `ShelfStore` (expanded to **40** in-memory items, max **8** heavy image entries so RAM stays tiny).
   - **Instant Search & Filters:** Type immediately to search text/file names/dimensions; filter with monochrome pills (`All`, `Text`, `Images`, `Files`, `Pinned`).
   - **Pin, Delete & Clear:** Pinned items stay on top and survive eviction + Clear Unpinned. Row `Pin`, row `Delete`, and header `Clear` buttons are all **icon-only** (`DESIGN.md` Rule #2).
   - **Fast Paste Workflow:** `Enter` (or click) copies the item, closes the popup, restores focus to your previous app, and auto-pastes (`Ctrl+V`). `Ctrl+Enter` copies to clipboard without pasting. `Esc` closes.
   - **100% In-Memory Privacy:** Nothing is written to disk and password-manager formats remain excluded (`PRIVACY.md` stays accurate).

### Key Decisions & Tradeoffs
| Call | Status | Choice |
| :--- | :--- | :--- |
| Scope | `Fixed by Chalz` | `Standard` (full halves + quadrants + center + maximize/restore + dedicated searchable Clipboard popup with auto-paste). |
| Hotkey bindings | `Delegated` | `Ctrl+Alt+V` (Clipboard) and `Ctrl+Alt+Arrows / 1–4 / 0 / Enter` (Snapping) — avoids Windows 11 OS reservations on `Win+V` and `Win+Alt+Up/Down`. |
| Clipboard storage | `Delegated` | **In-memory only** (40 items max, 8 images max, cleared on exit) — zero disk privacy risk, zero `PRIVACY.md` changes, shared live with Dynamic Island Shelf (which keeps showing the top 8 items). |
| Auto-paste implementation | `Delegated` | Capture previous foreground HWND on open; on `Enter`, copy with `ignore_seq`, restore focus, wait ~40ms on a detached worker thread, release held modifiers, and send `Ctrl+V` via `SendInput` (never blocks UI loop; skips auto-paste if previous HWND is invalid/gone). |
| Settings legend | `Delegated` | Add `Clipboard` (`Ctrl+Alt+V`) and `Snap` (`Ctrl+Alt+Arrows`) to the existing `Settings → General` shortcut legend inside the `462px` height budget. |

### Completion Criteria
1. All 10 window snap hotkeys snap normal resizable windows edge-to-edge on single and multi-monitor layouts without affecting desktop/ChalzDock/non-resizable windows.
2. `Ctrl+Alt+V` opens the Clipboard Manager in both **Liquid Glass** and **Smoked Obsidian** themes with live search, filter pills, thumbnails for images, icon-only Pin/Delete/Clear controls, `Enter` auto-paste, and `Ctrl+Enter` copy-only.
3. Dynamic Island's Shelf tab stays intact (capped to top 8 visible items, shared live with `ShelfStore`).
4. `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets` (0 warnings in touched files), `cargo test --workspace`, and cross-vendor Independent Reviewer (`codex / gpt-6.3-astra` `high`, read-only) all pass.

---

## Technical Agent Blueprint (Parallel Non-Overlapping Waves)
- **Wave 1 (Parallel):**
  - **Builder 1 (`codex / gpt-6.3-astra`, `high`):**
    - `src/shell/snap.rs` (new) + `src/shell/mod.rs` (export `pub mod snap;`): `SnapZone` enum (`LeftHalf`, `RightHalf`, `TopHalf`, `BottomHalf`, `TopLeft`, `TopRight`, `BottomLeft`, `BottomRight`, `Center`, `MaximizeToggle`), pure `compute_snap_target_rect(work, zone)` + `compute_compensated_snap_rect(target, win_rect, ext_rect)`, `is_snappable_window(hwnd, own_hwnds)` (rejects desktop/shell/tool/non-resizable/own windows), `snap_window(hwnd, zone, own_hwnds)` + full unit tests.
    - `src/sys/shelf.rs`: Bump `MAX_SHELF_ITEMS` to `40`, add `MAX_SHELF_IMAGE_ITEMS = 8`, add `pub pinned: bool` on `ShelfItem`, add `toggle_pin(id) -> bool`, `clear_unpinned() -> bool`, pin-preserving eviction + image-cap eviction, `ClipboardFilter` + `matches_filter(item, filter, query)` helper + full unit tests.
  - **Builder 2 (`antigravity / gemini-4-hydrogen`, `medium`):**
    - `src/overlays/clipboard.rs` (new) + `src/overlays/mod.rs` (export `pub mod clipboard;`): `ClipboardView` (`560 × 440px`), `ClipboardAction::{PasteItem(u64), CopyItem(u64), TogglePin(u64), RemoveItem(u64), ClearUnpinned}`, search input + backspace/Ctrl+Backspace/Home/End/Up/Down/Enter/Ctrl+Enter/Esc, monochrome filter pills (`All`, `Text`, `Images`, `Files`, `Pinned`), scrollable list with GPU image thumbnails (`thumb_bgra`), icon-only Pin/Delete/Clear buttons (`DESIGN.md`), Liquid Glass + Smoked Obsidian theme support, and layout/filter/hit-test unit tests.
- **Wave 2 (`antigravity / gemini-4-hydrogen`, `medium`):**
  - `src/overlays/settings_popup.rs`: Add `Clipboard` (`Ctrl+Alt+V`) and `Snap` (`Ctrl+Alt+Arrows`) to `shortcut_legend_entries` inside `GENERAL_LEGEND_H` without overflow + unit test assertion.
  - `src/island/mod.rs`: Cap Shelf tab rendering to top 8 items (`shelf_store.items().iter().take(8)`) with pin indicator if pinned, keeping Island layout identical.
  - `src/main.rs`: Delegate `snap_window_half` to `shell::snap`, register `HOTKEY_CLIPBOARD` (`Ctrl+Alt+V`) and 10 `HOTKEY_SNAP_*` hotkeys inside `GLOBAL_SHORTCUT_SPECS` (conflict-checked via `GlobalShortcutState`), create `clip_hwnd` + `LazyPopup<ClipboardView>` (cleaned up on monitor/DPI switch & Escape/deactivate), wire `ClipboardAction` + off-thread focus-restoring `send_ctrl_v_paste(prev_fg)` + unit tests.
- **Wave 3 (`codex / gpt-6.3-astra`, `high`, `access: full-access`, `sandbox: read-only`):** Independent adversarial review of all Batch 2 files.
