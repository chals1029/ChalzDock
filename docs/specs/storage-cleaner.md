# Spec: Visual Storage & 1-Click Cache Cleaner (Standard)

## Benchmarks Applied
- [storage-cleaner-and-shelf-ux.md](../benchmarks/storage-cleaner-and-shelf-ux.md) & [DESIGN.md](../../DESIGN.md):
  - **Strict Safe Allowlist:** Only scans/deletes regenerable caches (User Temp, Explorer Thumbnails, Browser Cache, Dev Cache, Recycle Bin) — never user cookies, logins, bookmarks, or OS system directories.
  - **Graceful Lock Tolerance:** Silently skips files locked by running apps and reports exact reclaimed bytes via a Dynamic Island toast (`Freed X MB`).
  - **Clear Smoked Glass Match:** Lives inside **System Monitor** (`368x496`) behind a header segmented switcher (`Monitor | Storage`), matching clear smoked glass (`cfg.dock_opacity`, `16px` radius, silver `1px` rim, platinum `#E4E4E7` highlights, and icon-only Refresh / Clean actions).

---

## Plain-English Sign-Off

### Decisions
- **Placement (`Fixed by Chalz`):** Integrated directly into **System Monitor** via a compact `Monitor | Storage` segmented toggle in the header (no extra dock icon or new popup window).
- **Tier (`Fixed by Chalz` — `Standard`):**
  1. **Drive Usage Bars:** Enumerates fixed local drives (`C:\`, `D:\`, etc.) showing a crisp segmented capacity bar, free space (`XX GB free`), and percentage used.
  2. **5 Safe Cache Categories (Toggleable Checkboxes):**
     - **Windows Temp** (`%TEMP%` files/subfolders)
     - **Thumbnails** (`%LOCALAPPDATA%\Microsoft\Windows\Explorer\thumbcache_*.db`)
     - **Browser Cache** (Chrome, Edge, Brave, Firefox disk/GPU/code cache folders only — zero cookies/sessions touched)
     - **Dev Cache** (`npm-cache`, `pip\cache`, `.cargo\registry\cache`)
     - **Recycle Bin** (Windows Shell `SHQueryRecycleBinW` / `SHEmptyRecycleBinW`)
  3. **1-Click Clean + Island Toast:** Toggle individual categories on/off, hit **Clean**, and immediately see the Dynamic Island toast report exact space freed (`Freed 428 MB`) while categories auto-refresh.
- **Cost / Risk / Maintenance:** Zero new Cargo crates (uses existing `Win32_Storage_FileSystem` & `Win32_UI_Shell`). Off-thread background scan prevents UI lag; locked files in active apps are safely skipped.

### Completion Criteria
1. Clicking **Storage** in System Monitor shows real fixed drives (`C:\`, `D:\`, etc.) with accurate total/used/free numbers and proportional visual bars within `368x496`.
2. Safe cache categories scan off-thread without hitching the UI, show exact byte sizes, and toggle cleanly.
3. Clicking **Clean** removes only checked safe allowlist caches, handles locked files without crashing, refreshes drive/cache metrics, and triggers a Dynamic Island toast showing freed space.
4. `cargo check --workspace --tests`, `cargo test --workspace`, and `cargo build --release --workspace` pass with real output, verified by Codex read-only review and live screenshot inspection.

---

## Technical Section (Agent Reference)

### File Ownership Plan
1. **`src/sys/storage.rs`** (NEW) & **`src/sys/mod.rs`** (Core — Codex `gpt-6.2-sol`):
   - `pub enum CacheCategory { WindowsTemp, Thumbnails, BrowserCache, DevCache, RecycleBin }` with `ALL`, `label()`, `subtitle()`.
   - `pub struct DriveUsage { pub letter: String, pub label: String, pub total_bytes: u64, pub free_bytes: u64 }` via `GetLogicalDrives` + `GetDriveTypeW` (`DRIVE_FIXED`) + `GetDiskFreeSpaceExW` + `GetVolumeInformationW`.
   - `pub struct CacheCategoryInfo { pub category: CacheCategory, pub bytes: u64, pub item_count: u32 }`
   - `pub struct StorageSnapshot { pub drives: Vec<DriveUsage>, pub categories: Vec<CacheCategoryInfo>, pub total_reclaimable: u64, pub scanning: bool, pub cleaning: bool, pub last_freed_bytes: Option<u64> }`
   - Background `StorageService` (`start()`, `request_scan()`, `request_clean(categories: Vec<CacheCategory>)`, `poll() -> Option<StorageEvent>`).
   - Pure unit tests: safe path allowlist guards (rejecting cookies/profiles/root paths), byte formatting helpers (`format_bytes`), category aggregation, and skipped-locked-file tallying.
2. **`src/overlays/stats_popup.rs`** (UI — Antigravity `gemini-4-neon`):
   - Add `StatsTab { Monitor, Storage }` state + segmented header pill (`Monitor | Storage`) in `y: 0..42` header (keep `Up ...` readout unobtrusive in Monitor view or compact subtitle).
   - Add `StatsAction`: `SelectTab(StatsTab)`, `RefreshStorage`, `ToggleCacheCategory(CacheCategory)`, `CleanSelectedCaches`.
   - Render `Storage` view inside `368x496`:
     - **Drives Card:** Up to 3 visible drive rows with monochrome/semantic fullness bar + `XX / YY GB` and `ZZ GB free`.
     - **Reclaimable Caches Card:** 5 toggleable rows (`Windows Temp`, `Thumbnails`, `Browser Cache`, `Dev Cache`, `Recycle Bin`) with live size badges (`412 MB`).
     - **Footer Bar:** Reclaim summary (`Total X MB`), icon-only Refresh (`↻`), and **Clean (X MB)** platinum action button.
   - Update layout bounds test verifying zero overflow in both `Monitor` and `Storage` tabs.
3. **`src/main.rs`** (Integration — Codex `gpt-6.2-sol`):
   - Wire `StorageService`, request scan when opening System Monitor or switching to `Storage` tab, handle `StatsAction::RefreshStorage` / `CleanSelectedCaches` / `ToggleCacheCategory`, and show `IslandToast` on clean completion (`Freed X MB`).
