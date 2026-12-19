export type IslandTabId = 'music' | 'shelf' | 'ai' | 'timer' | 'weather';

export const WINDOWS_RELEASE = {
  version: 'v1.6.0',
  sizeLabel: '3.36 MiB',
  sizeBytes: '3,518,976 B',
  sha256: '3D90314F8BEB622690A142B1813D7026D1FD82CA45BFEE4F169AA7E611800B70',
  downloadUrl: '/ChalzDock.exe',
  fileName: 'ChalzDock.exe',
  repoUrl: 'https://github.com/chals1029/ChalzDock',
  releaseUrl: 'https://github.com/chals1029/ChalzDock/releases/tag/v1.6.0',
  releasesUrl: 'https://github.com/chals1029/ChalzDock/releases',
} as const;

export interface DockAppSpec {
  id: string;
  label: string;
  running: boolean;
  tint: string;
}

export const HERO_DOCK_APPS: DockAppSpec[] = [
  { id: 'finder', label: 'Files', running: true, tint: '#38BDF8' },
  { id: 'browser', label: 'Brave', running: true, tint: '#FB7185' },
  { id: 'code', label: 'VS Code', running: true, tint: '#60A5FA' },
  { id: 'terminal', label: 'Terminal', running: true, tint: '#E4E4E7' },
  { id: 'music', label: 'Apple Music', running: true, tint: '#F43F5E' },
  { id: 'zeron', label: 'Zeron', running: true, tint: '#A5F3FC' },
  { id: 'settings', label: 'Settings', running: false, tint: '#CBD5E1' },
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
    label: 'Private Memory (v0.1.0 5s Cold Idle Sample)',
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
    label: 'Private Memory (v0.1.0 Active Popups Sample)',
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
    chalz: '3.36 MiB single EXE (3,518,976 B)',
    wpf: 'App + .NET runtime',
    electron: 'App + Chromium bundle',
  },
  {
    id: 'pacing',
    label: 'Event Pacing / GPU',
    chalz: '150 ms MsgWait sleep',
    wpf: 'Managed dispatcher loop',
    electron: 'Chromium Blink loop',
  },
];

export const ARCH_SPEC_ROWS_ACTIVE: ArchSpecRow[] = [
  {
    id: 'packaging',
    label: 'Packaging / Runtime',
    chalz: '~2.3 MB --watchdog guard',
    wpf: 'External helper process',
    electron: 'Multi-process renderer tree',
  },
  {
    id: 'pacing',
    label: 'Event Pacing / GPU',
    chalz: '10s LazyPopup<T> reap (2s poll)',
    wpf: 'Retained in GC heap',
    electron: 'Persistent renderer surface',
  },
];

export type ArchNodeId =
  | 'root'
  | 'watchdog'
  | 'taskbar'
  | 'loop'
  | 'dcomp'
  | 'reap'
  | 'gsmtc'
  | 'wasapi'
  | 'shelf'
  | 'storage';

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
    badge: '3.21 MiB Single EXE',
    file: 'src/main.rs',
    role: 'Branches early into --watchdog or initializes the single-instance Win32 UI thread.',
    mascotSrc: '/brand/logo.png',
  },
  {
    id: 'watchdog',
    title: 'Self-Hosted --watchdog',
    shortLabel: '--watchdog',
    badge: '~2.1 MB Private RAM',
    file: 'src/main.rs',
    role: 'Blocks in kernel WaitForSingleObject(INFINITE) until main process exit.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'taskbar',
    title: 'Shell_TrayWnd Guard',
    shortLabel: 'Shell_TrayWnd',
    badge: 'Instant Restore',
    file: 'src/shell/taskbar.rs',
    role: 'Restores the native Windows taskbar on crash and pauses overlays in fullscreen games.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'loop',
    title: 'Adaptive Win32 Loop',
    shortLabel: 'Win32 Loop',
    badge: '150ms ↔ DwmFlush',
    file: 'src/main.rs',
    role: 'Locks to DwmFlush VSync during springs or drag, then drops to 150ms MsgWait sleep.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'dcomp',
    title: 'D3D11 HLSL Liquid Glass & DComp',
    shortLabel: 'D3D11 / HLSL Glass',
    badge: 'Zero WebView',
    file: 'src/gfx/dcomp.rs',
    role: 'Presents per-pixel alpha DXGI swapchains with custom D3D11 HLSL Liquid Glass shaders or Acrylic.',
    mascotSrc: '/brand/appearance.png',
  },
  {
    id: 'reap',
    title: 'LazyPopup<T> Reaper',
    shortLabel: 'LazyPopup (10s)',
    badge: '10s threshold (2s poll)',
    file: 'src/main.rs',
    role: 'Allocates popup GPU surfaces on first open and frees them after a 10s idle threshold (2s poll).',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'gsmtc',
    title: 'GSMTC Media Poller',
    shortLabel: 'GSMTC',
    badge: 'Playing Priority',
    file: 'src/sys/media.rs',
    role: 'Arbitrates multi-session Windows media so active playback wins Dynamic Island focus.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'wasapi',
    title: 'WASAPI Audio Worker',
    shortLabel: 'WASAPI',
    badge: 'Per-App Endpoints',
    file: 'src/sys/audio.rs',
    role: 'Reads per-app volume sliders and audio endpoints off the UI thread.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'shelf',
    title: 'Screen Tools & Drag Shelf',
    shortLabel: 'Screen Tools & Shelf',
    badge: 'Ctrl+Alt+S · P · O',
    file: 'src/sys/shelf.rs',
    role: 'Offline WinRT OCR, Instant Region Snip to Island Shelf, Liquid Glass Color Picker, and OLE drops.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'storage',
    title: 'Allowlisted Cache Scanner',
    shortLabel: 'Storage',
    badge: 'Safe Paths Only',
    file: 'src/sys/storage.rs',
    role: 'Scans and cleans user-approved Temp, Browser, and Dev caches on demand.',
    mascotSrc: '/brand/scan.png',
  },
];

export interface ReleaseHighlight {
  id: string;
  title: string;
  shortcut?: string;
  summary: string;
}

export const V150_HIGHLIGHTS: ReleaseHighlight[] = [
  {
    id: 'alt-tab-3d',
    title: 'Liquid Glass 3D Cinema Alt-Tab',
    shortcut: 'Alt+Tab',
    summary:
      'Hardware-accelerated curved D3D11 3D window carousel with live GPU previews and custom tilt, scale, dim, and reflections.',
  },
  {
    id: 'modular-widgets',
    title: '10-Widget Modular Dock & Island Suite',
    summary:
      'Place Now Playing, 3D Weather, AI Quota rings, Focus Timer, Shelf, Awake, Battery, Quick Tools, and DND on Island or Dock.',
  },
  {
    id: 'mic-privacy',
    title: 'Live Mic Privacy Alerts & 1-Click Mute',
    summary:
      'Dynamic Island live mic toast, iPhone-style orange idle dot, and macOS-style Control Center banner muting all active mics.',
  },
  {
    id: 'win10-tray-update',
    title: 'Win10 System Tray & 1-Click Updater',
    summary:
      'Native Windows 10 ToolbarWindow32 tray icon support plus a brushed-platinum Dock update button and clickable Island banner.',
  },
  {
    id: 'ocr-extract',
    title: 'Offline Screen OCR, Color Picker & Snip',
    shortcut: 'Ctrl+Alt+O · P · S',
    summary:
      'Copy on-screen text offline via native Windows WinRT OCR, pick HEX/RGB colors, or snip regions straight to your Shelf.',
  },
  {
    id: 'preview-controls',
    title: 'Live Window Previews & Audio Switcher',
    summary:
      'DockDoor-style live thumbnails with Always-on-Top Pin, flush Snap Left/Right, Minimize, Close, and Island audio output.',
  },
];

export interface CacheTarget {
  id: string;
  label: string;
  path: string;
  sizeLabel: string;
  ratio: number;
}

export const CACHE_TARGETS: CacheTarget[] = [
  {
    id: 'temp',
    label: 'Windows Temp',
    path: '%LOCALAPPDATA%\\Temp',
    sizeLabel: '1.42 GB',
    ratio: 0.66,
  },
  {
    id: 'browser',
    label: 'Browser Cache',
    path: 'Edge / Brave Code Cache',
    sizeLabel: '840 MB',
    ratio: 0.42,
  },
  {
    id: 'dev',
    label: 'Dev Artifacts',
    path: 'Cargo / npm / NuGet cache',
    sizeLabel: '2.15 GB',
    ratio: 1,
  },
];

export interface TrayItem {
  id: string;
  name: string;
  status: string;
}

export const TRAY_ITEMS: TrayItem[] = [
  { id: 'wifi', name: 'Wi-Fi', status: '6E' },
  { id: 'bt', name: 'Bluetooth', status: 'On' },
  { id: 'vol', name: 'Audio', status: '64%' },
  { id: 'mic', name: 'Mic', status: 'Ready' },
  { id: 'vpn', name: 'WireGuard', status: 'Idle' },
  { id: 'gpu', name: 'DXGI', status: '120Hz' },
  { id: 'bat', name: 'Power', status: 'AC' },
  { id: 'guard', name: 'Watchdog', status: '~2.1MB' },
];
