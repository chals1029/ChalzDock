export type PlatformId = 'windows' | 'linux';
export type IslandTabId = 'music' | 'shelf' | 'ai' | 'timer' | 'weather';

export const WINDOWS_RELEASE = {
  version: 'v1.3.0',
  sizeLabel: '2.90 MiB',
  sizeBytes: '3,044,352 B',
  sha256: '25D80DABBF9C2605DB98F8A4EAEBD7A9CF3D4D647160C605C7F5BA0351F79C9D',
  downloadUrl: '/ChalzDock.exe',
  fileName: 'ChalzDock.exe',
  repoUrl: 'https://github.com/chals1029/ChalzDock',
  releaseUrl: 'https://github.com/chals1029/ChalzDock/releases/tag/v1.3.0',
  releasesUrl: 'https://github.com/chals1029/ChalzDock/releases',
} as const;

export const LINUX_RELEASE = {
  version: 'v0.2.0',
  sizeLabel: '380 KB',
  sizeBytes: '389,464 B',
  downloadUrl:
    'https://github.com/chals1029/ChalzDockLinux/releases/latest/download/chalzdock-linux-x86_64.tar.gz',
  fileName: 'chalzdock-linux-x86_64.tar.gz',
  repoUrl: 'https://github.com/chals1029/ChalzDockLinux',
  releaseUrl: 'https://github.com/chals1029/ChalzDockLinux/releases/tag/v0.2.0',
  releasesUrl: 'https://github.com/chals1029/ChalzDockLinux/releases',
  sha256Url:
    'https://github.com/chals1029/ChalzDockLinux/releases/latest/download/SHA256SUMS.txt',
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

export interface LinuxFootprintRow {
  label: string;
  chalz: string;
  chalzPct: number;
  nativeShell: string;
  nativeShellPct: number;
  electron: string;
  electronPct: number;
}

export const LINUX_FOOTPRINT_ROWS: LinuxFootprintRow[] = [
  {
    label: 'Live Wayland Memory (Ubuntu 24.04 · Sway + gtk4-layer-shell PSS)',
    chalz: '32.5 MiB PSS (10.3 MiB Private)',
    chalzPct: 14.8,
    nativeShell: '~75 MiB illustrative',
    nativeShellPct: 34.1,
    electron: '~220 MiB illustrative',
    electronPct: 100,
  },
  {
    label: 'Release Package Footprint (Verified CI Tarball vs Illustrative Bundles)',
    chalz: '380 KB (389,464 B) Verified',
    chalzPct: 0.32,
    nativeShell: '~12 MB illustrative',
    nativeShellPct: 10,
    electron: '~120 MB illustrative',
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
    chalz: '2.90 MiB single EXE (3,044,352 B)',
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
    chalz: '~2.1 MB --watchdog guard',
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

export interface LinuxSpecRow {
  id: 'packaging' | 'wayland' | 'ci';
  label: string;
  chalz: string;
  nativeShell: string;
  electron: string;
}

export const LINUX_SPEC_ROWS: LinuxSpecRow[] = [
  {
    id: 'packaging',
    label: 'Packaging / Runtime',
    chalz: '380 KB tarball · 791 KB ELF',
    nativeShell: 'App + daemon / toolkit bundle',
    electron: 'App + Chromium + Node.js',
  },
  {
    id: 'wayland',
    label: 'Wayland Compositor & Audio / Media',
    chalz: 'gtk4-layer-shell + MPRIS + PipeWire',
    nativeShell: 'Mixed X11/Wayland shell bridges',
    electron: 'Ozone / XWayland + D-Bus shims',
  },
  {
    id: 'ci',
    label: 'CI & 2-Repo Release Sync',
    chalz: 'Ubuntu 24.04 CI · 29/29 tests · 0 clippy',
    nativeShell: 'Manual distro builds',
    electron: 'Multi-runtime build matrix',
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
    badge: '2.90 MiB Single EXE',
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
    badge: 'Ctrl+Alt+S · Ctrl+Alt+P',
    file: 'src/sys/shelf.rs',
    role: 'Instant Region Snip to Island Shelf, Liquid Glass Color Picker, clipboard history, and OLE drops.',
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

export type LinuxArchNodeId =
  | 'main'
  | 'ui'
  | 'desktop'
  | 'physics'
  | 'media'
  | 'audio'
  | 'system'
  | 'config'
  | 'ci';

export interface LinuxArchNode {
  id: LinuxArchNodeId;
  title: string;
  shortLabel: string;
  badge: string;
  file: string;
  role: string;
  mascotSrc: string;
}

export const LINUX_ARCH_NODES: LinuxArchNode[] = [
  {
    id: 'main',
    title: 'chalzdock Linux Entry',
    shortLabel: 'chalzdock',
    badge: '380 KB Tarball',
    file: 'src/main.rs',
    role: 'Boots the GTK4 runtime, loads shared XDG config, and launches the Wayland dock and Dynamic Island.',
    mascotSrc: '/brand/logo.png',
  },
  {
    id: 'ui',
    title: 'GTK4 & gtk4-layer-shell',
    shortLabel: 'gtk4-layer-shell',
    badge: 'wlr-layer-shell',
    file: 'src/ui/mod.rs',
    role: 'Anchors surfaces on Hyprland, Sway, River, and Plasma Wayland with graceful floating fallback.',
    mascotSrc: '/brand/appearance.png',
  },
  {
    id: 'desktop',
    title: 'GIO .desktop App Launcher',
    shortLabel: 'GIO .desktop',
    badge: 'XDG App Scan',
    file: 'src/desktop.rs',
    role: 'Parses system and user .desktop entries, strips %u/%U/%f/%F exec codes, and filters hidden apps.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'physics',
    title: 'Spring & Cosine Physics',
    shortLabel: 'Spring Physics',
    badge: 'Shared Math',
    file: 'src/physics.rs',
    role: 'Evaluates damped Spring motion and cosine-falloff dock magnification shared with Windows.',
    mascotSrc: '/brand/dock.png',
  },
  {
    id: 'media',
    title: 'MPRIS Media Adapter',
    shortLabel: 'MPRIS Media',
    badge: 'playerctl / D-Bus',
    file: 'src/sys/media.rs',
    role: 'Tracks active MPRIS player metadata and playback status for the Dynamic Island media capsule.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'audio',
    title: 'PipeWire / PulseAudio Worker',
    shortLabel: 'PipeWire / Pulse',
    badge: 'wpctl / pactl',
    file: 'src/sys/audio.rs',
    role: 'Parses and updates sink volume and mute state through wpctl with pactl fallback.',
    mascotSrc: '/brand/island.png',
  },
  {
    id: 'system',
    title: '/proc & /sys Telemetry',
    shortLabel: '/proc & /sys',
    badge: 'Zero Daemon',
    file: 'src/sys/system.rs',
    role: 'Reads /proc/stat CPU %, /proc/meminfo RAM %, and /sys/class/power_supply battery status.',
    mascotSrc: '/brand/scan.png',
  },
  {
    id: 'config',
    title: 'Shared XDG Config Schema',
    shortLabel: 'Shared Config',
    badge: '~/.config/chalzdock',
    file: 'src/config.rs',
    role: 'Reads and persists the same config.json schema (DockPosition, DND, stacks) as Windows.',
    mascotSrc: '/brand/settings.png',
  },
  {
    id: 'ci',
    title: '2-Repo GitHub Actions Sync',
    shortLabel: '2-Repo CI Sync',
    badge: 'repository_dispatch',
    file: '.github/workflows/ci-release.yml',
    role: 'Runs Ubuntu 24.04 clippy (-D warnings) and 22/22 unit tests, syncing on Windows v* releases.',
    mascotSrc: '/brand/settings.png',
  },
];

export interface V130Highlight {
  id: string;
  title: string;
  shortcut?: string;
  summary: string;
}

export const V130_HIGHLIGHTS: V130Highlight[] = [
  {
    id: 'preview-controls',
    title: 'Live Window Preview Controls',
    summary:
      'DockDoor-style live thumbnails with Always-on-Top Pin, flush Snap Left/Right, Minimize, and Close.',
  },
  {
    id: 'color-picker',
    title: 'Liquid Glass Color Picker',
    shortcut: 'Ctrl+Alt+P',
    summary:
      'Pixel-accurate desktop loupe with smoked-glass HUD and instant HEX or RGB clipboard copy.',
  },
  {
    id: 'region-snip',
    title: 'Instant Region Snip → Shelf',
    shortcut: 'Ctrl+Alt+S',
    summary:
      'Capture any screen region and drop it directly onto the Dynamic Island Shelf for drag-and-drop.',
  },
  {
    id: 'pill-huds',
    title: 'Glanceable Pill & System HUDs',
    summary:
      'Idle Liquid Glass status pill plus Alcove-style Brightness, Caps/Num Lock, Bluetooth, and Charging HUDs.',
  },
  {
    id: 'focus-update',
    title: 'Focus / DND & Smart Windows Update',
    summary:
      'One-click Do Not Disturb silence plus pending-reboot badge for Update & Restart or Update & Shut Down.',
  },
  {
    id: 'edges-stacks',
    title: '4-Edge Dock & Customizable Stacks',
    summary:
      'Pin the dock to any screen edge with colorful customizable folder stacks and a global shortcuts suite.',
  },
];

export type LinuxDistroId = 'arch' | 'fedora' | 'ubuntu';

export interface LinuxInstallSpec {
  id: LinuxDistroId;
  label: string;
  depsCmd: string;
  runCmd: string;
  note: string;
}

export const LINUX_INSTALL_COMMANDS: LinuxInstallSpec[] = [
  {
    id: 'arch',
    label: 'Arch',
    depsCmd: 'sudo pacman -S --needed base-devel pkgconf gtk4 gtk4-layer-shell playerctl wireplumber',
    runCmd:
      'curl -fsSL https://github.com/chals1029/ChalzDockLinux/releases/latest/download/chalzdock-linux-x86_64.tar.gz | tar -xz && ./chalzdock',
    note: 'Installs GTK4, gtk4-layer-shell, MPRIS (playerctl), and PipeWire tools from official repos.',
  },
  {
    id: 'fedora',
    label: 'Fedora',
    depsCmd: 'sudo dnf install gcc pkgconf-pkg-config gtk4-devel gtk4-layer-shell-devel playerctl wireplumber',
    runCmd:
      'curl -fsSL https://github.com/chals1029/ChalzDockLinux/releases/latest/download/chalzdock-linux-x86_64.tar.gz | tar -xz && ./chalzdock',
    note: 'Installs GTK4, Wayland layer-shell headers, playerctl, and WirePlumber for PipeWire control.',
  },
  {
    id: 'ubuntu',
    label: 'Ubuntu 24.04',
    depsCmd:
      'sudo apt-get update && sudo apt-get install -y build-essential pkg-config git libgtk-4-dev libwayland-dev wayland-protocols meson ninja-build gobject-introspection libgirepository1.0-dev && rm -rf /tmp/gtk4-layer-shell && git clone --branch v1.0.4 --depth 1 https://github.com/wmww/gtk4-layer-shell.git /tmp/gtk4-layer-shell && meson setup /tmp/gtk4-layer-shell/build /tmp/gtk4-layer-shell -Dvapi=false -Dintrospection=false && ninja -C /tmp/gtk4-layer-shell/build && sudo ninja -C /tmp/gtk4-layer-shell/build install && sudo ldconfig',
    runCmd:
      'curl -fsSL https://github.com/chals1029/ChalzDockLinux/releases/latest/download/chalzdock-linux-x86_64.tar.gz | tar -xz && ./chalzdock',
    note: 'Ubuntu 24.04 builds gtk4-layer-shell v1.0.4 from source (identical to the verified CI workflow).',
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
