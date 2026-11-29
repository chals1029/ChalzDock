# Benchmark Sheet: Visual Storage Cleaner & Dynamic Island Shelf UX

## 1. Safe Windows Cache Cleanup (Storage Sense / CleanMyMac X / TreeSize)
- **Strict Explicit Allowlist Only:** Automated cleanup must ONLY target known regenerable cache directories (`%TEMP%`, Windows Explorer thumbnail DBs `thumbcache_*.db`, browser disk `Cache`/`Code Cache`/`GPUCache` folders, dev package caches like `npm-cache`/`pip\cache`/`.cargo\registry\cache`, and Windows Recycle Bin via `SHEmptyRecycleBinW`).
- **Never Touch User State or OS Core:** Never delete browser cookies, saved passwords, bookmarks, active profiles, `%APPDATA%` app preferences, `WinSxS`, `Windows.old`, or running executables.
- **Graceful Lock Tolerance:** Windows actively holds file locks on some temp/thumbnail/browser files. Skip `ERROR_SHARING_VIOLATION` / permission errors silently and report only actually reclaimed bytes (`freed_bytes`) instead of failing the cleanup run.
- **Off-Thread Scanning & Reclaim Transparency:** Compute drive usage (`GetDiskFreeSpaceExW`) and directory sizes on a background worker thread so the `System Monitor` window stays 60fps. Show both the drive bar (`Used / Total GB`) and per-category byte counts before/after cleaning.

## 2. Dynamic Island Clipboard & File Shelf Ergonomics (Dropover / Yoink / Windows Win+V)
- **Zero-Friction Capture:** Listen to OS clipboard changes (`AddClipboardFormatListener` -> `WM_CLIPBOARDUPDATE`) without polling, and accept file drops onto the Dynamic Island (`IDropTarget` + `CF_HDROP`) with automatic hover-expand onto the Shelf tab during drag-over.
- **Self-Write Loop Prevention & Deduplication:** Track self-initiated clipboard writes (via clipboard sequence numbers or guard flags) and deduplicate consecutive identical text/image/file entries so clicking an item on the Shelf to re-copy does not create duplicate spam entries.
- **Bounded In-Memory Cap (`8` items max):** Keep the Shelf tight (`8` most recent entries in memory, scaled bitmap thumbnails for image clips) so memory stays minimal and every item fits cleanly inside the expanded Island viewport (`420px` wide) with 1-click Copy/Open and icon-only Remove/Clear buttons.
- **No Focus Theft (`WS_EX_NOACTIVATE`):** Clicking a clip to copy or dropping files onto the notch must never steal foreground focus from the user's active window.
