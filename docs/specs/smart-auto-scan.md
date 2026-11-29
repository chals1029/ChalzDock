# Spec: Smart Auto-Scan & Dock Auto-Pin (Standard)

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) & [DESIGN.md](../../DESIGN.md):
  - **Monochrome Obsidian + Brushed Platinum UI:** Frosted dark glass, zero neon cyan/green slop, bespoke mascot-holding-icon emblem for the new `Auto-Scan` sidebar tab, icon-only universal action buttons (`↺` Undo).
  - **Direct Manipulation & Safety (Apple HIG / Nielsen Heuristics — User Control & Freedom):** Preview up to 10 matched apps with toggleable checkboxes, clear **Merge** vs **Replace** apply actions, and 1-click **Undo** right after applying so replacing or bulk-pinning is always reversible.
  - **Non-Blocking Scanning:** All filesystem/shortcut/icon extraction runs off the UI thread so Settings and Dock remain 60fps responsive.

---

## Plain-English Sign-Off

### Decisions
- **Max cap (`Fixed by Chalz`):** Hard maximum of `10` apps per scan result / auto-pin batch so the dock never bloats.
- **Dual flow (`Fixed by Chalz`):** Supports BOTH:
  - **Quick Pin (1-click):** Scans selected categories and immediately merges up to 10 top matching installed apps into the dock.
  - **Scan & Review:** Scans selected categories, shows up to 10 matched installed apps (with their real app icons + category tags + toggleable checkboxes), then lets you **Merge** (adds checked apps alongside existing pins without duplicates) or **Replace** (replaces pinned dock apps with the checked set).
- **1-Click Undo (`Standard`):** Snapshots the previous pinned dock list in memory before any Quick Pin, Merge, or Replace so a single click on the Undo icon (`↺`) restores your exact previous dock instantly.
- **Categories (6 selectable chips):**
  1. **AI** (ChatGPT, Claude, Cursor, Antigravity, Zeron, Ollama, LM Studio, Perplexity, Windsurf, Copilot, Jan, etc.)
  2. **Education** (Notion, Obsidian, Anki, OneNote, Word, PowerPoint, Excel, Wolfram, GeoGebra, Zotero, Mendeley, Duolingo, Goodnotes, Acrobat/PDF readers, etc.)
  3. **Dev** (VS Code, Visual Studio, JetBrains IDEs, Windows Terminal, GitHub Desktop, Docker, Postman, Insomnia, Figma Dev, Sublime, Zed, etc.)
  4. **Creative** (Figma, Photoshop, Premiere, After Effects, Illustrator, Blender, CapCut, DaVinci Resolve, OBS, Audacity, GIMP, Canva, Krita, etc.)
  5. **Comms** (Discord, Slack, Teams, Telegram, WhatsApp, Messenger, Zoom, Mail/Outlook, Thunderbird, etc.)
  6. **Gaming** (Steam, Epic Games, Riot/Valorant, Battle.net, Xbox, EA, Ubisoft, GeForce/NVIDIA, Prism/Minecraft, etc.)
- **Brand Icon (`DESIGN.md`):** New bespoke `chalzdock-icon-scan.png` (Chalz mascot holding a bright platinum radar/spark-scan lens) matching the exact 4-icon Settings suite (`Dock`, `Island`, `Surface`, `Scan`, `General`).
- **Cost / Risk / Maintenance:** Zero new Cargo crates. Reuses existing Start Menu `.lnk` discovery (`ProgramData` + `APPDATA` + Desktop shortcuts + UWP Store packages via existing WinRT/shell helpers), `extract_icon`, and atomic `save_pinned_apps`. Existing dock pins are never lost unless the user clicks **Replace** (and even then, Undo restores them in 1 click).

### Completion Criteria
1. Selecting 1+ categories and clicking **Scan** finds real installed apps on this PC (capped at 10, deduplicated, ranked by match priority) with extracted icons and working checkboxes.
2. **Quick Pin** immediately merges up to 10 matching apps into the live Dock; **Merge** adds only checked apps; **Replace** swaps pinned apps for the checked set; **Undo** restores the exact prior pinned dock immediately and saves atomically.
3. New bespoke `chalzdock-icon-scan.png` mascot emblem renders cleanly in the `Auto-Scan` sidebar tab and page header within `SETTINGS_H` bounds (`DESIGN.md` monochrome-platinum compliance, icon-only Undo button).
4. `cargo check --workspace --tests`, `cargo test --workspace`, `cargo build --release --workspace` pass with real pasted output, plus cross-vendor Codex read-only review and live desktop screenshot verification.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`assets/chalzdock-icon-scan.png`** (`image-generator`):
   - Matching dark-graphite squircle mascot emblem holding a bright luminous platinum radar/scanner reticle with soft sky-cyan scan arc.
2. **`src/shell/scanner.rs`** (NEW) & **`src/shell/mod.rs`** (Core — Codex `gpt-6.2-sol`):
   - `pub const MAX_SCAN_RESULTS: usize = 10;`
   - `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)] pub enum ScanCategory { Ai, Education, Dev, Creative, Comms, Gaming }` with `ALL`, `label()`.
   - `#[derive(Debug, Clone)] pub struct ScannedApp { pub id: String, pub name: String, pub category: ScanCategory, pub target: String, pub exe_path: String, pub icon: Option<RawIcon>, pub already_pinned: bool }`
   - Curated keyword/rule table per `ScanCategory` (high-precision exact/token matching with negative filters excluding uninstallers, updaters, crash reporters, SDK tools, and ChalzDock itself!).
   - Scans Start Menu Programs (`ProgramData` + `APPDATA`), User Desktop `.lnk` shortcuts, and installed Microsoft Store apps (e.g. ChatGPT, OneNote, Whiteboard, Spotify, WhatsApp via `PowerShell` or registry `PackageRepository` / `AppModel` — prefer fast native Win32 filesystem + `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages` or `Start Apps` without slow shells!).
   - Deduplicates by normalized name/target, ranks best matches first (balancing evenly across multiple selected categories when >1 category is picked so 1 category doesn't starve the others!), caps at `MAX_SCAN_RESULTS` (`10`), extracts `32px` icons via `extract_icon`, and builds `DockAppItem` records for pinning (`build_dock_item_from_scan`).
   - Background `AppScannerService` (`start()`, `request_scan(categories, quick_pin: bool, pinned_keys)`, `poll_result() -> Option<ScanBatch>`) so scanning never blocks the UI thread!
   - Pure unit tests: category matching accuracy, negative filtering (uninstallers/updaters/ChalzDock excluded), multi-category balanced selection capped at `10`, deduplication, merge vs replace + undo list logic.
3. **`src/overlays/settings_popup.rs`** (UI — Antigravity `gemini-4-neon`):
   - Add 5th sidebar tab `SettingsTab::Scan` (`"Scan"`, positioned right above `General`) with embedded `include_bytes!("../../assets/chalzdock-icon-scan.png")`.
   - Extend `SettingsAction` with:
     - `TriggerAutoScan { categories: Vec<ScanCategory>, quick_pin: bool }`
     - `ApplyScannedApps { targets: Vec<String>, replace: bool }` (or indices/IDs of checked `ScannedApp`s)
     - `UndoAutoScan`
   - Pass scan state slice (`&ScanUiState`: `scanning: bool`, `results: &[ScannedApp]`, `can_undo: bool`, `status_note: Option<&str>`) into `SettingsWindowView::render(...)` (and cache GPU `ID2D1Bitmap1` icons for up to 10 results via `load_bitmap_from_bgra` when scan version changes!).
   - Layout inside `660×476` (`CONTENT_X..638`, `y: 56..464`):
     - Compact **Category Chip Grid** (2 rows × 3 monochrome platinum toggle pills: `AI`, `Education`, `Dev`, `Creative`, `Comms`, `Gaming`) + action bar (`Scan`, `Quick Pin`, and icon-only `↺` Undo button when `can_undo`).
     - **Results Preview Card** (2-column × 5-row compact grid = up to 10 apps cleanly visible with ZERO scrolling needed! Each cell shows checkbox + `18×18` app icon + truncated app name + subtle category/pinned dot).
     - Bottom apply bar (when results present): `Merge (N)` primary platinum pill + `Replace` secondary pill.
   - Update layout-bounds unit test for all 5 tabs (`<= SETTINGS_H - 12.0`).
4. **`src/main.rs`** (Integration — Codex `gpt-6.2-sol`):
   - Start `AppScannerService`, keep `scan_ui_state` + `undo_pinned_backup: Option<Vec<DockAppItem>>`.
   - Handle `TriggerAutoScan` (dispatches async scan), poll completed scan batches (if `quick_pin`, immediately backup + merge up to 10 apps into `pinned_apps`, call `save_pinned_apps`, refresh `dock_view` + `catalog`, set `can_undo = true`; else populate preview list in Settings!).
   - Handle `ApplyScannedApps` (backup current `pinned_apps`, apply Merge or Replace cleanly via `save_pinned_apps`, refresh `dock_view` + `catalog`, set `can_undo = true`).
   - Handle `UndoAutoScan` (restore `undo_pinned_backup`, `save_pinned_apps`, refresh `dock_view` + `catalog`, clear `can_undo`).
