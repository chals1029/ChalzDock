export const WINDOWS_RELEASE = {
  version: 'v1.10.0',
  sizeLabel: '4.85 MiB',
  sizeBytes: '~5.08 MB',
  sha256: 'Verify via GitHub SHA256SUMS.txt',
  sha256Short: 'CI SHA256SUMS',
  downloadUrl: 'https://github.com/chals1029/ChalzDock/releases/latest/download/ChalzDock.exe',
  fileName: 'ChalzDock.exe',
  repoUrl: 'https://github.com/chals1029/ChalzDock',
  releaseUrl: 'https://github.com/chals1029/ChalzDock/releases/tag/v1.10.0',
  releasesUrl: 'https://github.com/chals1029/ChalzDock/releases',
  privacyUrl: 'https://github.com/chals1029/ChalzDock/blob/main/PRIVACY.md',
  licenseUrl: 'https://github.com/chals1029/ChalzDock/blob/main/LICENSE',
} as const;

export type ShowcaseId =
  | 'hub'
  | 'dock'
  | 'pulse'
  | 'style'
  | 'battery'
  | 'qr'
  | 'ticker'
  | 'ai'
  | 'weather'
  | 'stats'
  | 'converter'
  | 'screentime';

export interface ShowcaseModule {
  id: ShowcaseId;
  tabLabel: string;
  title: string;
  summary: string;
  src: string;
  webp: string;
  width: number;
  height: number;
  alt: string;
  highlights: string[];
  isNew?: boolean;
}

export const SHOWCASE_MODULES: ShowcaseModule[] = [
  {
    id: 'hub',
    tabLabel: 'Home Hub',
    title: 'Thirteen modules, one hub',
    summary:
      'Music and weather up top, live stats, AI usage, and Creator Pulse in the middle, everyday tools below. Hide what you don\'t use and the grid closes the gap.',
    src: '/screens/v196_island_hub.png',
    webp: '/screens/v196_island_hub.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Home Hub with sample data: media player and four-hour weather on top, then Stats, AI, and Creator Pulse, then Screen Time, Battery, Timer, Alerts, Shelf, Convert, Ticker, and Search',
    highlights: ['Hover to open, scroll to cycle', 'Tabs underneath stay clickable', 'QR Drop in one click'],
    isNew: true,
  },
  {
    id: 'dock',
    tabLabel: 'Dock & Exposé',
    title: 'A dock that fans out your windows',
    summary:
      'Click an icon with two or more windows and live previews spread over your wallpaper. Pick one, or close it from there.',
    src: '/screens/v196_dock_bar.png',
    webp: '/screens/v196_dock_bar.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock dock with sample apps, CPU, RAM, and GPU readouts, a clock, and folder stacks, with Exposé above it showing three sample Notepad windows and the first one selected',
    highlights: ['Live window previews', 'Arrows, Enter, and Esc work', 'Any of the four screen edges'],
  },
  {
    id: 'pulse',
    tabLabel: 'Creator Pulse',
    title: 'Your year in commits, plus your audience',
    summary:
      'A twelve-month GitHub heatmap beside live YouTube and X counts. Click a counter to open the profile.',
    src: '/screens/v196_island_pulse.png',
    webp: '/screens/v196_island_pulse.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Creator Pulse with sample data: January to December GitHub contribution heatmap, day, week, streak, and year totals, and YouTube and X counter cards',
    highlights: ['Paste a profile URL to set up', 'Heatmap also sits in the Hub', 'No requests until you turn it on'],
    isNew: true,
  },
  {
    id: 'style',
    tabLabel: 'Island Style',
    title: 'Floating pill or flush notch',
    summary:
      'Pick Dynamic Island or Top Notch in Settings and watch the preview change. When idle, the notch tucks into a thin handle on the top edge.',
    src: '/screens/v196_settings_island.png',
    webp: '/screens/v196_settings_island.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Settings on the Island tab: Island Style set to Top Notch, with a live notch preview above and visibility, hide delay, and size controls below',
    highlights: ['Switches live, no restart', '104 × 6 idle handle', 'Four visibility modes'],
    isNew: true,
  },
  {
    id: 'battery',
    tabLabel: 'Battery',
    title: 'Battery health and device rings',
    summary:
      'Laptop health, wattage, and cycle count, a seven-day charge curve, and a ring for each Bluetooth device.',
    src: '/screens/v196_island_battery.png',
    webp: '/screens/v196_island_battery.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Battery module with sample data: level at 86%, health at 94%, rings for a laptop, headphones, mouse, and keyboard, capacity, voltage, and cycle details, and a seven-day charge curve',
    highlights: ['Voltage, wattage, and cycles', 'Bluetooth battery levels', 'History stays on your PC'],
  },
  {
    id: 'qr',
    tabLabel: 'QR Drop',
    title: 'Send files to your phone with a scan',
    summary:
      'Move files either way between PC and phone over your own Wi-Fi. The phone only needs its browser.',
    src: '/screens/v196_island_qr.png',
    webp: '/screens/v196_island_qr.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock QR Drop in Send mode with sample data: a QR code for a documentation address, a countdown at 4:47, and three files ready to send',
    highlights: ['Send and receive', '128-bit link, gone in 5 minutes', 'No cloud in between'],
  },
  {
    id: 'ticker',
    tabLabel: 'Ticker',
    title: 'Put a message on the pill',
    summary:
      'Pin a status, a focus countdown, or a reminder to the collapsed pill.',
    src: '/screens/v196_island_ticker.png',
    webp: '/screens/v196_island_ticker.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Ticker with a live preview reading Deep work, back at 10:10, and controls for icon, mood, font, motion, and timer',
    highlights: ['10 icons and 5 moods', '4 type styles with Dot Matrix', 'Scrolling or still'],
  },
  {
    id: 'ai',
    tabLabel: 'AI',
    title: 'Codex and Claude usage at a glance',
    summary:
      'Live 5-hour and weekly reset countdowns with exact local reset times, plus tokens, prompts, and tool calls from your local CLI logs.',
    src: '/screens/v196_island_ai.png',
    webp: '/screens/v196_island_ai.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock AI module on ChatGPT with sample seven-day data: tokens, prompts, tool calls, and spend, a daily activity chart, and 5-hour and weekly quota bars, with a Claude tab beside it',
    highlights: ['Live 5h & weekly countdowns', 'Exact local reset times', 'No browser extension'],
  },
  {
    id: 'weather',
    tabLabel: 'Weather',
    title: 'A forecast with a living sky',
    summary:
      'The backdrop follows the time of day and conditions, with hourly and seven-day forecasts on top.',
    src: '/screens/v196_island_weather.png',
    webp: '/screens/v196_island_weather.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Weather with sample data for San Francisco: 21 degrees and partly cloudy, an hourly strip, a seven-day forecast, feels-like, humidity, wind, and UV',
    highlights: ['°C and °F', 'City search', 'Rain chance and UV'],
  },
  {
    id: 'stats',
    tabLabel: 'Stats',
    title: 'What your PC is doing right now',
    summary:
      'CPU, memory, network, disk, and the apps using the most power, sampled off the UI thread.',
    src: '/screens/v196_island_stats.png',
    webp: '/screens/v196_island_stats.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Stats with sample data: CPU, memory, network, and disk cards, CPU history, battery, a weekly peak hours heatmap, and the top apps by load',
    highlights: ['Live CPU history', 'Weekly peak hours', 'Top apps by load'],
  },
  {
    id: 'converter',
    tabLabel: 'Convert',
    title: 'Convert files without uploading them',
    summary:
      'Drop in up to 12 images or PDFs and convert them on your own machine.',
    src: '/screens/v196_island_converter.png',
    webp: '/screens/v196_island_converter.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock file converter with four sample files queued for JPG, a quality slider at 80%, size choices from original to 1080p, and Strip EXIF turned on',
    highlights: ['JPG, PNG, HEIC, and PDF', 'Quality and 4K to 1080p size', 'Strips EXIF'],
  },
  {
    id: 'screentime',
    tabLabel: 'Screen Time',
    title: 'Screen time that stays private',
    summary:
      'See where the day went by app and category. Nothing leaves your PC.',
    src: '/screens/v196_island_screentime.png',
    webp: '/screens/v196_island_screentime.webp',
    width: 1600,
    height: 1000,
    alt: 'ChalzDock Screen Time with a sample week of 35h 47m: a stacked chart by category, unlocks, app switches, longest focus, and the most used apps',
    highlights: ['Day, week, and month', 'App switches and focus streaks', 'Most used apps'],
  },
];

export interface DockCallout {
  label: string;
  detail: string;
}

export const DOCK_BAR_CALLOUTS: DockCallout[] = [
  { label: 'Floating App Exposé', detail: 'Click multi-window icon to fan live DWM previews' },
  { label: '120 Hz Cosine Physics', detail: 'Spring magnification locked to DwmFlush' },
  { label: 'Follow Display', detail: 'Cursor-edge follow on 1 swapchain' },
  { label: 'Notification Badges', detail: 'Unread counters synced with Island' },
  { label: 'Dock Stacks & 4 Edges', detail: 'Bottom, Top, Left, or Right + folder stacks' },
  { label: 'DDC/CI & Devices', detail: 'Display sliders, BT rings, USB peripherals' },
];

export interface OptimizationPillar {
  id: string;
  metric: string;
  title: string;
  detail: string;
  source: string;
}

export const OPTIMIZATION_PILLARS: OptimizationPillar[] = [
  {
    id: 'single-exe',
    metric: '4.85 MiB',
    title: 'Single Native Rust EXE',
    detail: 'Standalone binary with zero Electron, WebView2, or .NET.',
    source: 'ChalzDock.exe',
  },
  {
    id: 'compiled-hlsl',
    metric: 'D3D11 .cso',
    title: 'Compiled HLSL Shaders',
    detail: 'Liquid Glass shaders compile at build time via DirectComposition.',
    source: 'src/gfx/dcomp.rs',
  },
  {
    id: 'adaptive-pacing',
    metric: '150ms ↔ VSync',
    title: '3-Tier Event Pacing',
    detail: 'VSync during motion, 55ms for audio, 150ms sleep idle.',
    source: 'src/main.rs',
  },
  {
    id: 'lazy-reap',
    metric: '10s Reap',
    title: 'Lazy GPU Surface Reaping',
    detail: 'Frees popup swapchains and trims DXGI buffers after 10s.',
    source: 'LazyPopup<T>',
  },
  {
    id: 'off-thread',
    metric: '5+ Workers',
    title: 'Off-Thread Background Workers',
    detail: 'Stats, Battery, QR Drop, Screen Time, Converter, AI & DDC/CI.',
    source: 'src/sys/*',
  },
  {
    id: 'watchdog',
    metric: '~2.5 MB',
    title: 'Watchdog & Game Mode',
    detail: 'Restores taskbar on crash and pauses in fullscreen games.',
    source: '--watchdog',
  },
];

export interface CompareRow {
  label: string;
  chalz: string;
  chalzPct: number;
  winShell: string;
  winShellPct: number;
  wpf: string;
  wpfPct: number;
  electron: string;
  electronPct: number;
}

export const BENCHMARKS_IDLE: CompareRow[] = [
  {
    label: 'Private Memory (Measured Win11 v0.1.0 5s Cold Idle)',
    chalz: '35.9 MB',
    chalzPct: 15,
    winShell: '239.7 MB measured',
    winShellPct: 100,
    wpf: '~75 MB typical',
    wpfPct: 31,
    electron: '~220 MB typical',
    electronPct: 92,
  },
];

export const BENCHMARKS_ACTIVE: CompareRow[] = [
  {
    label: 'Private Memory (Measured Win11 v0.1.0 Active Popups)',
    chalz: '51.6 MB',
    chalzPct: 18,
    winShell: '239.7 MB measured',
    winShellPct: 83,
    wpf: '~95 MB typical',
    wpfPct: 33,
    electron: '~290 MB typical',
    electronPct: 100,
  },
];

export interface ArchSpecRow {
  id: 'packaging' | 'pacing';
  label: string;
  chalz: string;
  wpf: string;
  electron: string;
}

export const ARCH_SPEC_ROWS_IDLE: ArchSpecRow[] = [
  {
    id: 'packaging',
    label: 'Packaging / Runtime',
    chalz: '~4.85 MiB single EXE',
    wpf: 'App + .NET desktop runtime',
    electron: 'App + Chromium + Node bundle',
  },
  {
    id: 'pacing',
    label: 'Event Pacing / GPU',
    chalz: '150ms MsgWait · Build-time HLSL .cso',
    wpf: 'Managed dispatcher ticks',
    electron: 'Persistent Blink / V8 loop',
  },
];

export const ARCH_SPEC_ROWS_ACTIVE: ArchSpecRow[] = [
  {
    id: 'packaging',
    label: 'Crash Guard / Runtime',
    chalz: '~2.5 MB kernel-wait --watchdog',
    wpf: 'External helper process',
    electron: 'Multi-process renderer tree',
  },
  {
    id: 'pacing',
    label: 'GPU Surface Lifecycle',
    chalz: '10s LazyPopup<T> reap + DXGI trim',
    wpf: 'Retained in managed GC heap',
    electron: 'Persistent Chromium backing store',
  },
];

export type ArchNodeId =
  | 'root'
  | 'watchdog'
  | 'taskbar'
  | 'loop'
  | 'dcomp'
  | 'reap'
  | 'stats'
  | 'converter'
  | 'monitors'
  | 'media';

export interface ArchSchematicNode {
  id: ArchNodeId;
  title: string;
  shortLabel: string;
  badge: string;
  file: string;
  role: string;
  mascotSrc: string;
}

export const ARCH_SCHEMATIC_NODES: ArchSchematicNode[] = [
  {
    id: 'root',
    title: 'ChalzDock.exe Entry',
    shortLabel: 'ChalzDock.exe',
    badge: '4.85 MiB Single EXE',
    file: 'src/main.rs',
    role: 'Branches into --watchdog or boots the single-instance Win32 UI thread.',
    mascotSrc: '/brand/logo.png',
  },
  {
    id: 'watchdog',
    title: 'Self-Hosted --watchdog',
    shortLabel: '--watchdog',
    badge: '~2.5 MB Kernel Wait',
    file: 'src/main.rs',
    role: 'Blocks in kernel WaitForSingleObject using near-zero CPU.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'taskbar',
    title: 'Shell_TrayWnd & Game Guard',
    shortLabel: 'Taskbar & Game Guard',
    badge: 'Instant Restore',
    file: 'src/shell/taskbar.rs',
    role: 'Restores the taskbar on crash and pauses overlays during fullscreen games.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'loop',
    title: '3-Tier Adaptive Win32 Loop',
    shortLabel: 'Adaptive Loop',
    badge: 'VSync · 55ms · 150ms',
    file: 'src/main.rs',
    role: 'DwmFlush VSync during motion, 55ms visualizers, 150ms sleep idle.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'dcomp',
    title: 'D3D11 HLSL (.cso) & DComp',
    shortLabel: 'D3D11 HLSL Glass',
    badge: 'Build-Time Shaders',
    file: 'src/gfx/dcomp.rs',
    role: 'Presents per-pixel alpha swapchains with build-time HLSL glass shaders.',
    mascotSrc: '/brand/appearance.png',
  },
  {
    id: 'reap',
    title: 'LazyPopup<T> Surface Reaper',
    shortLabel: 'LazyPopup (10s)',
    badge: '10s Reap · DXGI Trim',
    file: 'src/main.rs',
    role: 'Allocates popup swapchains on demand and frees GPU buffers after 10s.',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'stats',
    title: 'StatsWorker & ScreenTime',
    shortLabel: 'Stats & ScreenTime',
    badge: 'Off-Thread Pollers',
    file: 'src/sys/stats.rs',
    role: 'Collects PDH/DXGI/ACPI telemetry, Battery history, and Screen Time off-thread.',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'converter',
    title: 'FileConverter & AI CLI',
    shortLabel: 'Converter & AI',
    badge: 'Dynamic PDF DLL',
    file: 'src/sys/converter.rs',
    role: 'Runs batch file conversions and local Codex/Claude parsing off-thread.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'monitors',
    title: 'MultiMonitorController',
    shortLabel: 'DDC/CI Displays',
    badge: 'Follow Display DPI',
    file: 'src/sys/monitors.rs',
    role: 'Drives native DDC/CI controls and cursor-edge Follow Display.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'media',
    title: 'GSMTC, WASAPI & QR Drop',
    shortLabel: 'Media & QR Drop',
    badge: 'Ctrl+Alt+V · S · P · O',
    file: 'src/sys/media.rs',
    role: 'Handles media sessions, WASAPI audio, QR Drop LAN transfer, Clipboard, and OCR.',
    mascotSrc: '/brand/island.png',
  },
];

export interface SuiteCapability {
  id: string;
  title: string;
  /** One entry per key, in press order. */
  keys?: string[];
  category: string;
  summary: string;
}

export const SUITE_CAPABILITIES: SuiteCapability[] = [
  {
    id: 'qr-drop',
    title: 'QR Drop Wi-Fi Transfer',
    category: 'Local LAN',
    summary: 'Two-way PC to phone transfer via QR code, 128-bit token, 5m auto-stop.',
  },
  {
    id: 'connected-devices',
    title: 'Bluetooth & USB Devices',
    category: 'Control Center',
    summary: 'Live Bluetooth battery rings plus connected USB and 2.4 GHz peripherals.',
  },
  {
    id: 'displays-ddcci',
    title: 'Multi-Monitor DDC/CI Displays',
    category: 'Control Center',
    summary: 'Per-monitor hardware brightness, contrast, audio, and projection.',
  },
  {
    id: 'follow-display',
    title: 'Follow Display & Live Activities',
    category: 'Multi-Monitor',
    summary: 'Cursor-edge dock follow on one swapchain with live progress rings, Dock fills, and unread badges.',
  },
  {
    id: 'clipboard-manager',
    title: 'Liquid Glass Clipboard',
    keys: ['Ctrl', 'Alt', 'V'],
    category: 'Productivity',
    summary: '40-item history with search, pin, and auto-paste.',
  },
  {
    id: 'window-snapping',
    title: 'Radial Window Manager & Snapping',
    keys: ['Ctrl', 'Alt', 'W'],
    category: 'Windowing',
    summary: '2-ring Liquid Glass wheel at cursor with thirds, plus Ctrl+Alt halves, quarters, center, and maximize.',
  },
  {
    id: 'alt-tab-3d',
    title: '3D Alt-Tab Cinema Wall',
    keys: ['Alt', 'Tab'],
    category: 'Windowing',
    summary: 'Curved D3D11 window carousel with live GPU thumbnails.',
  },
  {
    id: 'spotlight-suite',
    title: 'Spotlight & kill <app>',
    keys: ['Alt', 'Space'],
    category: 'Launcher',
    summary: 'Open Windows, instant local file search, unit converter, app launcher, and kill <app>.',
  },
  {
    id: 'screen-ocr',
    title: 'Offline Screen OCR',
    keys: ['Ctrl', 'Alt', 'O'],
    category: 'Capture Tools',
    summary: 'Drag over any region to copy text offline.',
  },
  {
    id: 'color-picker',
    title: 'Liquid Glass Color Picker',
    keys: ['Ctrl', 'Alt', 'P'],
    category: 'Capture Tools',
    summary: 'Pixel loupe copying HEX and RGB across monitors.',
  },
  {
    id: 'region-snip',
    title: 'Region Snip to Shelf',
    keys: ['Ctrl', 'Alt', 'S'],
    category: 'Capture Tools',
    summary: 'Capture any screen region straight to Island Shelf.',
  },
  {
    id: 'local-screentime',
    title: 'Privacy, Mic Guard & Updater',
    category: 'Focus & System',
    summary: 'Local screen time, live mic dot, 1-click mute, and self-updater.',
  },
];

/** Separate companion app by the same author. */
export const CHALZWALL = {
  version: 'v0.2.0',
  sizeLabel: '888 KB',
  url: 'https://chalzwall.vercel.app',
} as const;
