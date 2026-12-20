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
    title: '11-Module Bento Home Hub',
    eyebrow: '600 × 306 DIP Home Hub · 660 DIP Detail Views · 680 × 460 DIP Host',
    summary:
      'Every daily utility sits one hover or click away inside a clear smoked-glass bento hub rendered straight through DirectComposition — live tile statuses, unread alert counter, and instant Settings access.',
    src: '/screens/v170_island_hub.png',
    width: 508,
    height: 273,
    alt: 'ChalzDock v1.7.0 Dynamic Island 11-module Bento Home Hub showing Media, Weather, Stats, Screen Time, AI, Convert, Shelf, Timer, Alerts, Search, and Ticker tiles',
    badge: 'Hover Pill · Scroll Cycle',
    highlights: [
      '11 modular tiles: Media, Weather, Stats, Screen Time, AI, Convert, Shelf, Timer, Alerts, Search, Ticker',
      'Independent visibility modes: Follow Dock, Always, Auto-Hide, or Activity with browser-tab click-through',
      'Scroll the collapsed pill to cycle live widgets and click toast banners to jump straight into context',
    ],
    brandSrc: '/brand/island.png',
  },
  {
    id: 'ai',
    tabLabel: 'Codex & Claude AI',
    title: 'ChatGPT / Codex & Claude Local CLI Telemetry',
    eyebrow: 'Codex 7D · 161.5M Tokens · 1,421 Tool Calls · $118.92 API-Equiv',
    summary:
      'Track real Codex / ChatGPT and Claude CLI work directly from local sessions with zero browser extensions — inspect 7D token volume, prompts, tool calls, API-equivalent spend, 4-day streak, and 5-hour/weekly quota bars.',
    src: '/screens/v170_island_ai.png',
    width: 556,
    height: 370,
    alt: 'ChalzDock v1.7.0 Dynamic Island AI module showing ChatGPT Codex 7D analytics with 161.5M tokens, 167 prompts, 1,421 tool calls, $118.92 API-equivalent spend, 4d streak, and session quota bars',
    badge: 'Local CLI · 1D / 7D / 1M / 1Y',
    highlights: [
      'Live ChatGPT / Codex 7D view: 161.5M tokens, 167 prompts (41 sessions), 1,421 tool calls, and $118.92 API-equivalent',
      'Switch cleanly between Codex / ChatGPT and Claude across 1D, 7D, 1M, and 1Y activity bar charts',
      'Session 5H & Weekly quota meters plus daily timeline powered by the off-thread AiAnalyticsManager',
    ],
    brandSrc: '/brand/ai/chatgpt.png',
  },
  {
    id: 'weather',
    tabLabel: 'Atmospheric Weather',
    title: 'Atmospheric Sky & 7-Day Thermal Forecast',
    eyebrow: 'Live Sky Renderer · °C / °F Toggle · Hourly & 7-Day Bars',
    summary:
      'An atmospheric starry night and daylight sky canvas paired with feels-like temperature, humidity, wind speed, UV index, hourly conditions, and color-graded 7-day thermal ranges.',
    src: '/screens/v170_island_weather.png',
    width: 556,
    height: 362,
    alt: 'ChalzDock v1.7.0 Dynamic Island Atmospheric Weather showing 26 degrees Clear sky, hourly conditions, feels-like, humidity, wind, UV index, and 7-day thermal forecast bars',
    badge: 'Cached Off-Thread',
    highlights: [
      'Dynamic atmospheric backdrop adapts to clear night skies, sun, rain, and local conditions',
      'Instant °C / °F toggle, multi-city picker, UV risk badge, humidity, and wind readout',
      '7-day precipitation chances paired with continuous min-to-max thermal gradient bars',
    ],
    brandSrc: '/brand/appearance.png',
  },
  {
    id: 'stats',
    tabLabel: 'System Stats',
    title: 'Off-Thread Hardware Telemetry & Peak Hours',
    eyebrow: 'CPU & RAM Rings · Battery Cycles · Top Load Processes',
    summary:
      'Real-time PDH, DXGI, and ACPI telemetry gathered on a dedicated background worker — never stalling a single dock frame while tracking CPU history, network throughput, battery health, and top processes.',
    src: '/screens/v170_island_stats.png',
    width: 556,
    height: 377,
    alt: 'ChalzDock v1.7.0 Dynamic Island System Stats showing CPU and Memory rings, Network, Disk, CPU History graph, Battery health and cycle count, Peak Hours heatmap, and Energy & Load top apps',
    badge: 'StatsWorker Off-Thread',
    highlights: [
      'Live CPU/RAM rings, upload/download throughput, disk free space, and smooth CPU history curve',
      'Battery health percentage, charge cycle count, system uptime, and ACPI wattage readout',
      'Weekly Peak Hours heatmap alongside real-time top CPU and memory consumers',
    ],
    brandSrc: '/brand/scan.png',
  },
  {
    id: 'converter',
    tabLabel: 'Glass Prism Converter',
    title: 'Glass Prism Studio — Offline Batch File Converter',
    eyebrow: 'JPG · PNG · HEIC · PDF · Quality Slider · Strip EXIF',
    summary:
      'Drop up to 12 images or PDFs straight into the Dynamic Island for instant offline conversion on a background worker — with quality tuning, 4K/2K/1080p scaling, EXIF stripping, and custom save folders.',
    src: '/screens/v170_island_converter.png',
    width: 556,
    height: 332,
    alt: 'ChalzDock v1.7.0 Glass Prism Studio File Converter supporting JPG, PNG, HEIC, and PDF with 80% quality slider, Orig/4K/2K/1080p scaling, Strip EXIF, and local output folder selector',
    badge: '100% Local · Win10 Dynamic PDF',
    highlights: [
      'Batch-convert up to 12 images or PDFs to JPG, PNG, HEIC, or PDF without uploading a single byte',
      'Fine 10–100% quality slider, Orig / 4K / 2K / 1080p downscaling, Strip EXIF toggle, and -XX% savings badges',
      'Dynamic Win10 LTSC PDF DLL loading (PDF_DLL_STATIC_IMPORT=NONE) so startup stays clean on every Windows build',
    ],
    brandSrc: '/brand/appearance.png',
  },
  {
    id: 'screentime',
    tabLabel: 'Screen Time',
    title: 'Private Local Screen Time & Focus Breakdown',
    eyebrow: 'Day / Week / Month · 5 Categories · Real Win32 App Icons',
    summary:
      'See where your focus actually goes without cloud accounts or tracking. Tracks active foreground time, unlocks, app switches per hour, longest focus streak, and Most Used apps with native Win32 icons.',
    src: '/screens/v170_island_screentime.png',
    width: 556,
    height: 374,
    alt: 'ChalzDock v1.7.0 Local Screen Time showing 2h 50m total, 175 app switches, 5 color-coded activity categories, and Most Used apps with native icons',
    badge: 'Zero Cloud Telemetry',
    highlights: [
      'Day, Week, and Month stacked category bars across Productivity, Social, Browsing, Entertainment, and Other',
      'Measures Unlocks, App switches (with hourly pace), and Longest uninterrupted focus session',
      'Most Used leaderboard renders crisp real Win32 application icons with Apps / Types toggle',
    ],
    brandSrc: '/brand/scan.png',
  },
  {
    id: 'ticker',
    tabLabel: 'Message Ticker',
    title: 'Island Message Ticker & Platinum Dot Matrix',
    eyebrow: 'Live Idle Pill Preview · 4 Fonts · Marquee or Static',
    summary:
      'Pin a custom status banner or countdown right onto your collapsed Dynamic Island pill — choose Clean Sans, Mono, Editorial, or procedural brushed-platinum Dot Matrix typography.',
    src: '/screens/v170_island_ticker.png',
    width: 556,
    height: 300,
    alt: 'ChalzDock v1.7.0 Island Message Ticker with live Focus mode 15:00 pill preview, 4 font options including Dot Matrix, Marquee/Static motion, and countdown timer presets',
    badge: 'Live Idle Pill Banner',
    highlights: [
      'Real-time Idle Pill preview with 1-click presets: Focus mode, On a call, Back in 5, Deep work',
      '4 distinct type styles including a procedural platinum Dot Matrix renderer',
      'Switch between smooth Marquee scroll or Static display with 5m, 15m, 30m, 1h, or infinite timers',
    ],
    brandSrc: '/brand/island.png',
  },
];

export interface DockCallout {
  label: string;
  detail: string;
}

export const DOCK_BAR_CALLOUTS: DockCallout[] = [
  { label: '4-Edge Positioning', detail: 'Snap to Bottom, Top, Left, or Right screen edge' },
  { label: '60 / 120 Hz Cosine Physics', detail: 'Spring-converged magnification locked to DwmFlush' },
  { label: 'Follow Display Multi-Monitor', detail: 'Cursor-edge follow at native DPI on 1 swapchain' },
  { label: 'Per-App Notification Badges', detail: 'Live unread counters synced with Dynamic Island' },
  { label: 'Colorful Dock Stacks', detail: 'Custom-tinted folder stacks with instant previews' },
  { label: 'Control Center Displays', detail: 'Native Win32 DDC/CI brightness, contrast & volume' },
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
    title: 'Single Native Rust Executable',
    detail:
      'Ships as one 3,934,208-byte standalone binary with zero Electron, zero Chromium, zero WebView2, and zero .NET runtime overhead.',
    source: 'ChalzDock.exe',
  },
  {
    id: 'compiled-hlsl',
    metric: 'D3D11 .cso',
    title: 'Build-Time Compiled HLSL Shaders',
    detail:
      'Liquid Glass refraction, smoked blur, and specular rims compile to .cso bytecode at build time and present straight via DirectComposition.',
    source: 'src/gfx/dcomp.rs',
  },
  {
    id: 'adaptive-pacing',
    metric: '150ms ↔ VSync',
    title: '3-Tier Adaptive Event Pacing',
    detail:
      'Locks to DwmFlush VSync during springs or drags, steps down to 55ms for media visualizers, and sleeps in 150ms MsgWaitForMultipleObjects when idle.',
    source: 'src/main.rs',
  },
  {
    id: 'lazy-reap',
    metric: '10s Reap',
    title: 'Lazy GPU Surface Reaping',
    detail:
      'LazyPopup<T> creates popup swapchains only on open, then releases GPU surfaces and trims DXGI staging buffers 10 seconds after close (2s poll).',
    source: 'LazyPopup<T>',
  },
  {
    id: 'off-thread',
    metric: '5 Workers',
    title: 'Off-Thread Background Workers',
    detail:
      'StatsWorker, ScreenTimeService, FileConverter, AiAnalyticsManager, and MultiMonitorController run completely off the Win32 UI thread.',
    source: 'src/sys/*',
  },
  {
    id: 'watchdog-tests',
    metric: '625 / 625',
    title: 'Watchdog, Game-Mode & Tested Core',
    detail:
      'Self-hosted ~2 MB kernel-wait --watchdog restores Explorer on crash, Game-Mode pauses overlays in fullscreen, and Win10 loads PDF DLLs dynamically.',
    source: 'PDF_DLL_STATIC_IMPORT=NONE',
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
    role: 'Branches immediately into --watchdog or boots the single-instance Win32 UI thread with zero external runtime.',
    mascotSrc: '/brand/logo.png',
  },
  {
    id: 'watchdog',
    title: 'Self-Hosted --watchdog',
    shortLabel: '--watchdog',
    badge: '~2.3 MB Kernel Wait',
    file: 'src/main.rs',
    role: 'Blocks in kernel WaitForSingleObject(INFINITE) using near-zero CPU until main process exit.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'taskbar',
    title: 'Shell_TrayWnd & Game Guard',
    shortLabel: 'Taskbar & Game Guard',
    badge: 'Instant Restore',
    file: 'src/shell/taskbar.rs',
    role: 'Restores the native Windows taskbar on crash and pauses overlays automatically during fullscreen games.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'loop',
    title: '3-Tier Adaptive Win32 Loop',
    shortLabel: 'Adaptive Loop',
    badge: 'VSync · 55ms · 150ms',
    file: 'src/main.rs',
    role: 'Locks to DwmFlush during springs or drags, runs 55ms for visualizers, and sleeps in 150ms MsgWait when static.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'dcomp',
    title: 'D3D11 HLSL (.cso) & DComp',
    shortLabel: 'D3D11 HLSL Glass',
    badge: 'Build-Time Shaders',
    file: 'src/gfx/dcomp.rs',
    role: 'Presents per-pixel alpha DXGI swapchains with build-time compiled HLSL Liquid Glass shaders or DWM Acrylic.',
    mascotSrc: '/brand/appearance.png',
  },
  {
    id: 'reap',
    title: 'LazyPopup<T> Surface Reaper',
    shortLabel: 'LazyPopup (10s)',
    badge: '10s Reap · DXGI Trim',
    file: 'src/main.rs',
    role: 'Allocates popup GPU swapchains on demand and frees surfaces + trims DXGI staging buffers 10s after closing.',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'stats',
    title: 'StatsWorker & ScreenTime',
    shortLabel: 'Stats & ScreenTime',
    badge: 'Off-Thread Pollers',
    file: 'src/sys/stats.rs',
    role: 'Collects PDH/DXGI/ACPI hardware telemetry and local foreground Screen Time completely off the UI thread.',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'converter',
    title: 'FileConverter & AI CLI',
    shortLabel: 'Converter & AI',
    badge: 'Dynamic PDF DLL',
    file: 'src/sys/converter.rs',
    role: 'Runs Glass Prism batch conversions (Win10 dynamic PDF load) and local Codex/Claude CLI parsing off-thread.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'monitors',
    title: 'MultiMonitorController',
    shortLabel: 'DDC/CI Displays',
    badge: 'Follow Display DPI',
    file: 'src/sys/monitors.rs',
    role: 'Drives native Win32 DDC/CI per-monitor brightness/contrast/audio and cursor-edge Follow Display on 1 swapchain.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'media',
    title: 'GSMTC, WASAPI & Shelf',
    shortLabel: 'Media & Clipboard',
    badge: 'Ctrl+Alt+V · S · P · O',
    file: 'src/sys/media.rs',
    role: 'Arbitrates active media sessions, per-app WASAPI audio, 40-item Liquid Glass Clipboard, OCR, Snip, and Color Picker.',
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
    summary:
      'Adjust per-monitor hardware brightness, contrast, and speaker volume via native Win32 DDC/CI, sync brightness across panels, and switch Extend / Copy / PC / 2nd projection.',
  },
  {
    id: 'follow-display',
    title: 'Follow Display Multi-Monitor Dock',
    category: 'Multi-Monitor',
    summary:
      'Moves cleanly to whichever monitor edge your cursor touches at native per-monitor DPI while reusing a single DirectComposition swapchain.',
  },
  {
    id: 'app-badges',
    title: 'Per-App Dock Notification Badges',
    category: 'Notifications',
    summary:
      'Live unread badges right on pinned and active dock icons, synced directly with Dynamic Island clickable toast banners and Do Not Disturb.',
  },
  {
    id: 'clipboard-manager',
    title: 'Liquid Glass Clipboard Manager',
    shortcut: 'Ctrl+Alt+V',
    category: 'Productivity',
    summary:
      '40-item / 8-image in-memory history that honors Windows clipboard exclusion formats — with instant search, filter pills, pin/delete/clear, and auto-paste.',
  },
  {
    id: 'window-snapping',
    title: 'DWM Keyboard Window Snapping',
    shortcut: 'Ctrl+Alt+Arrows · 1–4 · 0 · Enter',
    category: 'Windowing',
    summary:
      'Snap windows flush to halves, quadrants, center, or maximize/restore using native DWM invisible-border compensation.',
  },
  {
    id: 'alt-tab-3d',
    title: '3D Liquid Glass Alt-Tab Cinema Wall',
    shortcut: 'Alt+Tab',
    category: 'Windowing',
    summary:
      'Hardware-accelerated curved D3D11 3D window carousel with live GPU thumbnails, customizable tilt, scale, dim, and reflections.',
  },
  {
    id: 'spotlight-suite',
    title: 'Spotlight Unit Converter & kill <app>',
    shortcut: 'Alt+Space',
    category: 'Launcher',
    summary:
      'Instant offline unit, data, and CSS conversions, quick system actions, web search, and verified process termination via kill <app>.',
  },
  {
    id: 'screen-ocr',
    title: 'Offline Screen Text Extractor (OCR)',
    shortcut: 'Ctrl+Alt+O',
    category: 'Capture Tools',
    summary:
      'Drag over any window, image, or video frame to extract text 100% offline using native Windows WinRT OCR.',
  },
  {
    id: 'color-picker',
    title: 'Liquid Glass Color Picker',
    shortcut: 'Ctrl+Alt+P',
    category: 'Capture Tools',
    summary:
      'Pixel-accurate loupe magnifier for sampling HEX and RGB colors anywhere on multi-monitor setups straight to your clipboard.',
  },
  {
    id: 'region-snip',
    title: 'Instant Region Snip to Shelf',
    shortcut: 'Ctrl+Alt+S',
    category: 'Capture Tools',
    summary:
      'Capture any screen region directly into your Dynamic Island drag-and-drop Shelf for immediate sharing or conversion.',
  },
  {
    id: 'local-screentime',
    title: 'Local Screen Time & Mic Privacy',
    category: 'Focus & Privacy',
    summary:
      'On-device Day/Week/Month focus analytics alongside live microphone alerts, an iPhone-style orange idle dot, and 1-click mute all mics.',
  },
  {
    id: 'self-updater',
    title: '1-Click Self-Updater & Win10 Tray',
    category: 'System',
    summary:
      'Brushed-platinum dock update pill with clickable Island release banners plus native Windows 10 ToolbarWindow32 system tray support.',
  },
];
