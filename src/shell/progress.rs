use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextW, GetWindowThreadProcessId, IsWindow,
};

#[allow(dead_code)]
pub const MAX_LIVE_ACTIVITIES: usize = 8;
const MAX_TRACKED_WINDOWS: usize = 128;
const PROGRESS_SCALE_MAX: f32 = 65534.0;
const COMPLETION_PROGRESS_THRESHOLD: f32 = 0.90;
const COMPLETION_MIN_DURATION: Duration = Duration::from_millis(1500);
const COMPLETED_RETENTION: Duration = Duration::from_secs(5);
const STALE_TIMEOUT: Duration = Duration::from_secs(120);

/// Taskbar progress state mirrored from `ITaskbarList3::SetProgressState`,
/// plus a derived `Completed` state for short completion celebrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressState {
    NoProgress,
    Indeterminate,
    Normal,
    Error,
    Paused,
    Completed,
}

#[allow(dead_code)]
impl ProgressState {
    /// Maps Win32 `TBPFLAG` wire flags (`WM_USER + 65`) safely, masking the low nibble
    /// and ignoring unknown high bits.
    pub fn from_tbp_flags(tbp_flags: usize) -> Self {
        match tbp_flags & 0x0F {
            0x0 => Self::NoProgress,
            0x1 => Self::Indeterminate,
            0x2 => Self::Normal,
            0x4 => Self::Error,
            0x8 => Self::Paused,
            f if (f & 0x4) != 0 => Self::Error,
            f if (f & 0x8) != 0 => Self::Paused,
            f if (f & 0x2) != 0 => Self::Normal,
            f if (f & 0x1) != 0 => Self::Indeterminate,
            _ => Self::NoProgress,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Indeterminate | Self::Normal | Self::Error | Self::Paused
        )
    }
}

/// A live or recently completed taskbar progress activity tracked for one HWND.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct LiveActivityItem {
    pub hwnd: isize,
    pub pid: u32,
    pub exe_key: String,
    pub app_name: String,
    pub title: String,
    pub state: ProgressState,
    pub progress: f32,
    pub updated_at: Instant,
    pub completed_at: Option<Instant>,
}

/// Aggregated Dock icon progress badge keyed by canonical lowercase `exe_key`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockProgressBadge {
    pub progress: f32,
    pub state: ProgressState,
}

/// Snapshot consumed by the Island and Dock UI layers.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct LiveProgressSnapshot {
    pub items: Vec<LiveActivityItem>,
    pub dock_badges: HashMap<String, DockProgressBadge>,
    pub hwnd_badges: HashMap<isize, DockProgressBadge>,
    pub pid_badges: HashMap<u32, DockProgressBadge>,
    pub version: u64,
}

#[allow(dead_code)]
impl LiveProgressSnapshot {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.hwnd_badges.is_empty()
    }

    /// Finds an exact badge match by window handle (covers all tracked windows, even beyond top 8).
    pub fn badge_for_hwnd(&self, hwnd: isize) -> Option<DockProgressBadge> {
        self.hwnd_badges.get(&hwnd).copied()
    }

    /// Aggregates a badge across all tracked windows owned by `pid` (covers all tracked windows).
    pub fn badge_for_pid(&self, pid: u32) -> Option<DockProgressBadge> {
        if pid == 0 {
            return None;
        }
        self.pid_badges.get(&pid).copied()
    }

    /// Resolves the best progress badge for a Dock item:
    /// 1. Exact HWND match against `hwnds` (handles multi-instance, UWP, and >8 active windows).
    /// 2. Canonical lowercase stem match on `exe_path`, `launch_target`, or `app_name`.
    pub fn badge_for_dock_item(
        &self,
        hwnds: &[isize],
        exe_path: &str,
        launch_target: &str,
        app_name: &str,
    ) -> Option<DockProgressBadge> {
        if self.hwnd_badges.is_empty() && self.dock_badges.is_empty() {
            return None;
        }
        if !hwnds.is_empty() {
            let matching: Vec<DockProgressBadge> = hwnds
                .iter()
                .filter_map(|hwnd| self.hwnd_badges.get(hwnd).copied())
                .collect();
            if let Some(badge) = aggregate_badge_values(&matching) {
                return Some(badge);
            }
        }
        for candidate in [exe_path, launch_target, app_name] {
            let key = canonical_exe_key(candidate);
            if !key.is_empty() {
                if let Some(&badge) = self.dock_badges.get(&key) {
                    return Some(badge);
                }
            }
        }
        None
    }
}

/// Resolved process/window metadata supplied to the tracker on first sight of an HWND.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowMeta {
    pub pid: u32,
    pub exe_key: String,
    pub app_name: String,
    pub title: String,
}

#[derive(Debug, Clone)]
struct TrackedEntry {
    item: LiveActivityItem,
    started_at: Instant,
}

/// Lock-safe, zero-idle-overhead tracker for `ITaskbarList3` progress messages.
///
/// Main loop callers can check `version()` and `is_empty()` in O(1) via atomics and only
/// take a snapshot when the version changed or while `!is_empty()`.
pub struct LiveProgressTracker {
    entries: Mutex<HashMap<isize, TrackedEntry>>,
    version: AtomicU64,
    count: AtomicUsize,
}

impl Default for LiveProgressTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl LiveProgressTracker {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            version: AtomicU64::new(0),
            count: AtomicUsize::new(0),
        }
    }

    /// Monotonic mutation counter for O(1) lock-free dirty detection.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// O(1) lock-free emptiness check for zero-overhead idle polling.
    pub fn is_empty(&self) -> bool {
        self.count.load(Ordering::Acquire) == 0
    }

    /// O(1) lock-free count of currently tracked entries.
    pub fn len(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    /// Clears all tracked entries (e.g. on proxy shutdown or reset).
    pub fn clear(&self) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !map.is_empty() {
            map.clear();
            self.count.store(0, Ordering::Release);
            self.version.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Records `WM_USER + 64` (`SetProgressValue`: `wp = hwnd`, `lp = scaled 0..=65534`).
    pub fn record_value(&self, hwnd: isize, raw_value: usize) {
        self.record_value_at(hwnd, raw_value, Instant::now(), resolve_win32_meta);
    }

    /// Records `WM_USER + 65` (`SetProgressState`: `wp = hwnd`, `lp = TBPFLAG`).
    pub fn record_state(&self, hwnd: isize, tbp_flags: usize) {
        self.record_state_at(
            hwnd,
            tbp_flags,
            Instant::now(),
            is_win32_window_alive,
            resolve_win32_meta,
        );
    }

    /// Prunes expired/dead/stale entries, refreshes live cross-process window titles,
    /// and returns the sorted snapshot + Dock progress badges.
    pub fn snapshot_and_prune(&self) -> LiveProgressSnapshot {
        let mut snap = self.prune_at(Instant::now(), is_win32_window_alive);
        if !snap.items.is_empty() {
            let own_pid = std::process::id();
            let mut refreshed_titles = Vec::new();
            for item in &mut snap.items {
                if item.pid != 0 && item.pid != own_pid {
                    let title = read_window_title(item.hwnd);
                    if !title.is_empty() && title != item.title {
                        item.title = title.clone();
                        refreshed_titles.push((item.hwnd, title));
                    }
                }
            }
            if !refreshed_titles.is_empty() {
                let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
                for (hwnd, title) in refreshed_titles {
                    if let Some(entry) = map.get_mut(&hwnd) {
                        entry.item.title = title;
                    }
                }
            }
        }
        snap
    }

    /// Deterministic seam for recording a progress value at `now`.
    pub fn record_value_at<F>(
        &self,
        hwnd: isize,
        raw_value: usize,
        now: Instant,
        resolve_meta: F,
    ) where
        F: FnOnce(isize) -> WindowMeta,
    {
        if hwnd == 0 {
            return;
        }
        let progress = ((raw_value as f32) / PROGRESS_SCALE_MAX).clamp(0.0, 1.0);

        // Fast path: update existing entry without resolving process metadata.
        // Per Win32 ITaskbarList3::SetProgressValue semantics, calling SetProgressValue while
        // NoProgress, Completed, or Indeterminate automatically transitions to Normal (even for 0).
        {
            let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = map.get_mut(&hwnd) {
                match entry.item.state {
                    ProgressState::NoProgress | ProgressState::Completed => {
                        entry.item.state = ProgressState::Normal;
                        entry.item.progress = progress;
                        entry.item.updated_at = now;
                        entry.item.completed_at = None;
                        entry.started_at = now;
                        self.version.fetch_add(1, Ordering::AcqRel);
                    }
                    ProgressState::Indeterminate => {
                        entry.item.state = ProgressState::Normal;
                        entry.item.progress = progress;
                        entry.item.updated_at = now;
                        self.version.fetch_add(1, Ordering::AcqRel);
                    }
                    ProgressState::Normal | ProgressState::Error | ProgressState::Paused => {
                        let changed = (entry.item.progress - progress).abs() > 0.0;
                        entry.item.progress = progress;
                        entry.item.updated_at = now;
                        if changed {
                            self.version.fetch_add(1, Ordering::AcqRel);
                        }
                    }
                }
                return;
            }
        }

        // Resolve process/window metadata outside the lock.
        let meta = resolve_meta(hwnd);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get_mut(&hwnd) {
            if matches!(
                entry.item.state,
                ProgressState::NoProgress | ProgressState::Completed | ProgressState::Indeterminate
            ) {
                if matches!(
                    entry.item.state,
                    ProgressState::NoProgress | ProgressState::Completed
                ) {
                    entry.started_at = now;
                    entry.item.completed_at = None;
                }
                entry.item.state = ProgressState::Normal;
            }
            entry.item.progress = progress;
            entry.item.updated_at = now;
        } else {
            evict_if_full(&mut map);
            map.insert(
                hwnd,
                TrackedEntry {
                    item: LiveActivityItem {
                        hwnd,
                        pid: meta.pid,
                        exe_key: meta.exe_key,
                        app_name: meta.app_name,
                        title: meta.title,
                        state: ProgressState::Normal,
                        progress,
                        updated_at: now,
                        completed_at: None,
                    },
                    started_at: now,
                },
            );
            self.count.store(map.len(), Ordering::Release);
        }
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    /// Deterministic seam for recording a progress state transition at `now`.
    pub fn record_state_at<A, F>(
        &self,
        hwnd: isize,
        tbp_flags: usize,
        now: Instant,
        is_window_alive: A,
        resolve_meta: F,
    ) where
        A: FnOnce(isize) -> bool,
        F: FnOnce(isize) -> WindowMeta,
    {
        if hwnd == 0 {
            return;
        }
        let new_state = ProgressState::from_tbp_flags(tbp_flags);

        if new_state == ProgressState::NoProgress {
            // Check if an active entry might qualify for completion pop before calling IsWindow.
            let candidate_for_completion = {
                let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
                let Some(entry) = map.get(&hwnd) else {
                    return;
                };
                if entry.item.state == ProgressState::Completed {
                    return;
                }
                let eligible_state = matches!(
                    entry.item.state,
                    ProgressState::Normal | ProgressState::Indeterminate
                );
                let reached_threshold = entry.item.progress >= COMPLETION_PROGRESS_THRESHOLD;
                let ran_long_enough =
                    now.saturating_duration_since(entry.started_at) >= COMPLETION_MIN_DURATION;
                if eligible_state && (reached_threshold || ran_long_enough) {
                    true
                } else {
                    map.remove(&hwnd);
                    self.count.store(map.len(), Ordering::Release);
                    self.version.fetch_add(1, Ordering::AcqRel);
                    return;
                }
            };

            let alive = candidate_for_completion && is_window_alive(hwnd);
            let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = map.get_mut(&hwnd) {
                if alive
                    && matches!(
                        entry.item.state,
                        ProgressState::Normal | ProgressState::Indeterminate
                    )
                {
                    entry.item.state = ProgressState::Completed;
                    entry.item.progress = 1.0;
                    entry.item.updated_at = now;
                    entry.item.completed_at = Some(now);
                    self.version.fetch_add(1, Ordering::AcqRel);
                } else if entry.item.state != ProgressState::Completed {
                    map.remove(&hwnd);
                    self.count.store(map.len(), Ordering::Release);
                    self.version.fetch_add(1, Ordering::AcqRel);
                }
            }
            return;
        }

        // Fast path: entry already tracked.
        {
            let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = map.get_mut(&hwnd) {
                let prev = entry.item.state;
                if matches!(prev, ProgressState::NoProgress | ProgressState::Completed) {
                    entry.started_at = now;
                    entry.item.completed_at = None;
                    entry.item.progress = 0.0;
                }
                entry.item.state = new_state;
                entry.item.updated_at = now;
                if prev != new_state {
                    self.version.fetch_add(1, Ordering::AcqRel);
                }
                return;
            }
        }

        // New entry: resolve metadata outside the lock.
        let meta = resolve_meta(hwnd);
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = map.get_mut(&hwnd) {
            let prev = entry.item.state;
            if matches!(prev, ProgressState::NoProgress | ProgressState::Completed) {
                entry.started_at = now;
                entry.item.completed_at = None;
                entry.item.progress = 0.0;
            }
            entry.item.state = new_state;
            entry.item.updated_at = now;
            if prev != new_state {
                self.version.fetch_add(1, Ordering::AcqRel);
            }
        } else {
            evict_if_full(&mut map);
            map.insert(
                hwnd,
                TrackedEntry {
                    item: LiveActivityItem {
                        hwnd,
                        pid: meta.pid,
                        exe_key: meta.exe_key,
                        app_name: meta.app_name,
                        title: meta.title,
                        state: new_state,
                        progress: 0.0,
                        updated_at: now,
                        completed_at: None,
                    },
                    started_at: now,
                },
            );
            self.count.store(map.len(), Ordering::Release);
            self.version.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Deterministic seam for pruning and snapshotting at `now`.
    pub fn prune_at<A>(&self, now: Instant, is_window_alive: A) -> LiveProgressSnapshot
    where
        A: Fn(isize) -> bool,
    {
        // Collect HWNDs first so we never invoke `is_window_alive` under the lock.
        let hwnds: Vec<isize> = {
            let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            if map.is_empty() {
                return LiveProgressSnapshot {
                    items: Vec::new(),
                    dock_badges: HashMap::new(),
                    hwnd_badges: HashMap::new(),
                    pid_badges: HashMap::new(),
                    version: self.version.load(Ordering::Acquire),
                };
            }
            map.keys().copied().collect()
        };

        let dead_hwnds: Vec<isize> = hwnds
            .into_iter()
            .filter(|&hwnd| !is_window_alive(hwnd))
            .collect();

        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let before = map.len();
        for hwnd in dead_hwnds {
            map.remove(&hwnd);
        }
        map.retain(|_, entry| {
            if entry.item.state == ProgressState::Completed {
                let Some(done_at) = entry.item.completed_at else {
                    return false;
                };
                now.saturating_duration_since(done_at) < COMPLETED_RETENTION
            } else {
                now.saturating_duration_since(entry.item.updated_at) < STALE_TIMEOUT
            }
        });

        let version = if map.len() != before {
            self.count.store(map.len(), Ordering::Release);
            self.version.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            self.version.load(Ordering::Acquire)
        };

        let mut items: Vec<LiveActivityItem> = map.values().map(|e| e.item.clone()).collect();
        drop(map);

        items.sort_by(|a, b| {
            let a_done = a.state == ProgressState::Completed;
            let b_done = b.state == ProgressState::Completed;
            a_done
                .cmp(&b_done)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.hwnd.cmp(&b.hwnd))
        });

        let dock_badges = build_dock_badges(&items);
        let hwnd_badges = build_hwnd_badges(&items);
        let pid_badges = build_pid_badges(&items);

        LiveProgressSnapshot {
            items,
            dock_badges,
            hwnd_badges,
            pid_badges,
            version,
        }
    }
}

static LIVE_PROGRESS_TRACKER: LazyLock<LiveProgressTracker> =
    LazyLock::new(LiveProgressTracker::new);

/// Global singleton tracker fed by `taskband_proxy` and polled by the Island / Dock UI.
pub fn live_progress_tracker() -> &'static LiveProgressTracker {
    &LIVE_PROGRESS_TRACKER
}

fn evict_if_full(map: &mut HashMap<isize, TrackedEntry>) {
    if map.len() < MAX_TRACKED_WINDOWS {
        return;
    }
    // Prefer evicting the oldest Completed entry; otherwise the stalest active entry.
    let victim = map
        .iter()
        .min_by_key(|(&hwnd, entry)| {
            (
                entry.item.state != ProgressState::Completed,
                entry.item.updated_at,
                hwnd,
            )
        })
        .map(|(&hwnd, _)| hwnd);
    if let Some(hwnd) = victim {
        map.remove(&hwnd);
    }
}

fn build_dock_badges(items: &[LiveActivityItem]) -> HashMap<String, DockProgressBadge> {
    let mut grouped: HashMap<&str, Vec<&LiveActivityItem>> = HashMap::new();
    for item in items {
        if !item.exe_key.is_empty() {
            grouped.entry(item.exe_key.as_str()).or_default().push(item);
        }
    }
    let mut badges = HashMap::with_capacity(grouped.len());
    for (key, group) in grouped {
        if let Some(badge) = aggregate_badges(&group) {
            badges.insert(key.to_string(), badge);
        }
    }
    badges
}

fn build_hwnd_badges(items: &[LiveActivityItem]) -> HashMap<isize, DockProgressBadge> {
    let mut badges = HashMap::with_capacity(items.len());
    for item in items {
        badges.insert(
            item.hwnd,
            DockProgressBadge {
                progress: item.progress,
                state: item.state,
            },
        );
    }
    badges
}

fn build_pid_badges(items: &[LiveActivityItem]) -> HashMap<u32, DockProgressBadge> {
    let mut grouped: HashMap<u32, Vec<&LiveActivityItem>> = HashMap::new();
    for item in items {
        if item.pid != 0 {
            grouped.entry(item.pid).or_default().push(item);
        }
    }
    let mut badges = HashMap::with_capacity(grouped.len());
    for (pid, group) in grouped {
        if let Some(badge) = aggregate_badges(&group) {
            badges.insert(pid, badge);
        }
    }
    badges
}

fn aggregate_badges(items: &[&LiveActivityItem]) -> Option<DockProgressBadge> {
    let values: Vec<DockProgressBadge> = items
        .iter()
        .map(|i| DockProgressBadge {
            progress: i.progress,
            state: i.state,
        })
        .collect();
    aggregate_badge_values(&values)
}

fn aggregate_badge_values(items: &[DockProgressBadge]) -> Option<DockProgressBadge> {
    if items.is_empty() {
        return None;
    }
    // Priority: Error > Paused > Normal (averaged) > Indeterminate > Completed.
    if let Some(err) = items.iter().find(|i| i.state == ProgressState::Error) {
        return Some(*err);
    }
    if let Some(paused) = items.iter().find(|i| i.state == ProgressState::Paused) {
        return Some(*paused);
    }
    let mut normal_sum = 0.0f32;
    let mut normal_count = 0u32;
    for item in items {
        if item.state == ProgressState::Normal {
            normal_sum += item.progress;
            normal_count += 1;
        }
    }
    if normal_count > 0 {
        return Some(DockProgressBadge {
            progress: (normal_sum / normal_count as f32).clamp(0.0, 1.0),
            state: ProgressState::Normal,
        });
    }
    if items.iter().any(|i| i.state == ProgressState::Indeterminate) {
        return Some(DockProgressBadge {
            progress: 0.0,
            state: ProgressState::Indeterminate,
        });
    }
    if items.iter().any(|i| i.state == ProgressState::Completed) {
        return Some(DockProgressBadge {
            progress: 1.0,
            state: ProgressState::Completed,
        });
    }
    None
}

/// Canonical lowercase stem extracted from an executable path or app name for Dock matching.
#[allow(dead_code)]
pub fn canonical_exe_key(path_or_name: &str) -> String {
    let trimmed = path_or_name.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| trimmed.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or_else(|| trimmed.to_string())
        .replace('/', "\\");
    Path::new(&normalized)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(normalized.as_str())
        .trim()
        .to_ascii_lowercase()
}

fn display_app_name_from_path(exe_path: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if stem.is_empty() {
        return "App".to_string();
    }
    if stem.chars().all(|c| !c.is_uppercase()) {
        let mut chars = stem.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => "App".to_string(),
        }
    } else {
        stem.to_string()
    }
}

fn is_win32_window_alive(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsWindow(HWND(hwnd as *mut c_void)).as_bool() }
}

fn read_window_title(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(HWND(hwnd as *mut c_void), &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
        .trim()
        .to_string()
}

fn query_exe_path_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

fn resolve_win32_meta(hwnd: isize) -> WindowMeta {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid));
    }
    let exe_path = query_exe_path_for_pid(pid).unwrap_or_default();
    let exe_key = if exe_path.is_empty() {
        if pid != 0 {
            format!("pid:{pid}")
        } else {
            String::new()
        }
    } else {
        canonical_exe_key(&exe_path)
    };
    let app_name = display_app_name_from_path(&exe_path);
    let title = if pid != 0 && pid != std::process::id() {
        read_window_title(hwnd)
    } else {
        String::new()
    };
    WindowMeta {
        pid,
        exe_key,
        app_name,
        title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(pid: u32, key: &str, app: &str, title: &str) -> WindowMeta {
        WindowMeta {
            pid,
            exe_key: key.to_string(),
            app_name: app.to_string(),
            title: title.to_string(),
        }
    }

    #[test]
    fn tbp_flags_mapping_masks_unknown_high_bits() {
        assert_eq!(ProgressState::from_tbp_flags(0), ProgressState::NoProgress);
        assert_eq!(
            ProgressState::from_tbp_flags(1),
            ProgressState::Indeterminate
        );
        assert_eq!(ProgressState::from_tbp_flags(2), ProgressState::Normal);
        assert_eq!(ProgressState::from_tbp_flags(4), ProgressState::Error);
        assert_eq!(ProgressState::from_tbp_flags(8), ProgressState::Paused);
        // High unknown bits must be ignored safely
        assert_eq!(
            ProgressState::from_tbp_flags(0xF0 | 2),
            ProgressState::Normal
        );
        assert_eq!(
            ProgressState::from_tbp_flags(0x1000),
            ProgressState::NoProgress
        );
        // Multiple low bits prioritize Error > Paused > Normal > Indeterminate
        assert_eq!(ProgressState::from_tbp_flags(4 | 2), ProgressState::Error);
        assert_eq!(ProgressState::from_tbp_flags(8 | 2), ProgressState::Paused);
    }

    #[test]
    fn record_value_scales_clamps_and_promotes_to_normal() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();
        assert!(tracker.is_empty());
        assert_eq!(tracker.version(), 0);

        // Per Win32 ITaskbarList3::SetProgressValue semantics, value == 0 promotes NoProgress -> Normal
        tracker.record_value_at(100, 0, t0, |_| meta(10, "chrome", "Chrome", "Downloads"));
        assert!(!tracker.is_empty());
        assert_eq!(tracker.version(), 1);
        let snap0 = tracker.prune_at(t0, |_| true);
        assert_eq!(snap0.items.len(), 1);
        assert_eq!(snap0.items[0].state, ProgressState::Normal);
        assert_eq!(snap0.items[0].progress, 0.0);

        // Value == 0 also promotes Indeterminate -> Normal
        tracker.record_state_at(
            101,
            1, // Indeterminate
            t0,
            |_| true,
            |_| meta(11, "edge", "Edge", "Downloading"),
        );
        tracker.record_value_at(101, 0, t0 + Duration::from_millis(10), |_| unreachable!());
        let snap_indet = tracker.prune_at(t0 + Duration::from_millis(10), |_| true);
        assert_eq!(
            snap_indet.badge_for_hwnd(101),
            Some(DockProgressBadge {
                progress: 0.0,
                state: ProgressState::Normal,
            })
        );

        // Non-zero value scales linearly across 0..=65534
        tracker.record_value_at(100, 32767, t0 + Duration::from_millis(20), |_| {
            unreachable!()
        });
        let snap = tracker.prune_at(t0 + Duration::from_millis(20), |_| true);
        let chrome = snap.badge_for_hwnd(100).unwrap();
        assert_eq!(chrome.state, ProgressState::Normal);
        assert!((chrome.progress - 0.5).abs() < 0.001);

        // Overflow raw value clamps to 1.0
        tracker.record_value_at(100, 999_999, t0 + Duration::from_millis(50), |_| {
            unreachable!()
        });
        let snap = tracker.prune_at(t0 + Duration::from_millis(50), |_| true);
        assert_eq!(snap.badge_for_hwnd(100).unwrap().progress, 1.0);
    }

    #[test]
    fn completion_pop_triggers_at_90_percent_and_expires_after_5s() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();

        // Fast job (< 1.5s) that reaches >= 90% triggers Completed for 5.0s
        tracker.record_value_at(200, 60000, t0, |_| meta(20, "7zfm", "7-Zip", "Extracting"));
        let t1 = t0 + Duration::from_millis(400);
        tracker.record_state_at(200, 0, t1, |_| true, |_| unreachable!());

        let snap = tracker.prune_at(t1 + Duration::from_secs(4), |_| true);
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].state, ProgressState::Completed);
        assert_eq!(snap.items[0].progress, 1.0);
        assert_eq!(snap.items[0].completed_at, Some(t1));

        // Expires at >= 5.0s
        let expired = tracker.prune_at(t1 + Duration::from_secs(5), |_| true);
        assert!(expired.items.is_empty());
        assert!(tracker.is_empty());
    }

    #[test]
    fn completion_pop_triggers_after_1500ms_in_indeterminate_or_normal() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();

        tracker.record_state_at(
            300,
            1, // Indeterminate
            t0,
            |_| true,
            |_| meta(30, "explorer", "Explorer", "Copying..."),
        );
        let t1 = t0 + Duration::from_millis(1600);
        tracker.record_state_at(300, 0, t1, |_| true, |_| unreachable!());

        let snap = tracker.prune_at(t1 + Duration::from_secs(1), |_| true);
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].state, ProgressState::Completed);
        assert_eq!(snap.items[0].progress, 1.0);

        // New non-zero value while Completed promotes back to Normal with fresh job state
        let t2 = t1 + Duration::from_secs(2);
        tracker.record_value_at(300, 6554, t2, |_| unreachable!());
        let snap2 = tracker.prune_at(t2, |_| true);
        assert_eq!(snap2.items[0].state, ProgressState::Normal);
        assert_eq!(snap2.items[0].completed_at, None);
        assert!((snap2.items[0].progress - 0.1).abs() < 0.01);
    }

    #[test]
    fn transient_error_paused_or_dead_window_clears_immediately() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();

        // Short Normal (< 90% and < 1.5s) clears immediately
        tracker.record_value_at(401, 10000, t0, |_| meta(41, "a", "A", "A"));
        tracker.record_state_at(
            401,
            0,
            t0 + Duration::from_millis(500),
            |_| true,
            |_| unreachable!(),
        );
        assert!(tracker.prune_at(t0 + Duration::from_millis(500), |_| true).items.is_empty());

        // Error -> NoProgress clears immediately even after 3s
        tracker.record_state_at(402, 4, t0, |_| true, |_| meta(42, "b", "B", "B"));
        tracker.record_state_at(
            402,
            0,
            t0 + Duration::from_secs(3),
            |_| true,
            |_| unreachable!(),
        );
        assert!(tracker.prune_at(t0 + Duration::from_secs(3), |_| true).items.is_empty());

        // Paused -> NoProgress clears immediately even after 3s
        tracker.record_state_at(403, 8, t0, |_| true, |_| meta(43, "c", "C", "C"));
        tracker.record_state_at(
            403,
            0,
            t0 + Duration::from_secs(3),
            |_| true,
            |_| unreachable!(),
        );
        assert!(tracker.prune_at(t0 + Duration::from_secs(3), |_| true).items.is_empty());

        // Normal >= 90% but window already destroyed -> clears immediately (no ghost Completed)
        tracker.record_value_at(404, 65000, t0, |_| meta(44, "d", "D", "D"));
        tracker.record_state_at(
            404,
            0,
            t0 + Duration::from_secs(2),
            |_| false,
            |_| unreachable!(),
        );
        assert!(tracker.prune_at(t0 + Duration::from_secs(2), |_| true).items.is_empty());
    }

    #[test]
    fn prune_removes_dead_hwnds_and_stale_entries_and_preserves_all_9_plus_jobs() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();

        // Insert 10 active windows + 1 completed window + 1 stale window + 1 dead window
        for i in 1..=10isize {
            let ti = t0 + Duration::from_millis((i as u64) * 100);
            tracker.record_value_at(i, (i as usize) * 5000, ti, |_| {
                meta(i as u32, &format!("app{i}"), &format!("App{i}"), "Work")
            });
        }
        // Completed window updated MORE recently than active windows — must still sort AFTER active
        let t_done = t0 + Duration::from_secs(5);
        tracker.record_value_at(99, 65000, t0, |_| meta(99, "done", "Done", "Done"));
        tracker.record_state_at(99, 0, t_done, |_| true, |_| unreachable!());

        // Stale window (>120s old at check time)
        tracker.record_value_at(500, 30000, t0, |_| meta(500, "stale", "Stale", "Stale"));
        // Dead window
        tracker.record_value_at(600, 30000, t_done, |_| meta(600, "dead", "Dead", "Dead"));

        let now_check = t0 + Duration::from_secs(6);
        let snap = tracker.prune_at(now_check, |hwnd| hwnd != 600);
        // All 12 surviving jobs (10 active + stale-not-yet-expired + 1 completed) are preserved
        // without truncating at 8: active sorted most-recently-updated first, completed after active.
        assert_eq!(snap.items.len(), 12);
        assert_eq!(snap.items[0].hwnd, 10);
        assert_eq!(snap.items[9].hwnd, 1); // earliest pinned active job preserved
        assert_eq!(snap.items[10].hwnd, 500);
        assert_eq!(snap.items[11].hwnd, 99); // 5s completion pop preserved after all active jobs
        assert_eq!(snap.items[11].state, ProgressState::Completed);
        assert!(snap.items.iter().all(|i| i.hwnd != 600));
        assert!(snap.dock_badges.contains_key("done"));

        // Exact HWND, PID, and Dock item badges resolve for 9th/10th active jobs and completed job
        assert_eq!(snap.badge_for_hwnd(2).map(|b| b.state), Some(ProgressState::Normal));
        assert_eq!(snap.badge_for_pid(2).map(|b| b.state), Some(ProgressState::Normal));
        assert_eq!(
            snap.badge_for_dock_item(&[1], "", "", "").map(|b| b.state),
            Some(ProgressState::Normal)
        );
        assert_eq!(snap.badge_for_hwnd(99).map(|b| b.state), Some(ProgressState::Completed));
        assert_eq!(snap.badge_for_hwnd(600), None);

        // At t0 + 121s, everything still untouched since t0..t0+1s is pruned as stale
        let stale_check = t0 + Duration::from_secs(122);
        let snap_stale = tracker.prune_at(stale_check, |_| true);
        assert!(snap_stale.items.is_empty());
        assert!(tracker.is_empty());
    }

    #[test]
    fn dock_badges_aggregate_multiple_windows_and_match_dock_items() {
        let tracker = LiveProgressTracker::new();
        let t0 = Instant::now();

        // Two Explorer windows in Normal progress: 20% and 80% -> avg 50%
        tracker.record_value_at(1001, (0.20 * 65534.0) as usize, t0, |_| {
            meta(70, "explorer", "Explorer", "Copy A")
        });
        tracker.record_value_at(1002, (0.80 * 65534.0) as usize, t0, |_| {
            meta(70, "explorer", "Explorer", "Copy B")
        });
        let snap = tracker.prune_at(t0, |_| true);
        let badge = snap
            .badge_for_dock_item(&[], r"C:\Windows\explorer.exe", "", "File Explorer")
            .expect("matched by canonical exe stem");
        assert_eq!(badge.state, ProgressState::Normal);
        assert!((badge.progress - 0.50).abs() < 0.01);

        // One window enters Error -> aggregated badge prioritizes Error
        tracker.record_state_at(1002, 4, t0 + Duration::from_millis(10), |_| true, |_| {
            unreachable!()
        });
        let snap2 = tracker.prune_at(t0 + Duration::from_millis(10), |_| true);
        let badge2 = snap2.dock_badges.get("explorer").copied().unwrap();
        assert_eq!(badge2.state, ProgressState::Error);
        // Exact HWND match for window 1001 still reports its own Normal state
        let exact = snap2
            .badge_for_dock_item(&[1001], r"C:\Windows\explorer.exe", "", "Explorer")
            .unwrap();
        assert_eq!(exact.state, ProgressState::Normal);
        assert!(exact.state.is_active());
        assert!(!snap2.is_empty());
        assert_eq!(tracker.len(), 2);
        assert_eq!(snap2.badge_for_hwnd(1001), Some(exact));
        assert_eq!(snap2.badge_for_pid(70).map(|b| b.state), Some(ProgressState::Error));
        assert_eq!(canonical_exe_key(r#"\\?\C:/Program Files/Chrome/chrome.exe"#), "chrome");
    }
}
