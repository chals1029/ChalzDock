# ChalzDock v1.7.0 Addendum Spec — Glass Prism Studio Converter & Island Message Ticker

**Scope Tier:** `Standard` (`Fixed by Chalz`)  
**Target Delivery:** 1 verified batch (Wave 1 Backend → Wave 2 UI & Integration → Cross-Vendor Independent Review)

---

## Plain-English Sign-Off Section (For Chalz)

### What You're Getting
Two **100% original ChalzDock designs** (zero copied artwork or layouts from any third-party notch app) built natively in Direct2D / DirectWrite on Smoked Obsidian & Liquid Glass:

1. **ChalzDock Glass Prism Studio (File Converter Redesign — `660 × 380 DIP`):**
   - **Left — Original Refractive Prism Drop Chamber:** A translucent obsidian-and-platinum geometric prism suspended over subtle refraction rings (our own ChalzDock visual signature — no isometric toaster/hardware copy). Dropping or adding files illuminates the prism, shows `IN → OUT` format badges (`JPG` / `PNG` / `HEIC` / `PDF`), and displays a live **Total Saved** counter (e.g. `Saved 12.4 MB`).
   - **Right — Precision Controls & Multi-File Batch Queue:**
     - **Quality Slider (`10%–100%`):** Smooth tactile `4px` brushed-platinum slider with live `%` readout (dimmed for lossless `PNG`).
     - **Size Presets:** `Orig` | `4K` | `2K` | `1080p` monochrome platinum segmented pills.
     - **Strip Metadata Toggle:** Removes EXIF/camera/GPS metadata on export (enabled cleanly via fresh WIC pixel-buffer encoding; optional toggle right beside Size).
     - **Batch Queue List:** Drop or `+` add multiple images/PDFs (capped at `12` files per batch for safety), showing each file's extension badge, filename, live `before → after` size + emerald **`-XX%` saved pill** once converted, icon-only Reveal (`🔍` / folder) and Remove (`×`) buttons.
     - **Custom Output Folder:** Defaults to `Downloads`; click the folder selector pill to pick any local save folder (persisted in `AppConfig`).

2. **ChalzDock Island Message Ticker (Idle Pill Banner + Dedicated Hub View — `660 × 340 DIP`):**
   - **On the Collapsed Idle Pill:** When active, displays your custom message directly inside the floating `30 DIP` pill (keeping Smoked Obsidian / Liquid Glass styling — NOT copying green LED hardware!) with an optional compact live countdown chip (`04:32`) on the right and an icon-only stop/clear trigger on hover/click.
   - **Dedicated `Ticker` Tile on Home Hub:** Opens a clean original ChalzDock editor:
     - **Live Idle Pill Preview** at the top reflecting your exact text, font, motion, and timer in real time.
     - **Message Input** (up to `80` chars) + one-click quick preset chips (`Focus mode`, `On a call`, `Back in 5`, `Deep work`).
     - **Customizable Font Picker (4 styles):**
       1. **`Clean Sans`** (Segoe UI Variable / crisp modern platinum)
       2. **`Mono`** (Cascadia Mono / Consolas technical developer readout)
       3. **`Editorial`** (Georgia / Cambria refined serif)
       4. **`Dot Matrix`** (custom procedural Direct2D micro-dot bitmap font — original platinum-glass dots with soft rim glow, optional choice alongside the 3 clean fonts!)
     - **Customizable Timer:** `5m` | `15m` | `30m` | `1h` | `∞` presets + `−` / `+` fine-adjust steppers (`1–240` min) so you can set any exact duration; auto-clears cleanly when the countdown reaches `00:00`.
     - **Motion Toggle:** `Marquee` (smooth 60 Hz seamless loop) vs `Static` (centered steady pill — zero idle GPU cost!).
     - Persists your preferred font, motion, and default duration in `AppConfig`.

### Key Decisions & Tradeoffs
| Call | Status | Notes |
| :--- | :--- | :--- |
| Original ChalzDock designs (Glass Prism Studio + Platinum Glass Ticker, zero third-party UI copying) | `Fixed by Chalz` | Honors `DESIGN.md` monochrome obsidian-platinum DNA; subtle semantic emerald only for `-XX%` savings badges. |
| Dedicated `Ticker` tile on Home Hub | `Fixed by Chalz` | Keeps Focus Timer and Message Ticker distinct and one-click accessible. |
| Standard scope in 1 verified batch | `Fixed by Chalz` | Full batch queue, slider, metadata strip, custom folder, 4 fonts, custom timer, marquee/static. |
| Strip Metadata works by encoding fresh pixel frames (never copying source EXIF/XMP/IPTC metadata blocks) | `Delegated` | Clean, zero-dependency, reliable across JPG/PNG/HEIC/PDF; when Strip Metadata is OFF, source WIC metadata is preserved where encoder supports it. |
| Batch queue capped at `12` files / `50 MB` each; custom folder validated local-only (no UNC/reparse points) | `Delegated` | Prevents OOM and keeps zero-network privacy intact. |
| `Static` ticker sleeps at idle cadence; `Marquee` runs smooth animation only while Ticker is visible & unhidden | `Delegated` | Protects ChalzDock's low idle CPU/GPU budget. |

### Completion Criteria
- Passes `cargo check --workspace --tests`, `cargo clippy --workspace --all-targets` (0 warnings in touched files), `cargo test --workspace -- --test-threads=4`, and cross-vendor Independent Review (`codex / gpt-6.3-astra` `high`, `sandbox: read-only`) with `VERDICT: PASS`.
- Both Smoked Obsidian and Liquid Glass themes render legibly with icon-only universal action buttons (Active Project Rule #2).
- Existing `600` tests remain green plus new unit tests for batch conversion, metadata stripping, continuous quality `10..=100`, custom folder validation, Ticker countdown/auto-expiry, font/motion config persistence, and marquee math.

---

## Benchmarks Applied
- [windows-glass-settings-ux.md](../benchmarks/windows-glass-settings-ux.md) — Smoked Obsidian & Liquid Glass surfaces, slim `4px` brushed-platinum sliders, live miniature previews, icon-first controls.
- [island-hub-telemetry-and-converter-ux.md](../benchmarks/island-hub-telemetry-and-converter-ux.md) — Off-thread WIC/WinRT PDF conversion, collision-safe output naming, local-path & reparse-point safety, idle animation/polling budgets.

## Skill Routing (UI & Motion)
- `emil-design-eng` (tactile slider drag polish, crisp hover/press states) + `animate` (smooth 60 Hz prism refraction & seamless marquee loop with idle-sleep gating).
- **Precedence:** `AGENTS.md` + `DESIGN.md` > `animate` > `emil-design-eng`.

---

## Agent Technical Architecture Section

### Wave 1 — Backend & Config (`codex / gpt-6.3-astra` `high`)
**Exclusive Files:** `src/config.rs`, `src/sys/converter.rs`
1. **`src/config.rs`:**
   - Add `TickerFont`: `CleanSans`, `Mono`, `Editorial`, `DotMatrix` (`ALL`, `label()`).
   - Add `TickerMotion`: `Marquee`, `Static` (`ALL`, `label()`).
   - Add `#[serde(default)]` fields on `AppConfig`:
     - `pub converter_output_dir: Option<String>` (None = system Downloads)
     - `pub ticker_font: TickerFont` (default `CleanSans`)
     - `pub ticker_motion: TickerMotion` (default `Marquee`)
     - `pub ticker_default_mins: u32` (default `15`, clamped `1..=240` in `clamp_in_place`)
   - Add serde round-trip + legacy JSON + clamping unit tests.
2. **`src/sys/converter.rs`:**
   - Extend `ConvertScale`: `Original`, `Max4K` (`3840`), `Max2K` (`2560`), `Max1080p` (`1920`) (`ALL`, `label()`).
   - Replace discrete 3-level quality with continuous `quality_pct: u8` (`10..=100`, clamped, default `80`).
   - Add `strip_metadata: bool` and `output_dir: Option<PathBuf>` to `ConvertRequest` (plus `ConvertBatchRequest { items: Vec<PathBuf>, format, quality_pct, scale, strip_metadata, output_dir }` capped at `MAX_BATCH_FILES = 12`).
   - Implement `ConvertItemResult { source_path: PathBuf, file_name: String, input_bytes: u64, output_paths: Vec<PathBuf>, output_bytes: u64, saved_pct: i32, error: Option<String> }` and `ConvertBatchSnapshot { working: bool, current_index: usize, total: usize, items: Vec<ConvertItemResult>, total_input_bytes: u64, total_output_bytes: u64, summary: Option<String>, error: Option<String> }`.
   - Validate `output_dir` strictly local (reject UNC/reparse points via root-to-leaf ancestor check; fall back/error clearly if invalid).
   - When `strip_metadata == false`, preserve safe source EXIF/metadata on WIC-to-WIC where supported; when `strip_metadata == true`, encode strictly from clean pixel buffer (zero source EXIF/XMP/IPTC copied).
   - Keep `FileConverter` off-thread, non-blocking, with `submit_batch`, `cancel`/reset, `version()`, and `snapshot_batch()`.
   - Add unit tests: continuous quality clamping, `4K`/`2K`/`1080p` scaling dimensions, batch conversion (`2+` files) computing `saved_pct` & total saved bytes, `>12` file cap, local output_dir validation (rejecting UNC), and strip-metadata behavior.

### Wave 2 — UI & Integration (`antigravity / gemini-4-neon` `high`)
**Exclusive Files:** `src/island/converter_view.rs`, `src/island/ticker_view.rs` (new), `src/island/mod.rs`, `src/main.rs`
1. **Glass Prism Studio (`src/island/converter_view.rs`):**
   - Original 2-column Bento layout (`660 × 380 DIP`):
     - Left (`~235 DIP`): Animated **ChalzDock Glass Prism Drop Chamber** (layered polygonal crystal facets + soft refraction arcs pulsing subtly during drag-hover or conversion, interactive 4-format selector chips `JPG | PNG | HEIC | PDF` docked along the chamber base, live `Saved X.X MB` pill at top-right of chamber).
     - Right (`~390 DIP`): Tactile `4px` brushed-platinum **Quality slider** (`10%–100%`, drag + click support), **Size** segmented row (`Orig | 4K | 2K | 1080p`) + **Strip EXIF** toggle pill, scrollable **Batch Queue** (showing file extension pill, name, `1.5 MB → 195 KB`, emerald `-87%` badge, icon-only Reveal & Remove buttons), and footer row with **Save Folder** picker chip + icon-only `+` Add button + primary **Convert** button.
   - Multi-file drag-and-drop onto the Island's Convert zone appends all convertible dropped files (up to `12`) into the batch queue!
2. **Island Message Ticker (`src/island/ticker_view.rs` + Idle Pill in `src/island/mod.rs`):**
   - Add `IslandPage::Ticker` + Hub tile (clean balanced Hub grid for all 11 modules — e.g., 4×3 grid with compact live summary tile or 11 crisp tiles, verified zero clipping inside `680 × 460` host!).
   - Build `TickerView` (`660 × 340 DIP`) with:
     - Live miniature Idle Pill preview at top (renders exact current text, chosen font including custom Direct2D `DotMatrix` 5×7 dot-grid renderer, and countdown preview!).
     - Editable message input box (reuses existing `island_keyboard_input_active` + `WM_CHAR`/`WM_KEYDOWN` focus machinery cleanly!) + 4 quick-preset chips (`Focus mode`, `On a call`, `Back in 5`, `Deep work`).
     - Font segmented selector (`Clean Sans` | `Mono` | `Editorial` | `Dot Matrix`).
     - Timer preset row (`5m` | `15m` | `30m` | `1h` | `∞`) + icon-only `−` / `+` fine steppers + `Marquee` / `Static` motion toggle + Start / Stop button.
   - **Idle Pill Rendering (`src/island/mod.rs`):**
     - When a Ticker message is active (and no toast or drag is overriding): Idle Pill displays the Ticker text in the chosen font (scrolling smoothly with seamless wrap & edge fade mask in `Marquee` mode, or centered in `Static` mode) + compact `MM:SS` countdown pill on the right when timed!
     - Auto-clears cleanly when countdown expires (requesting 1 final redraw + returning to normal Idle Pill).
     - Clicking the active Ticker Idle Pill expands directly to `IslandPage::Ticker` (or Home Hub) so the user can edit/stop it in one click!
3. **Main Loop (`src/main.rs`):**
   - Wire `IslandAction`s for batch conversion, custom output folder picker (`IFileOpenDialog` `FOS_PICKFOLDERS` non-blocking matching existing folder picker pattern!), multi-file drop append, Ticker keyboard focus, and Ticker config persistence (`ticker_font`, `ticker_motion`, `ticker_default_mins`, `converter_output_dir`).
   - Ensure `Marquee` animation ticks at 60 Hz ONLY when Ticker is active, `Marquee` is selected, Island is collapsed (or Ticker preview is open), and Island is visible (never burning CPU while hidden or in `Static` mode!).

### Final Gate
- Cross-vendor Independent Review (`codex / gpt-6.3-astra` `high`, `access: full-access`, `sandbox: read-only`) → fix any findings → `VERDICT: PASS`.
