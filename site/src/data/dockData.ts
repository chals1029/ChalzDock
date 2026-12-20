export const WINDOWS_RELEASE = {
  version: 'v1.7.0',
  sizeLabel: '3.75 MiB',
  sizeBytes: '3,934,208 B',
  sha256: 'F530AF294A2BAE5C033518D704979917E6010FB02A5A8DF0F90B7E6C1172EC36',
  sha256Short: 'F530AF29…72EC36',
  downloadUrl: '/ChalzDock.exe',
  fileName: 'ChalzDock.exe',
  repoUrl: 'https://github.com/chals1029/ChalzDock',
  releaseUrl: 'https://github.com/chals1029/ChalzDock/releases/tag/v1.7.0',
  releasesUrl: 'https://github.com/chals1029/ChalzDock/releases',
  privacyUrl: 'https://github.com/chals1029/ChalzDock/blob/main/PRIVACY.md',
  licenseUrl: 'https://github.com/chals1029/ChalzDock/blob/main/LICENSE',
} as const;

export type IslandModuleId =
  | 'hub'
  | 'ai'
  | 'weather'
  | 'stats'
  | 'converter'
  | 'screentime'
  | 'ticker';

export interface IslandStudioModule {
  id: IslandModuleId;
  tabLabel: string;
  title: string;
  eyebrow: string;
  summary: string;
  src: string;
  width: number;
  height: number;
  alt: string;
  badge: string;
  highlights: string[];
  brandSrc: string;
}

export const ISLAND_STUDIO_MODULES: IslandStudioModule[] = [
  {
    id: 'hub',
    tabLabel: 'Home Hub',
    title: '11-Module Home Hub',
    eyebrow: '600 × 306 DIP Bento Hub',
    summary:
      'Eleven daily utilities inside one DirectComposition smoked-glass bento hub.',
    src: '/screens/v170_island_hub.png',
    width: 508,
    height: 273,
    alt: 'ChalzDock v1.7.0 Dynamic Island 11-module Bento Home Hub showing Media, Weather, Stats, Screen Time, AI, Convert, Shelf, Timer, Alerts, Search, and Ticker tiles',
    badge: 'Hover · Scroll Cycle',
    highlights: [
      'Media, Weather, Stats, AI, Convert & more',
      'Auto-hide with browser-tab click-through',
      'Scroll collapsed pill to cycle live widgets',
    ],
    brandSrc: '/brand/island.png',
  },
  {
    id: 'ai',
    tabLabel: 'Codex & Claude AI',
    title: 'Codex & Claude CLI Telemetry',
    eyebrow: 'Codex 7D · Local CLI',
    summary:
      'Track local Codex and Claude CLI tokens, spend, and quotas with zero extensions.',
    src: '/screens/v170_island_ai.png',
    width: 556,
    height: 370,
    alt: 'ChalzDock v1.7.0 Dynamic Island AI module showing ChatGPT Codex 7D analytics with 161.5M tokens, 167 prompts, 1,421 tool calls, $118.92 API-equivalent spend, 4d streak, and session quota bars',
    badge: 'Local CLI · 1D–1Y',
    highlights: [
      '161.5M tokens · 1,421 tool calls (7D)',
      'Switch Codex and Claude across 1D–1Y',
      'Live 5-hour and weekly quota meters',
    ],
    brandSrc: '/brand/ai/chatgpt.png',
  },
  {
    id: 'weather',
    tabLabel: 'Atmospheric Weather',
    title: 'Atmospheric Sky & Forecast',
    eyebrow: 'Live Sky · °C / °F',
    summary:
      'Dynamic sky renderer paired with live conditions, UV risk, and 7-day thermal bars.',
    src: '/screens/v170_island_weather.png',
    width: 556,
    height: 362,
    alt: 'ChalzDock v1.7.0 Dynamic Island Atmospheric Weather showing 26 degrees Clear sky, hourly conditions, feels-like, humidity, wind, UV index, and 7-day thermal forecast bars',
    badge: 'Off-Thread Cache',
    highlights: [
      'Live sky adapts to time and weather',
      'Instant °C / °F and multi-city picker',
      '7-day rain chance and thermal gradient bars',
    ],
    brandSrc: '/brand/appearance.png',
  },
  {
    id: 'stats',
    tabLabel: 'System Stats',
    title: 'Hardware Telemetry & Peak Hours',
    eyebrow: 'PDH · DXGI · ACPI',
    summary:
      'Off-thread CPU, RAM, battery, network, and top process metrics without stalling frames.',
    src: '/screens/v170_island_stats.png',
    width: 556,
    height: 377,
    alt: 'ChalzDock v1.7.0 Dynamic Island System Stats showing CPU and Memory rings, Network, Disk, CPU History graph, Battery health and cycle count, Peak Hours heatmap, and Energy & Load top apps',
    badge: 'Off-Thread Worker',
    highlights: [
      'CPU/RAM rings, disk free, and live graph',
      'Battery health, cycles, uptime, and wattage',
      'Weekly peak-hours heatmap and top apps',
    ],
    brandSrc: '/brand/scan.png',
  },
  {
    id: 'converter',
    tabLabel: 'Glass Prism Converter',
    title: 'Offline Batch File Converter',
    eyebrow: 'JPG · PNG · HEIC · PDF',
    summary:
      'Drop up to 12 images or PDFs for instant local conversion with EXIF stripping.',
    src: '/screens/v170_island_converter.png',
    width: 556,
    height: 332,
    alt: 'ChalzDock v1.7.0 Glass Prism Studio File Converter supporting JPG, PNG, HEIC, and PDF with 80% quality slider, Orig/4K/2K/1080p scaling, Strip EXIF, and local output folder selector',
    badge: '100% Local',
    highlights: [
      'Batch JPG, PNG, HEIC, and PDF locally',
      'Quality slider, 4K–1080p scale, strip EXIF',
      'Dynamic Win10 PDF DLL loading on demand',
    ],
    brandSrc: '/brand/appearance.png',
  },
  {
    id: 'screentime',
    tabLabel: 'Screen Time',
    title: 'Private Local Screen Time',
    eyebrow: 'Day / Week / Month',
    summary:
      'On-device focus categories, app switches, and Most Used leaderboard with zero cloud tracking.',
    src: '/screens/v170_island_screentime.png',
    width: 556,
    height: 374,
    alt: 'ChalzDock v1.7.0 Local Screen Time showing 2h 50m total, 175 app switches, 5 color-coded activity categories, and Most Used apps with native icons',
    badge: 'Zero Cloud',
    highlights: [
      'Day, Week, and Month category breakdowns',
      'Unlocks, switches/hr, and longest focus streak',
      'Most Used leaderboard with native Win32 icons',
    ],
    brandSrc: '/brand/scan.png',
  },
  {
    id: 'ticker',
    tabLabel: 'Message Ticker',
    title: 'Idle Pill Message Ticker',
    eyebrow: '4 Fonts · Marquee / Static',
    summary:
      'Pin a status banner or countdown onto your collapsed pill in four type styles.',
    src: '/screens/v170_island_ticker.png',
    width: 556,
    height: 300,
    alt: 'ChalzDock v1.7.0 Island Message Ticker with live Focus mode 15:00 pill preview, 4 font options including Dot Matrix, Marquee/Static motion, and countdown timer presets',
    badge: 'Live Pill Banner',
    highlights: [
      '1-click status presets with live preview',
      'Includes procedural brushed-platinum Dot Matrix',
      'Marquee or static display with quick timers',
    ],
    brandSrc: '/brand/island.png',
  },
];

export interface DockCallout {
  label: string;
  detail: string;
}

export const DOCK_BAR_CALLOUTS: DockCallout[] = [
  { label: '4-Edge Positioning', detail: 'Bottom, Top, Left, or Right' },
  { label: '120 Hz Cosine Physics', detail: 'Spring magnification locked to DwmFlush' },
  { label: 'Follow Display', detail: 'Cursor-edge follow on 1 swapchain' },
  { label: 'Notification Badges', detail: 'Unread counters synced with Island' },
  { label: 'Dock Stacks', detail: 'Tinted folder stacks with previews' },
  { label: 'DDC/CI Displays', detail: 'Native brightness, contrast, and audio' },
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
    metric: '3.75 MiB',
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
    metric: '5 Workers',
    title: 'Off-Thread Background Workers',
    detail: 'Stats, Screen Time, Converter, AI, and DDC/CI run off-thread.',
    source: 'src/sys/*',
  },
  {
    id: 'watchdog',
    metric: '~2.3 MB',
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
    chalz: '3.75 MiB single EXE (3,934,208 B)',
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
    chalz: '~2.3 MB kernel-wait --watchdog',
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
    badge: '3.75 MiB Single EXE',
    file: 'src/main.rs',
    role: 'Branches into --watchdog or boots the single-instance Win32 UI thread.',
    mascotSrc: '/brand/logo.png',
  },
  {
    id: 'watchdog',
    title: 'Self-Hosted --watchdog',
    shortLabel: '--watchdog',
    badge: '~2.3 MB Kernel Wait',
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
    role: 'Collects PDH/DXGI/ACPI telemetry and Screen Time off the UI thread.',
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
    title: 'GSMTC, WASAPI & Shelf',
    shortLabel: 'Media & Clipboard',
    badge: 'Ctrl+Alt+V · S · P · O',
    file: 'src/sys/media.rs',
    role: 'Handles media sessions, WASAPI audio, Clipboard, OCR, Snip, and Picker.',
    mascotSrc: '/brand/island.png',
  },
];

export interface SuiteCapability {
  id: string;
  title: string;
  shortcut?: string;
  category: string;
  summary: string;
}

export const SUITE_CAPABILITIES: SuiteCapability[] = [
  {
    id: 'displays-ddcci',
    title: 'Multi-Monitor DDC/CI Displays',
    category: 'Control Center',
    summary: 'Per-monitor hardware brightness, contrast, audio, and projection.',
  },
  {
    id: 'follow-display',
    title: 'Follow Display Dock',
    category: 'Multi-Monitor',
    summary: 'Follows your cursor across monitors on one swapchain.',
  },
  {
    id: 'app-badges',
    title: 'Dock Notification Badges',
    category: 'Notifications',
    summary: 'Live unread icon badges synced with Dynamic Island.',
  },
  {
    id: 'clipboard-manager',
    title: 'Liquid Glass Clipboard',
    shortcut: 'Ctrl+Alt+V',
    category: 'Productivity',
    summary: '40-item history with search, pin, and auto-paste.',
  },
  {
    id: 'window-snapping',
    title: 'Keyboard Window Snapping',
    shortcut: 'Ctrl+Alt+Arrows · 1–4',
    category: 'Windowing',
    summary: 'Flush halves, quadrants, center, and maximize via DWM.',
  },
  {
    id: 'alt-tab-3d',
    title: '3D Alt-Tab Cinema Wall',
    shortcut: 'Alt+Tab',
    category: 'Windowing',
    summary: 'Curved D3D11 window carousel with live GPU thumbnails.',
  },
  {
    id: 'spotlight-suite',
    title: 'Spotlight & kill <app>',
    shortcut: 'Alt+Space',
    category: 'Launcher',
    summary: 'Offline unit converter, app launcher, and process kill.',
  },
  {
    id: 'screen-ocr',
    title: 'Offline Screen OCR',
    shortcut: 'Ctrl+Alt+O',
    category: 'Capture Tools',
    summary: 'Drag over any region to copy text offline.',
  },
  {
    id: 'color-picker',
    title: 'Liquid Glass Color Picker',
    shortcut: 'Ctrl+Alt+P',
    category: 'Capture Tools',
    summary: 'Pixel loupe copying HEX and RGB across monitors.',
  },
  {
    id: 'region-snip',
    title: 'Region Snip to Shelf',
    shortcut: 'Ctrl+Alt+S',
    category: 'Capture Tools',
    summary: 'Capture any screen region straight to Island Shelf.',
  },
  {
    id: 'local-screentime',
    title: 'Screen Time & Mic Guard',
    category: 'Focus & Privacy',
    summary: 'Local focus stats, live mic dot, 1-click mute.',
  },
  {
    id: 'self-updater',
    title: '1-Click Self-Updater',
    category: 'System',
    summary: 'Built-in dock update pill and Win10 system tray.',
  },
];
