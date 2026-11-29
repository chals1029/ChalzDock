# Spec: Dynamic Island Unified Shelf (Standard)

## Benchmarks Applied
- [storage-cleaner-and-shelf-ux.md](../benchmarks/storage-cleaner-and-shelf-ux.md) & [DESIGN.md](../../DESIGN.md):
  - **Unified Notch Surface (`Fixed by Chalz` — Option A):** Combines automatic `Ctrl+C` clipboard capture (text + images) and drag-and-drop file staging inside one **Shelf** tab on the existing Dynamic Island (`420px` expanded width).
  - **Auto-Expand on Drag Hover + Zero Focus Theft:** External file drags over the Island pill expand it cleanly onto the **Shelf** page without stealing focus from Explorer or the active app.
  - **Monochrome Obsidian + Platinum Craft:** Clear item cards with file-type / image-thumbnail / text-snippet previews, 1-click Copy or Open, and icon-only remove (`×`) / clear-all (`🗑`) actions.

---

## Plain-English Sign-Off

### Decisions
- **Placement (`Fixed by Chalz`):** 8th tab (**Shelf**) in the Dynamic Island page switcher bar (icon-only tray/shelf glyph matching existing Media, Weather, Timer, QuickSettings, Antigravity, Codex, Claude tabs).
- **Tier (`Fixed by Chalz` — `Standard`):**
  1. **Auto Clipboard Capture (`Ctrl+C`):** Passively records recent copied **text** snippets and **images/screenshots** (`CF_UNICODETEXT` + `CF_DIB`) in memory (no passwords/self-write loops; deduplicated).
  2. **Drag-and-Drop File Staging:** Drag 1 or more files from Explorer onto the Dynamic Island pill (auto-expands to **Shelf** on hover) or directly onto the open Shelf to pin quick-access file cards.
  3. **Direct 1-Click Actions:**
     - **Text clip:** Click row to re-copy full text back to clipboard (`Copied` subtle feedback).
     - **Image clip:** Displays thumbnail preview; click to re-copy full image back to clipboard.
     - **File item:** Shows real file/folder icon + name + size; click to open/reveal in Explorer (or copy path).
     - **Clean Up:** Icon-only remove (`×`) per row and icon-only Clear All button.
  4. **In-Memory Cap:** Keeps up to `8` recent/staged items per session cleanly without disk bloat.
- **Cost / Risk / Maintenance:** Uses native Win32 `AddClipboardFormatListener` (`WM_CLIPBOARDUPDATE`) and OLE `IDropTarget` (`Win32_System_Ole` feature in existing `windows = "0.58"` crate — zero new external dependencies). Self-write guard avoids infinite copy loops.

### Completion Criteria
1. Copying text (`Ctrl+C`) or taking a screenshot/image copy automatically adds a deduplicated item to the Island **Shelf** tab (max `8` items) without stealing focus.
2. Dragging files from Windows Explorer over the collapsed Island pill auto-expands onto **Shelf** and dropping stages the file cards with icons/names; clicking Copy/Open or Remove/Clear All works smoothly.
3. Expanded Island page switcher holds all 8 tabs cleanly inside `420px` width without overlapping or clipping.
4. `cargo check --workspace --tests`, `cargo test --workspace`, and `cargo build --release --workspace` pass with real output, verified by Codex read-only review and live desktop screenshots.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`Cargo.toml`** & **`src/sys/shelf.rs`** (NEW) + **`src/sys/mod.rs`** (Core — Codex `gpt-6.2-sol`):
   - Enable `"Win32_System_Ole"` on `windows` crate in `Cargo.toml` for `OleInitialize` + `RegisterDragDrop` / `IDropTarget` (and check `Win32_System_DataExchange` coverage for `AddClipboardFormatListener`, `GetClipboardSequenceNumber`, `IsClipboardFormatAvailable`, `CF_DIB`).
   - `pub const MAX_SHELF_ITEMS: usize = 8;`
   - `pub enum ShelfKind { Text { preview: String, full: String }, Image { width: u32, height: u32, dib_bytes: Vec<u8>, thumb_bgra: Vec<u8>, thumb_w: u32, thumb_h: u32 }, File { path: String, name: String, size_bytes: u64, is_dir: bool, icon: Option<RawIcon> } }`
   - `pub struct ShelfItem { pub id: u64, pub kind: ShelfKind, pub hash: u64, pub captured_label: String }`
   - `pub struct ShelfStore`: push/dedup/LRU-cap `MAX_SHELF_ITEMS`, `remove(id)`, `clear()`, self-write sequence guard (`ignore_next_seq: Option<u32>`), clipboard read (`CF_UNICODETEXT` / `CF_DIB` -> `BGRA` scaled thumbnail) + clipboard write (`set_clipboard_text` / `set_clipboard_dib`).
   - Win32 `IDropTarget` COM implementation parsing `CF_HDROP` via `DragQueryFileW`, emitting `DragEnter` (auto-expand shelf), `DragLeave`, and `Drop(Vec<PathBuf>)`.
   - Pure unit tests: deduplication order, `MAX_SHELF_ITEMS` (`8`) cap eviction, text truncation/normalization, self-write guard suppression, and image thumbnail downscale sizing.
2. **`src/island/mod.rs`** (UI — Antigravity `gemini-4-neon`):
   - Add `IslandPage::Shelf` as 8th page (`ALL: [IslandPage; 8]`), update switcher icon drawing (crisp layered shelf/tray vector glyph) and unit test count (`8`).
   - Add `IslandAction`: `ShelfActivateItem(u64)`, `ShelfRemoveItem(u64)`, `ShelfClearAll`, plus drag-hover helper (`expand_to_shelf_for_drag()` / `collapse_after_drag_leave_if_auto()`).
   - Cache up to 8 GPU `ID2D1Bitmap1` thumbnails/file icons keyed by `ShelfItem::id` inside `IslandView`.
   - Render `Shelf` expanded page (`EXPANDED_W = 420.0`, `WIDGET_EXPANDED_H = 302.0` or `322.0`):
     - Compact header (`Shelf`, item counter `N/8`, icon-only Clear All button) + empty-state drop hint (`Drop files or copy text/images`) + compact scrollable/stacked list of item cards (icon/thumb + 1-line title + meta badge + icon-only `×` remove).
3. **`src/main.rs`** (Integration — Codex `gpt-6.2-sol`):
   - Register `AddClipboardFormatListener(island_hwnd)` + `OleInitialize` + `RegisterDragDrop(island_hwnd, drop_target)`.
   - Handle `WM_CLIPBOARDUPDATE` -> `ShelfStore::capture_from_clipboard()`, push `UiEvent::IslandDirty`.
   - Handle drag-enter/drop callbacks -> auto-expand Island to `IslandPage::Shelf` on drag-hover, add dropped files on drop (plus subtle Island confirmation toast if dropped while collapsed).
   - Handle `ShelfActivateItem` (write text/DIB back to clipboard or `ShellExecuteW` open/reveal file without stealing dock state), `ShelfRemoveItem`, and `ShelfClearAll`.
