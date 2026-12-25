use crate::ai::winhttp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HEALTHY_REFRESH_SECS: u64 = 20 * 60;
const RETRY_SECS: [u64; 4] = [15, 60, 180, 300];
pub const PULSE_CALENDAR_MAX_WEEKS: usize = 53;
const GITHUB_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const YOUTUBE_MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const X_MAX_BODY_BYTES: usize = 512 * 1024;
const GITHUB_USER_AGENT: &str = "ChalzDock/1.0";
const X_USER_AGENT: &str = "ChalzDock/1.0";
const YOUTUBE_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseDayCell {
    pub date: String,
    pub level: u8,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PulseCalendarCell {
    pub col: usize,
    pub row: usize,
    pub date: String,
    pub level: u8,
    pub count: u32,
    pub is_today: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PulseCalendarGrid {
    pub weeks: usize,
    pub cells: Vec<PulseCalendarCell>,
    pub month_labels: Vec<(usize, u8)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseGitHubStats {
    pub username: String,
    pub today_commits: u32,
    pub week_commits: u32,
    #[serde(default)]
    pub year_commits: u32,
    pub streak_days: u32,
    #[serde(default)]
    pub grid_cells: Vec<PulseDayCell>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseYouTubeStats {
    pub handle: String,
    pub subscriber_display: String,
    #[serde(default)]
    pub raw_label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseXStats {
    pub handle: String,
    pub followers: u64,
    pub followers_display: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulseSnapshot {
    #[serde(default)]
    pub github_user: String,
    #[serde(default)]
    pub youtube_handle: String,
    #[serde(default)]
    pub x_handle: String,
    #[serde(default)]
    pub github: Option<PulseGitHubStats>,
    #[serde(default)]
    pub youtube: Option<PulseYouTubeStats>,
    #[serde(default)]
    pub x: Option<PulseXStats>,
    #[serde(default)]
    pub updated_unix: u64,
    #[serde(default)]
    pub has_data: bool,
    #[serde(skip)]
    pub loading: bool,
    #[serde(default)]
    pub error: Option<String>,
}

impl PulseSnapshot {
    pub fn is_configured(&self) -> bool {
        !self.github_user.is_empty()
            || !self.youtube_handle.is_empty()
            || !self.x_handle.is_empty()
    }

    pub fn matches_handles(&self, gh: &str, yt: &str, x: &str) -> bool {
        self.github_user.eq_ignore_ascii_case(gh)
            && self.youtube_handle.eq_ignore_ascii_case(yt)
            && self.x_handle.eq_ignore_ascii_case(x)
    }
}

/// Pure gate used by `PulseWorker` to ensure zero network requests when disabled
/// or when all 3 handles are empty.
pub fn should_poll_pulse(enabled: bool, gh: &str, yt: &str, x: &str) -> bool {
    enabled && (!gh.is_empty() || !yt.is_empty() || !x.is_empty())
}

/// Validates and normalizes a GitHub username:
/// trims whitespace & leading `@`, allows only ASCII `[A-Za-z0-9-]`, length `1..=39`,
/// no leading/trailing `-`, and no consecutive `--`.
pub fn sanitize_github_username(raw: &str) -> Option<String> {
    let trimmed = raw.trim().strip_prefix('@').unwrap_or(raw.trim());
    if trimmed.is_empty() || trimmed.len() > 39 {
        return None;
    }
    if trimmed.starts_with('-') || trimmed.ends_with('-') || trimmed.contains("--") {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Validates and normalizes a YouTube handle:
/// trims whitespace & leading `@`, allows only ASCII `[A-Za-z0-9._-]`, length `1..=64`,
/// and rejects path traversal segments (`..`, `.`).
pub fn sanitize_youtube_handle(raw: &str) -> Option<String> {
    let trimmed = raw.trim().strip_prefix('@').unwrap_or(raw.trim());
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains("..") {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Validates and normalizes an X (Twitter) handle under official X handle rules:
/// trims whitespace & a single leading `@`, allows ONLY ASCII `[A-Za-z0-9_]`, length `1..=15`.
pub fn sanitize_x_handle(raw: &str) -> Option<String> {
    let trimmed = raw.trim().strip_prefix('@').unwrap_or(raw.trim());
    if trimmed.is_empty() || trimmed.len() > 15 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Builds a strictly allowlisted GitHub profile URL from a sanitized username.
pub fn github_profile_url(raw_user: &str) -> Option<String> {
    let user = sanitize_github_username(raw_user)?;
    Some(format!("https://github.com/{user}"))
}

/// Builds a strictly allowlisted YouTube channel URL from a sanitized handle.
pub fn youtube_channel_url(raw_handle: &str) -> Option<String> {
    let handle = sanitize_youtube_handle(raw_handle)?;
    Some(format!("https://www.youtube.com/@{handle}"))
}

/// Builds a strictly allowlisted X profile URL from a sanitized handle.
pub fn x_profile_url(raw_handle: &str) -> Option<String> {
    let handle = sanitize_x_handle(raw_handle)?;
    Some(format!("https://x.com/{handle}"))
}

/// Formats large integer counts compactly (e.g. `420` -> `"420"`, `1_250` -> `"1.3K"`,
/// `999_950` -> `"1M"` with rounding promotion).
pub fn format_compact_count(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    format_compact_scaled(n as f64, false)
}

fn format_compact_subscribers(val: f64) -> String {
    if val < 1_000.0 {
        return format!("{val:.0}");
    }
    format_compact_scaled(val, true)
}

fn format_compact_scaled(val: f64, two_decimals_under_ten: bool) -> String {
    let units = [(1_000_000_000.0, "B"), (1_000_000.0, "M"), (1_000.0, "K")];
    let mut unit_idx = if val >= 1_000_000_000.0 {
        0
    } else if val >= 1_000_000.0 {
        1
    } else {
        2
    };

    loop {
        let (divisor, suffix) = units[unit_idx];
        let scaled = val / divisor;
        let decimals = if scaled >= 100.0 {
            0
        } else if two_decimals_under_ten && scaled < 10.0 {
            2
        } else {
            1
        };
        let factor = 10_f64.powi(decimals);
        let rounded = (scaled * factor).round() / factor;
        if rounded >= 1000.0 && unit_idx > 0 {
            unit_idx -= 1;
            continue;
        }
        let formatted = match decimals {
            0 => format!("{rounded:.0}"),
            1 => format!("{rounded:.1}"),
            _ => format!("{rounded:.2}"),
        };
        let trimmed = if formatted.contains('.') {
            formatted.trim_end_matches('0').trim_end_matches('.')
        } else {
            formatted.as_str()
        };
        return format!("{trimmed}{suffix}");
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn local_today_iso() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", st.wYear, st.wMonth, st.wDay)
}

pub struct PulseWorker {
    state: Arc<Mutex<PulseSnapshot>>,
    handles: Arc<Mutex<(String, String, String)>>,
    enabled: Arc<AtomicBool>,
    config_gen: Arc<AtomicU64>,
    refresh_tx: mpsc::Sender<()>,
    version: Arc<AtomicU64>,
}

impl PulseWorker {
    #[allow(dead_code)]
    pub fn start(initial_github: &str, initial_youtube: &str, initial_x: &str) -> Self {
        Self::start_if(true, initial_github, initial_youtube, initial_x)
    }

    pub fn start_if(
        initially_enabled: bool,
        initial_github: &str,
        initial_youtube: &str,
        initial_x: &str,
    ) -> Self {
        let gh = sanitize_github_username(initial_github).unwrap_or_default();
        let yt = sanitize_youtube_handle(initial_youtube).unwrap_or_default();
        let xh = sanitize_x_handle(initial_x).unwrap_or_default();
        let configured = !gh.is_empty() || !yt.is_empty() || !xh.is_empty();

        let mut initial = if configured {
            load_pulse_cache(&gh, &yt, &xh).unwrap_or_else(|| PulseSnapshot {
                github_user: gh.clone(),
                youtube_handle: yt.clone(),
                x_handle: xh.clone(),
                ..Default::default()
            })
        } else {
            PulseSnapshot::default()
        };
        initial.github_user = gh.clone();
        initial.youtube_handle = yt.clone();
        initial.x_handle = xh.clone();
        initial.loading = should_poll_pulse(initially_enabled, &gh, &yt, &xh);
        initial.error = None;

        let state = Arc::new(Mutex::new(initial));
        let handles = Arc::new(Mutex::new((gh, yt, xh)));
        let enabled = Arc::new(AtomicBool::new(initially_enabled));
        let config_gen = Arc::new(AtomicU64::new(0));
        let version = Arc::new(AtomicU64::new(1));
        let (refresh_tx, refresh_rx) = mpsc::channel::<()>();

        let bg_state = Arc::clone(&state);
        let bg_handles = Arc::clone(&handles);
        let bg_enabled = Arc::clone(&enabled);
        let bg_gen = Arc::clone(&config_gen);
        let bg_ver = Arc::clone(&version);

        thread::spawn(move || {
            let mut fail_streak: usize = 0;
            let mut next_due = Instant::now();

            loop {
                while refresh_rx.try_recv().is_ok() {
                    next_due = Instant::now();
                }

                let gen_before = bg_gen.load(Ordering::SeqCst);
                let is_enabled = bg_enabled.load(Ordering::SeqCst);
                let (cur_gh, cur_yt, cur_x) = bg_handles
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();

                // Privacy-first zero unsolicited traffic: when disabled everywhere OR all 3
                // handles are empty, park completely on recv() with 0% CPU and zero HTTP requests.
                if !should_poll_pulse(is_enabled, &cur_gh, &cur_yt, &cur_x) {
                    if let Ok(mut guard) = bg_state.lock() {
                        if bg_gen.load(Ordering::SeqCst) == gen_before && guard.loading {
                            guard.loading = false;
                            bg_ver.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    match refresh_rx.recv() {
                        Ok(()) => {
                            fail_streak = 0;
                            next_due = Instant::now();
                            continue;
                        }
                        Err(_) => break,
                    }
                }

                if Instant::now() >= next_due {
                    if let Ok(mut guard) = bg_state.lock() {
                        if bg_gen.load(Ordering::SeqCst) != gen_before {
                            next_due = Instant::now();
                            continue;
                        }
                        guard.loading = true;
                        bg_ver.fetch_add(1, Ordering::Relaxed);
                    }

                    let fetch_result = fetch_live_pulse(&cur_gh, &cur_yt, &cur_x);
                    let (delay, next_fail_streak) =
                        next_pulse_refresh_delay(&fetch_result, fail_streak);
                    if !apply_pulse_fetch_result(
                        &bg_state,
                        &bg_gen,
                        &bg_ver,
                        gen_before,
                        fetch_result,
                        true,
                    ) {
                        fail_streak = 0;
                        next_due = Instant::now();
                        continue;
                    }

                    fail_streak = next_fail_streak;
                    next_due = Instant::now() + delay;
                }

                let wait_dur = next_due
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_secs(60));
                match refresh_rx.recv_timeout(wait_dur) {
                    Ok(()) => {
                        next_due = Instant::now();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self {
            state,
            handles,
            enabled,
            config_gen,
            refresh_tx,
            version,
        }
    }

    pub fn snapshot(&self) -> PulseSnapshot {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        let prev = self.enabled.swap(enabled, Ordering::SeqCst);
        if prev == enabled {
            return;
        }
        self.config_gen.fetch_add(1, Ordering::SeqCst);
        let configured = self
            .handles
            .lock()
            .map(|guard| !guard.0.is_empty() || !guard.1.is_empty() || !guard.2.is_empty())
            .unwrap_or(false);
        if let Ok(mut guard) = self.state.lock() {
            guard.loading = enabled && configured;
            self.version.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.refresh_tx.send(());
    }

    pub fn request_refresh(&self) {
        if !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        let configured = self
            .handles
            .lock()
            .map(|guard| !guard.0.is_empty() || !guard.1.is_empty() || !guard.2.is_empty())
            .unwrap_or(false);
        if configured {
            let _ = self.refresh_tx.send(());
        }
    }

    pub fn set_handles(&self, raw_github: &str, raw_youtube: &str, raw_x: &str) {
        let gh = sanitize_github_username(raw_github).unwrap_or_default();
        let yt = sanitize_youtube_handle(raw_youtube).unwrap_or_default();
        let xh = sanitize_x_handle(raw_x).unwrap_or_default();
        let configured = !gh.is_empty() || !yt.is_empty() || !xh.is_empty();
        let is_enabled = self.enabled.load(Ordering::SeqCst);

        self.config_gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.handles.lock() {
            *guard = (gh.clone(), yt.clone(), xh.clone());
        }
        self.config_gen.fetch_add(1, Ordering::SeqCst);

        if !configured {
            // L5: remove persisted cache when all 3 handles are cleared.
            clear_pulse_cache_at(&pulse_cache_path());
        }

        let mut next_snap = if configured {
            load_pulse_cache(&gh, &yt, &xh).unwrap_or_else(|| PulseSnapshot {
                github_user: gh.clone(),
                youtube_handle: yt.clone(),
                x_handle: xh.clone(),
                ..Default::default()
            })
        } else {
            PulseSnapshot::default()
        };
        next_snap.github_user = gh;
        next_snap.youtube_handle = yt;
        next_snap.x_handle = xh;
        next_snap.loading = is_enabled && configured;
        next_snap.error = None;

        if let Ok(mut guard) = self.state.lock() {
            *guard = next_snap;
            self.version.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.refresh_tx.send(());
    }
}

/// Returns `true` when every ` | `-separated provider error represents a permanent
/// HTTP/API 404 or not-found response rather than a transient network/5xx failure.
fn is_permanent_not_found_error(err: &str) -> bool {
    let mut saw_any = false;
    for part in err.split(" | ") {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        saw_any = true;
        let lower = trimmed.to_ascii_lowercase();
        let is_404 = lower.contains("http 404")
            || lower.contains("code 404")
            || lower.contains("not found");
        if !is_404 {
            return false;
        }
    }
    saw_any
}

/// Computes `(next_delay, next_fail_streak)` after a Pulse refresh attempt.
/// Healthy refreshes and permanent 404-only errors stay on the normal 20-minute cadence;
/// transient network/5xx failures escalate along `RETRY_SECS` (15s -> 60s -> 180s -> 300s).
fn next_pulse_refresh_delay(
    result: &Result<PulseSnapshot, String>,
    fail_streak: usize,
) -> (Duration, usize) {
    let stay_on_normal_cadence = match result {
        Ok(snap) => snap
            .error
            .as_deref()
            .is_none_or(is_permanent_not_found_error),
        Err(err) => is_permanent_not_found_error(err),
    };
    if stay_on_normal_cadence {
        (Duration::from_secs(HEALTHY_REFRESH_SECS), 0)
    } else {
        let delay = RETRY_SECS[fail_streak.min(RETRY_SECS.len() - 1)];
        let next_streak = (fail_streak + 1).min(RETRY_SECS.len() - 1);
        (Duration::from_secs(delay), next_streak)
    }
}

fn apply_pulse_fetch_result(
    state: &Mutex<PulseSnapshot>,
    config_gen: &AtomicU64,
    version: &AtomicU64,
    gen_before: u64,
    result: Result<PulseSnapshot, String>,
    write_cache: bool,
) -> bool {
    if config_gen.load(Ordering::SeqCst) != gen_before {
        return false;
    }
    match result {
        Ok(snap) => {
            let merged = if let Ok(mut guard) = state.lock() {
                if config_gen.load(Ordering::SeqCst) != gen_before {
                    return false;
                }
                let mut next = snap;
                // Preserve prior snapshots on partial failure for the same handle.
                if next.youtube.is_none()
                    && !next.youtube_handle.is_empty()
                    && guard.youtube_handle.eq_ignore_ascii_case(&next.youtube_handle)
                {
                    next.youtube = guard.youtube.clone();
                }
                if next.x.is_none()
                    && !next.x_handle.is_empty()
                    && guard.x_handle.eq_ignore_ascii_case(&next.x_handle)
                {
                    next.x = guard.x.clone();
                }
                if next.github.is_none()
                    && !next.github_user.is_empty()
                    && guard.github_user.eq_ignore_ascii_case(&next.github_user)
                {
                    let mut preserved = guard.github.clone();
                    if let Some(ref mut gh_stats) = preserved {
                        recompute_github_stats_for_today(gh_stats, &local_today_iso());
                    }
                    next.github = preserved;
                }
                next.has_data =
                    next.github.is_some() || next.youtube.is_some() || next.x.is_some();
                next.loading = false;
                *guard = next.clone();
                version.fetch_add(1, Ordering::Relaxed);
                next
            } else {
                return false;
            };
            if write_cache && merged.has_data && config_gen.load(Ordering::SeqCst) == gen_before {
                save_pulse_cache(&merged);
            }
            true
        }
        Err(err) => {
            if let Ok(mut guard) = state.lock() {
                if config_gen.load(Ordering::SeqCst) != gen_before {
                    return false;
                }
                if let Some(ref mut gh_stats) = guard.github {
                    recompute_github_stats_for_today(gh_stats, &local_today_iso());
                }
                guard.loading = false;
                guard.error = Some(err);
                version.fetch_add(1, Ordering::Relaxed);
                true
            } else {
                false
            }
        }
    }
}

pub fn pulse_cache_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ChalzDock").join("pulse_cache.json")
}

pub fn load_pulse_cache(gh: &str, yt: &str, x: &str) -> Option<PulseSnapshot> {
    load_pulse_cache_from_for_today(&pulse_cache_path(), gh, yt, x, &local_today_iso())
}

/// Loads a persisted cache snapshot and recomputes GitHub `today_commits`, `week_commits`,
/// `year_commits`, and `streak_days` against `today_iso` so offline restarts or midnight
/// crossings never show stale day metrics.
pub fn load_pulse_cache_from_for_today(
    path: &Path,
    gh: &str,
    yt: &str,
    x: &str,
    today_iso: &str,
) -> Option<PulseSnapshot> {
    let raw = fs::read_to_string(path).ok()?;
    let mut snap = serde_json::from_str::<PulseSnapshot>(&raw).ok()?;
    if !snap.has_data || !snap.matches_handles(gh, yt, x) {
        return None;
    }
    if let Some(ref mut gh_stats) = snap.github {
        recompute_github_stats_for_today(gh_stats, today_iso);
    }
    Some(snap)
}

pub fn clear_pulse_cache_at(path: &Path) {
    let _ = fs::remove_file(path);
}

fn recompute_github_stats_for_today(gh: &mut PulseGitHubStats, today_iso: &str) {
    let Some(today_day) = parse_iso_date_days(today_iso) else {
        return;
    };
    if gh.grid_cells.is_empty() {
        return;
    }
    let mut sorted = gh.grid_cells.clone();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));
    sorted.dedup_by(|a, b| a.date == b.date);

    gh.today_commits = sorted
        .iter()
        .find(|c| parse_iso_date_days(&c.date) == Some(today_day))
        .map(|c| c.count)
        .unwrap_or(0);
    gh.week_commits = sorted
        .iter()
        .filter(|c| {
            parse_iso_date_days(&c.date)
                .is_some_and(|d| d <= today_day && today_day - d < 7)
        })
        .map(|c| c.count)
        .fold(0u32, u32::saturating_add);
    let has_up_to_today = sorted
        .iter()
        .any(|c| parse_iso_date_days(&c.date).is_some_and(|d| d <= today_day));
    gh.year_commits = sorted
        .iter()
        .filter(|c| {
            !has_up_to_today
                || parse_iso_date_days(&c.date).is_some_and(|d| d <= today_day)
        })
        .map(|c| c.count)
        .fold(0u32, u32::saturating_add);
    let (recomputed_streak, reached_oldest) =
        compute_contribution_streak_with_reach(&sorted, today_day);
    // Preserve stored streaks longer than the cached calendar span whenever the active run
    // reaches index 0, whether ending on today OR yesterday (before today's first commit).
    if !(reached_oldest && gh.streak_days > recomputed_streak) {
        gh.streak_days = recomputed_streak;
    }
}

pub fn save_pulse_cache(snap: &PulseSnapshot) {
    let _ = save_pulse_cache_to(&pulse_cache_path(), snap);
}

pub fn save_pulse_cache_to(path: &Path, snap: &PulseSnapshot) -> std::io::Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if !snap.has_data {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(snap).map_err(std::io::Error::other)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("pulse_cache.json");
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(format!("{file_name}.{}.{seq}.tmp", std::process::id()));
    fs::write(&tmp, json)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

fn fetch_live_pulse(gh_user: &str, yt_handle: &str, x_handle: &str) -> Result<PulseSnapshot, String> {
    let mut errors = Vec::new();

    let github = if let Some(user) = sanitize_github_username(gh_user) {
        match fetch_github_stats(&user) {
            Ok(stats) => Some(stats),
            Err(err) => {
                errors.push(format!("GitHub: {err}"));
                None
            }
        }
    } else {
        None
    };

    let youtube = if let Some(handle) = sanitize_youtube_handle(yt_handle) {
        match fetch_youtube_stats(&handle) {
            Ok(stats) => Some(stats),
            Err(err) => {
                errors.push(format!("YouTube: {err}"));
                None
            }
        }
    } else {
        None
    };

    let x = if let Some(handle) = sanitize_x_handle(x_handle) {
        match fetch_x_stats(&handle) {
            Ok(stats) => Some(stats),
            Err(err) => {
                errors.push(format!("X: {err}"));
                None
            }
        }
    } else {
        None
    };

    if github.is_none() && youtube.is_none() && x.is_none() {
        return Err(if errors.is_empty() {
            "No handles configured".to_string()
        } else {
            errors.join(" | ")
        });
    }

    Ok(PulseSnapshot {
        github_user: gh_user.to_string(),
        youtube_handle: yt_handle.to_string(),
        x_handle: x_handle.to_string(),
        github,
        youtube,
        x,
        updated_unix: now_unix_secs(),
        has_data: true,
        loading: false,
        error: if errors.is_empty() {
            None
        } else {
            Some(errors.join(" | "))
        },
    })
}

fn fetch_github_stats(username: &str) -> Result<PulseGitHubStats, String> {
    let contrib_url = format!("https://github.com/users/{username}/contributions");
    let headers = [("User-Agent", GITHUB_USER_AGENT)];
    let contrib_resp =
        winhttp::request_with_limit("GET", &contrib_url, &headers, None, GITHUB_MAX_BODY_BYTES)?;
    if contrib_resp.status < 200 || contrib_resp.status >= 300 {
        return Err(format!("Contributions HTTP {}", contrib_resp.status));
    }
    let today_iso = local_today_iso();
    parse_github_contributions_with_today(&contrib_resp.body, username, &today_iso)
}

fn fetch_youtube_stats(handle: &str) -> Result<PulseYouTubeStats, String> {
    let url = format!("https://www.youtube.com/@{handle}");
    let headers = [
        ("User-Agent", YOUTUBE_USER_AGENT),
        ("Accept-Language", "en-US,en;q=0.9"),
        ("Cookie", "SOCS=CAI"),
    ];
    let resp = winhttp::request_with_limit("GET", &url, &headers, None, YOUTUBE_MAX_BODY_BYTES)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("YouTube HTTP {}", resp.status));
    }
    parse_youtube_channel_html(&resp.body, handle)
}

fn fetch_x_stats(handle: &str) -> Result<PulseXStats, String> {
    let url = format!("https://api.fxtwitter.com/{handle}");
    let headers = [
        ("User-Agent", X_USER_AGENT),
        ("Accept", "application/json"),
    ];
    let resp = winhttp::request_with_limit("GET", &url, &headers, None, X_MAX_BODY_BYTES)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("X HTTP {}", resp.status));
    }
    parse_fxtwitter_profile(&resp.body, handle)
}

/// Parses `https://api.fxtwitter.com/{handle}` JSON: requires `code == 200` and extracts
/// `user.followers` (`u64`) formatted via `format_compact_count`.
pub fn parse_fxtwitter_profile(body: &str, handle: &str) -> Result<PulseXStats, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("fxtwitter json: {e}"))?;
    let code = v
        .get("code")
        .and_then(|c| c.as_u64())
        .ok_or_else(|| "missing fxtwitter code".to_string())?;
    if code != 200 {
        return Err(format!("fxtwitter code {code}"));
    }
    let followers = v
        .get("user")
        .and_then(|u| u.get("followers"))
        .and_then(|f| f.as_u64())
        .ok_or_else(|| "missing user.followers field".to_string())?;
    Ok(PulseXStats {
        handle: handle.to_string(),
        followers,
        followers_display: format_compact_count(followers),
    })
}

/// Parses GitHub's `/users/{user}/contributions` HTML fragment anchored to an explicit
/// `today_iso` (`YYYY-MM-DD`). If the calendar is stale by 1 day, `today_commits` is `0` while
/// an active streak ending yesterday stays intact; if stale by >= 2 days, both are `0`.
pub fn parse_github_contributions_with_today(
    html: &str,
    username: &str,
    today_iso: &str,
) -> Result<PulseGitHubStats, String> {
    let today_day = parse_iso_date_days(today_iso)
        .ok_or_else(|| format!("invalid today_iso date: {today_iso}"))?;
    let cells = extract_sorted_contribution_cells(html)?;

    let today_commits = cells
        .iter()
        .find(|c| parse_iso_date_days(&c.date) == Some(today_day))
        .map(|c| c.count)
        .unwrap_or(0);

    let week_commits: u32 = cells
        .iter()
        .filter(|c| {
            parse_iso_date_days(&c.date)
                .is_some_and(|d| d <= today_day && today_day - d < 7)
        })
        .map(|c| c.count)
        .fold(0u32, u32::saturating_add);

    let streak_days = compute_contribution_streak_at(&cells, today_day);

    // Keep the full ~370-day fetched calendar up through today_iso; fall back to all cells if
    // every cell is in the future relative to today_iso.
    let up_to_today: Vec<PulseDayCell> = cells
        .iter()
        .filter(|c| parse_iso_date_days(&c.date).is_some_and(|d| d <= today_day))
        .cloned()
        .collect();
    let grid_cells = if up_to_today.is_empty() {
        cells
    } else {
        up_to_today
    };
    let year_commits = grid_cells
        .iter()
        .map(|c| c.count)
        .fold(0u32, u32::saturating_add);

    Ok(PulseGitHubStats {
        username: username.to_string(),
        today_commits,
        week_commits,
        year_commits,
        streak_days,
        grid_cells,
    })
}

/// Returns `0 = Sunday .. 6 = Saturday` for a `YYYY-MM-DD` civil date using pure Rust math.
pub fn iso_date_weekday(date: &str) -> Option<usize> {
    let days = parse_iso_date_days(date)?;
    // 1970-01-01 (days == 0) was Thursday (4).
    Some((days + 4).rem_euclid(7) as usize)
}

fn parse_iso_date_month(date: &str) -> Option<u8> {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let m: u8 = date[5..7].parse().ok()?;
    (1..=12).contains(&m).then_some(m)
}

/// Aligns `grid_cells` into real Sunday-to-Saturday week columns (`row = 0..=6`,
/// `col = 0..weeks`, up to `PULSE_CALENDAR_MAX_WEEKS = 53`) and computes non-overlapping
/// month-label headers `(col, month 1..=12)` spaced at least 3 columns apart.
pub fn build_github_calendar_grid(
    grid_cells: &[PulseDayCell],
    today_iso: &str,
) -> PulseCalendarGrid {
    let today_day = parse_iso_date_days(today_iso);
    let mut parsed: Vec<(i64, u8, &PulseDayCell)> = grid_cells
        .iter()
        .filter_map(|cell| {
            let day = parse_iso_date_days(&cell.date)?;
            let month = parse_iso_date_month(&cell.date)?;
            Some((day, month, cell))
        })
        .collect();
    if parsed.is_empty() {
        return PulseCalendarGrid::default();
    }
    parsed.sort_by_key(|(day, _, _)| *day);
    parsed.dedup_by_key(|(day, _, _)| *day);

    let first_day = parsed.first().unwrap().0;
    let last_day = parsed.last().unwrap().0;
    let first_sunday = first_day - iso_date_weekday(&parsed.first().unwrap().2.date).unwrap() as i64;
    let last_sunday = last_day - iso_date_weekday(&parsed.last().unwrap().2.date).unwrap() as i64;
    let raw_weeks = ((last_sunday - first_sunday) / 7) as usize + 1;
    let (start_sunday, weeks) = if raw_weeks > PULSE_CALENDAR_MAX_WEEKS {
        (
            last_sunday - ((PULSE_CALENDAR_MAX_WEEKS - 1) as i64 * 7),
            PULSE_CALENDAR_MAX_WEEKS,
        )
    } else {
        (first_sunday, raw_weeks)
    };

    let mut col_first_month: Vec<Option<u8>> = vec![None; weeks];
    let mut cells = Vec::with_capacity(parsed.len());
    for (day, month, cell) in parsed {
        if day < start_sunday {
            continue;
        }
        let offset = (day - start_sunday) as usize;
        let col = offset / 7;
        let row = offset % 7;
        if col >= weeks {
            continue;
        }
        if col_first_month[col].is_none() {
            col_first_month[col] = Some(month);
        }
        cells.push(PulseCalendarCell {
            col,
            row,
            date: cell.date.clone(),
            level: cell.level.min(4),
            count: cell.count,
            is_today: today_day == Some(day),
        });
    }

    let mut month_labels: Vec<(usize, u8)> = Vec::with_capacity(13);
    let mut prev_month: Option<u8> = None;
    for (col, opt_m) in col_first_month.into_iter().enumerate() {
        let Some(m) = opt_m else {
            continue;
        };
        if prev_month != Some(m) {
            prev_month = Some(m);
            if let Some(&(prev_col, _)) = month_labels.last() {
                if col >= prev_col + 3 {
                    month_labels.push((col, m));
                } else if month_labels.len() == 1 {
                    // Replace leading partial stub month at col 0 with the first full month
                    // so January (or the first full month) is never silently dropped.
                    month_labels[0] = (col, m);
                }
            } else {
                month_labels.push((col, m));
            }
        }
    }

    PulseCalendarGrid {
        weeks,
        cells,
        month_labels,
    }
}

/// Convenience wrapper that anchors `today_iso` to the last chronological cell in `html`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_github_contributions_html(
    html: &str,
    username: &str,
) -> Result<PulseGitHubStats, String> {
    let cells = extract_sorted_contribution_cells(html)?;
    let last_date = cells
        .last()
        .map(|c| c.date.clone())
        .ok_or_else(|| "no contribution cells found".to_string())?;
    parse_github_contributions_with_today(html, username, &last_date)
}

fn extract_sorted_contribution_cells(html: &str) -> Result<Vec<PulseDayCell>, String> {
    let tooltips = extract_github_tooltips(html);
    let mut cells: Vec<PulseDayCell> = Vec::with_capacity(380);

    let mut cursor = 0usize;
    while let Some(rel) = find_ascii_case_insensitive(&html[cursor..], "<td") {
        let tag_start = cursor + rel;
        let after_td = tag_start + 3;
        if let Some(next_b) = html.as_bytes().get(after_td) {
            if !next_b.is_ascii_whitespace() && *next_b != b'>' {
                cursor = after_td;
                continue;
            }
        }
        let Some(tag_end_rel) = html[after_td..].find('>') else {
            break;
        };
        let tag_body = &html[after_td..after_td + tag_end_rel];
        cursor = after_td + tag_end_rel + 1;

        if let Some(date) = extract_html_attr(tag_body, "data-date") {
            if !is_iso_date(&date) {
                continue;
            }
            let level = extract_html_attr(tag_body, "data-level")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(0)
                .min(4);
            let count = extract_html_attr(tag_body, "id")
                .and_then(|id| tooltips.get(&id).copied())
                .unwrap_or(0);
            cells.push(PulseDayCell { date, level, count });
        }
    }

    if cells.is_empty() {
        return Err("no contribution cells found".to_string());
    }

    cells.sort_by(|a, b| a.date.cmp(&b.date));
    cells.dedup_by(|a, b| a.date == b.date);
    Ok(cells)
}

fn compute_contribution_streak_at(sorted_cells: &[PulseDayCell], today_day: i64) -> u32 {
    compute_contribution_streak_with_reach(sorted_cells, today_day).0
}

/// Returns `(streak_days, reached_oldest_cell)` anchored to `today_day`.
/// `reached_oldest_cell` is `true` iff the uninterrupted active run reaches `sorted_cells[0]`.
fn compute_contribution_streak_with_reach(
    sorted_cells: &[PulseDayCell],
    today_day: i64,
) -> (u32, bool) {
    if sorted_cells.is_empty() {
        return (0, false);
    }
    let find_idx = |target_day: i64| -> Option<usize> {
        sorted_cells
            .iter()
            .position(|c| parse_iso_date_days(&c.date) == Some(target_day))
    };

    let start_idx = if let Some(idx) = find_idx(today_day) {
        if is_day_active(&sorted_cells[idx]) {
            idx
        } else if let Some(y_idx) = find_idx(today_day - 1) {
            if is_day_active(&sorted_cells[y_idx]) {
                y_idx
            } else {
                return (0, false);
            }
        } else {
            return (0, false);
        }
    } else if let Some(y_idx) = find_idx(today_day - 1) {
        if is_day_active(&sorted_cells[y_idx]) {
            y_idx
        } else {
            return (0, false);
        }
    } else {
        return (0, false);
    };

    let mut streak = 0u32;
    let mut idx = start_idx;
    loop {
        if !is_day_active(&sorted_cells[idx]) {
            return (streak, false);
        }
        streak += 1;
        if idx == 0 {
            return (streak, true);
        }
        if iso_date_diff_days(&sorted_cells[idx - 1].date, &sorted_cells[idx].date) != Some(1) {
            return (streak, false);
        }
        idx -= 1;
    }
}

fn is_day_active(cell: &PulseDayCell) -> bool {
    cell.count > 0 || cell.level > 0
}

fn extract_github_tooltips(html: &str) -> HashMap<String, u32> {
    let mut map = HashMap::new();
    let mut cursor = 0usize;
    while let Some(rel) = find_ascii_case_insensitive(&html[cursor..], "<tool-tip") {
        let start = cursor + rel + "<tool-tip".len();
        let Some(open_end_rel) = html[start..].find('>') else {
            break;
        };
        let attrs = &html[start..start + open_end_rel];
        let content_start = start + open_end_rel + 1;
        let Some(close_rel) = find_ascii_case_insensitive(&html[content_start..], "</tool-tip>")
        else {
            break;
        };
        let text = &html[content_start..content_start + close_rel];
        cursor = content_start + close_rel + "</tool-tip>".len();

        if let Some(target_id) = extract_html_attr(attrs, "for") {
            if let Some(count) = parse_tooltip_contribution_count(text) {
                map.insert(target_id, count);
            }
        }
    }
    map
}

fn parse_tooltip_contribution_count(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("no contribution") {
        return Some(0);
    }
    // Extract first leading integer (e.g. "16 contributions on ...", "1 contribution on ...", "1,024 contributions")
    let first_token = trimmed.split_whitespace().next()?;
    let digits: String = first_token
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn extract_html_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let name_bytes = name.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        if i == key_start {
            // Guaranteed forward progress on stray '=' or non-ident bytes.
            i += 1;
            continue;
        }
        let key = &bytes[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let slice = &attrs[v_start..i];
            if i < bytes.len() {
                i += 1;
            }
            slice
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[v_start..i]
        };
        if key.eq_ignore_ascii_case(name_bytes) {
            return Some(val.to_string());
        }
    }
    None
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    h.windows(n.len()).position(|w| w.eq_ignore_ascii_case(n))
}

fn is_iso_date(s: &str) -> bool {
    parse_iso_date_days(s).is_some()
}

fn parse_iso_date_days(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant civil-from-days inverse algorithm (proleptic Gregorian)
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn iso_date_diff_days(earlier: &str, later: &str) -> Option<i64> {
    Some(parse_iso_date_days(later)? - parse_iso_date_days(earlier)?)
}

/// Parses YouTube channel HTML strictly from `ytInitialData`'s own `header` node
/// (`header.pageHeaderRenderer.content.pageHeaderViewModel` OR `header.c4TabbedHeaderRenderer`).
/// Never scans outside `header` so recommended/featured channels elsewhere in the page are ignored.
pub fn parse_youtube_channel_html(html: &str, handle: &str) -> Result<PulseYouTubeStats, String> {
    let json_str = extract_yt_initial_data_json(html)
        .ok_or_else(|| "ytInitialData not found".to_string())?;
    let root: Value =
        serde_json::from_str(json_str).map_err(|e| format!("ytInitialData json: {e}"))?;
    let header = root
        .get("header")
        .ok_or_else(|| "ytInitialData missing header".to_string())?;

    let raw_label = extract_subscriber_label_from_header(header)
        .ok_or_else(|| "subscriber count not found in channel header".to_string())?;
    let subscriber_display = normalize_subscriber_count(&raw_label)
        .ok_or_else(|| format!("unrecognized subscriber count format: {raw_label}"))?;

    Ok(PulseYouTubeStats {
        handle: handle.to_string(),
        subscriber_display,
        raw_label,
    })
}

fn extract_yt_initial_data_json(html: &str) -> Option<&str> {
    let markers = [
        "var ytInitialData =",
        "window[\"ytInitialData\"] =",
        "window['ytInitialData'] =",
        "ytInitialData =",
    ];
    let mut json_start = None;
    for marker in markers {
        if let Some(pos) = html.find(marker) {
            let rest = &html[pos + marker.len()..];
            if let Some(brace_rel) = rest.find('{') {
                // Ensure only whitespace sits between `=` and `{`
                if rest[..brace_rel].trim().is_empty() {
                    json_start = Some(pos + marker.len() + brace_rel);
                    break;
                }
            }
        }
    }
    let start = json_start?;
    let bytes = html.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(&html[start..=i]);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn extract_subscriber_label_from_header(header: &Value) -> Option<String> {
    // Path 1: Modern `header.pageHeaderRenderer.content.pageHeaderViewModel`
    if let Some(vm) = header
        .get("pageHeaderRenderer")
        .and_then(|v| v.get("content"))
        .and_then(|v| v.get("pageHeaderViewModel"))
    {
        if let Some(rows) = vm
            .get("metadata")
            .and_then(|m| m.get("contentMetadataViewModel"))
            .and_then(|c| c.get("metadataRows"))
            .and_then(|r| r.as_array())
        {
            for row in rows {
                if let Some(parts) = row.get("metadataParts").and_then(|p| p.as_array()) {
                    for part in parts {
                        if let Some(acc) = part.get("accessibilityLabel").and_then(|s| s.as_str()) {
                            if contains_subscriber_word(acc) {
                                return Some(acc.to_string());
                            }
                        }
                        if let Some(txt) = part
                            .get("text")
                            .and_then(|t| t.get("content"))
                            .and_then(|s| s.as_str())
                        {
                            if contains_subscriber_word(txt) {
                                return Some(txt.to_string());
                            }
                        }
                    }
                }
                if let Some(acc) = row.get("accessibilityLabel").and_then(|s| s.as_str()) {
                    if contains_subscriber_word(acc) {
                        return Some(acc.to_string());
                    }
                }
            }
        }
    }

    // Path 2: Classic `header.c4TabbedHeaderRenderer.subscriberCountText`
    if let Some(sub) = header
        .get("c4TabbedHeaderRenderer")
        .and_then(|v| v.get("subscriberCountText"))
    {
        if let Some(simple) = sub.get("simpleText").and_then(|s| s.as_str()) {
            if contains_subscriber_word(simple) {
                return Some(simple.to_string());
            }
        }
        if let Some(acc) = sub
            .get("accessibility")
            .and_then(|a| a.get("accessibilityData"))
            .and_then(|d| d.get("label"))
            .and_then(|s| s.as_str())
        {
            if contains_subscriber_word(acc) {
                return Some(acc.to_string());
            }
        }
        if let Some(runs) = sub.get("runs").and_then(|r| r.as_array()) {
            let joined: String = runs
                .iter()
                .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
                .collect();
            if contains_subscriber_word(&joined) {
                return Some(joined);
            }
        }
    }

    None
}

fn contains_subscriber_word(s: &str) -> bool {
    s.to_ascii_lowercase().contains("subscriber")
}

/// Normalizes YouTube subscriber strings into compact display form without splitting
/// comma-grouped integers:
/// - `"7.42 thousand subscribers, 13 videos"` -> `"7.42K"`
/// - `"3.8 million subscribers"` -> `"3.8M"`
/// - `"12K subscribers"` -> `"12K"`
/// - `"1,250 subscribers"` -> `"1.25K"`
/// - `"12,345 subscribers, 40 videos"` -> `"12.3K"`
/// - `"1,200,000 subscribers"` -> `"1.2M"`
/// - `"420 subscribers"` -> `"420"`
pub fn normalize_subscriber_count(raw: &str) -> Option<String> {
    let clause = raw
        .split(['\u{2022}', '\u{00B7}', '|', ';'])
        .find(|part| contains_subscriber_word(part))
        .unwrap_or(raw)
        .trim();

    // Truncate at "subscriber" so trailing metadata like ", 13 videos" is stripped
    // without ever splitting comma-grouped numbers like "1,250" or "1,200,000".
    let before_sub = match find_ascii_case_insensitive(clause, "subscriber") {
        Some(pos) => clause[..pos].trim(),
        None => clause,
    };
    if before_sub.is_empty() {
        return None;
    }

    // If an unrelated prefix precedes the count via ", " (comma + space), keep only the
    // final comma-space segment so internal thousands commas ("1,250") remain intact.
    let target = before_sub
        .rsplit(", ")
        .next()
        .unwrap_or(before_sub)
        .trim();

    if target.eq_ignore_ascii_case("no") {
        return Some("0".to_string());
    }

    let tokens: Vec<&str> = target.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let (idx, num_tok) = tokens.iter().enumerate().rev().find(|(_, tok)| {
        tok.trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_digit)
    })?;

    let mut num_clean = String::new();
    let mut inline_suffix: Option<char> = None;
    for ch in num_tok.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            num_clean.push(ch);
        } else if ch == ',' {
            // Preserve thousands grouping inside numeric tokens (e.g. "1,250", "1,200,000").
            continue;
        } else if matches!(ch, 'K' | 'k' | 'M' | 'm' | 'B' | 'b') {
            inline_suffix = Some(ch.to_ascii_uppercase());
            break;
        } else if !num_clean.is_empty() {
            break;
        }
    }

    if num_clean.is_empty() {
        return None;
    }
    let parsed_val: f64 = num_clean.parse().ok()?;
    if !parsed_val.is_finite() || parsed_val < 0.0 {
        return None;
    }

    let suffix = inline_suffix.or_else(|| {
        let next = tokens.get(idx + 1)?.to_ascii_lowercase();
        let next_trim = next.trim_end_matches(|c: char| !c.is_ascii_alphabetic());
        match next_trim {
            "thousand" | "k" => Some('K'),
            "million" | "m" => Some('M'),
            "billion" | "b" => Some('B'),
            _ => None,
        }
    });

    if let Some(sfx) = suffix {
        let clean = if num_clean.contains('.') {
            num_clean
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        } else {
            num_clean
        };
        Some(format!("{clean}{sfx}"))
    } else if parsed_val >= 1_000.0 && !num_clean.contains('.') {
        Some(format_compact_subscribers(parsed_val))
    } else {
        Some(num_clean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_contrib_html(days: &[(&str, u8, &str)]) -> String {
        let mut out = String::from("<table><tbody><tr>");
        for (idx, (date, level, tooltip)) in days.iter().enumerate() {
            let id = format!("contribution-day-component-0-{idx}");
            out.push_str(&format!(
                r#"<td tabindex="-1" data-date="{date}" id="{id}" data-level="{level}" class="ContributionCalendar-day"></td>"#
            ));
            out.push_str(&format!(
                r#"<tool-tip sr-only="true" for="{id}">{tooltip}</tool-tip>"#
            ));
        }
        out.push_str("</tr></tbody></table>");
        out
    }

    #[test]
    fn sanitize_github_username_validates_strictly() {
        assert_eq!(
            sanitize_github_username("imnotchalz"),
            Some("imnotchalz".into())
        );
        assert_eq!(
            sanitize_github_username("  @Chalz-Dev99  "),
            Some("Chalz-Dev99".into())
        );
        assert_eq!(sanitize_github_username("a"), Some("a".into()));
        assert_eq!(
            sanitize_github_username(&"a".repeat(39)),
            Some("a".repeat(39))
        );

        // Reject invalid usernames, injection, traversal, spaces, unicode, control chars
        for bad in [
            "",
            "   ",
            "@",
            "-leading",
            "trailing-",
            "double--dash",
            &"a".repeat(40),
            "../etc/passwd",
            "user/repo",
            "user?foo=bar",
            "user#hash",
            "hello world",
            "user\nname",
            "user_name",
            "user.name",
            "chalz🔥",
        ] {
            assert_eq!(
                sanitize_github_username(bad),
                None,
                "expected rejection for {bad:?}"
            );
        }
    }

    #[test]
    fn sanitize_youtube_handle_validates_strictly() {
        assert_eq!(
            sanitize_youtube_handle("@imnotchalz"),
            Some("imnotchalz".into())
        );
        assert_eq!(
            sanitize_youtube_handle("  Chalz_Dev.01-test  "),
            Some("Chalz_Dev.01-test".into())
        );
        assert_eq!(
            sanitize_youtube_handle(&"x".repeat(64)),
            Some("x".repeat(64))
        );

        for bad in [
            "",
            "   ",
            "@",
            ".",
            "..",
            "a..b",
            "../admin",
            "handle/videos",
            "handle?sub=1",
            "bad handle",
            "bad\thandle",
            "bad\0handle",
            &"x".repeat(65),
            "中文频道",
            "https://youtube.com/@foo",
        ] {
            assert_eq!(
                sanitize_youtube_handle(bad),
                None,
                "expected rejection for {bad:?}"
            );
        }
    }

    #[test]
    fn github_contributions_parser_computes_counts_grid_and_streaks() {
        // Generate 60 days ending on 2026-03-30 (chronologically shuffled to test sorting)
        let mut days_owned: Vec<(String, u8, String)> = Vec::new();
        // Base civil day for 2026-01-30
        for i in 0..60 {
            let total_day = parse_iso_date_days("2026-01-30").unwrap() + i;
            let date = format_days_to_iso(total_day);
            let (lvl, tip) = match i {
                59 => (4, "16 contributions on March 30th.".to_string()),
                58 => (2, "1 contribution on March 29th.".to_string()),
                57 => (1, "3 contributions on March 28th.".to_string()),
                56 => (0, "No contributions on March 27th.".to_string()),
                55 => (3, "9 contributions on March 26th.".to_string()),
                _ => (0, "No contributions on earlier day.".to_string()),
            };
            days_owned.push((date, lvl, tip));
        }
        // Reverse order in HTML to prove parser sorts chronologically by data-date
        let reversed: Vec<(&str, u8, &str)> = days_owned
            .iter()
            .rev()
            .map(|(d, l, t)| (d.as_str(), *l, t.as_str()))
            .collect();
        let html = build_contrib_html(&reversed);

        let parsed = parse_github_contributions_html(&html, "chalz").unwrap();
        assert_eq!(parsed.today_commits, 16);
        // Last 7 days: indices 53..=59 => 0 + 0 + 9 + 0 + 3 + 1 + 16 = 29
        assert_eq!(parsed.week_commits, 29);
        assert_eq!(parsed.year_commits, 29);
        assert_eq!(parsed.streak_days, 3);
        // Full fetched calendar is retained (not truncated to 56 days)
        assert_eq!(parsed.grid_cells.len(), 60);
        assert_eq!(parsed.grid_cells.last().unwrap().count, 16);
        assert_eq!(parsed.grid_cells.last().unwrap().level, 4);
        assert_eq!(parsed.grid_cells[58].count, 1);

        // Case 2: today == 0, yesterday > 0 -> streak continues from yesterday
        let html_yesterday = build_contrib_html(&[
            ("2026-03-26", 0, "No contributions on March 26th."),
            ("2026-03-27", 2, "4 contributions on March 27th."),
            ("2026-03-28", 1, "1 contribution on March 28th."),
            ("2026-03-29", 3, "8 contributions on March 29th."),
            ("2026-03-30", 0, "No contributions on March 30th."),
        ]);
        let parsed_y = parse_github_contributions_html(&html_yesterday, "chalz").unwrap();
        assert_eq!(parsed_y.today_commits, 0);
        assert_eq!(parsed_y.streak_days, 3);
        assert_eq!(parsed_y.week_commits, 13);

        // Case 3: broken streak (today == 0 and yesterday == 0)
        let html_broken = build_contrib_html(&[
            ("2026-03-27", 3, "5 contributions on March 27th."),
            ("2026-03-28", 2, "2 contributions on March 28th."),
            ("2026-03-29", 0, "No contributions on March 29th."),
            ("2026-03-30", 0, "No contributions on March 30th."),
        ]);
        let parsed_b = parse_github_contributions_html(&html_broken, "chalz").unwrap();
        assert_eq!(parsed_b.today_commits, 0);
        assert_eq!(parsed_b.streak_days, 0);

        // Case 4 (M8): stale calendar whose last cell is yesterday -> today == 0, streak stays intact
        let html_stale_yesterday = build_contrib_html(&[
            ("2026-03-27", 1, "2 contributions on March 27th."),
            ("2026-03-28", 2, "4 contributions on March 28th."),
            ("2026-03-29", 3, "7 contributions on March 29th."),
        ]);
        let parsed_sy =
            parse_github_contributions_with_today(&html_stale_yesterday, "chalz", "2026-03-30")
                .unwrap();
        assert_eq!(parsed_sy.today_commits, 0);
        assert_eq!(parsed_sy.streak_days, 3);
        assert_eq!(parsed_sy.week_commits, 13);

        // Case 5 (M8): stale calendar 3 days old -> today == 0 and streak == 0
        let parsed_stale_3d =
            parse_github_contributions_with_today(&html_stale_yesterday, "chalz", "2026-04-01")
                .unwrap();
        assert_eq!(parsed_stale_3d.today_commits, 0);
        assert_eq!(parsed_stale_3d.streak_days, 0);
    }

    #[test]
    fn youtube_parser_supports_page_header_view_model_and_c4_and_ignores_recommended_channels() {
        // Modern pageHeaderViewModel
        let html_modern = r#"
            <html><head><script>
            var ytInitialData = {
                "header": {
                    "pageHeaderRenderer": {
                        "content": {
                            "pageHeaderViewModel": {
                                "metadata": {
                                    "contentMetadataViewModel": {
                                        "metadataRows": [
                                            {"metadataParts": [{"text": {"content": "@imnotchalz"}}]},
                                            {"metadataParts": [
                                                {"accessibilityLabel": "7.42 thousand subscribers, 13 videos", "text": {"content": "7.42K subscribers"}},
                                                {"text": {"content": "13 videos"}}
                                            ]}
                                        ]
                                    }
                                }
                            }
                        }
                    }
                },
                "contents": {
                    "featured": {
                        "subscriberCountText": {"simpleText": "999M subscribers"}
                    }
                }
            };
            </script></head></html>
        "#;
        let modern = parse_youtube_channel_html(html_modern, "imnotchalz").unwrap();
        assert_eq!(modern.subscriber_display, "7.42K");

        // Classic c4TabbedHeaderRenderer
        let html_c4 = r#"
            <html><body><script>
            var ytInitialData = {
                "header": {
                    "c4TabbedHeaderRenderer": {
                        "subscriberCountText": {"simpleText": "3.8M subscribers"}
                    }
                }
            };
            </script></body></html>
        "#;
        let classic = parse_youtube_channel_html(html_c4, "creator").unwrap();
        assert_eq!(classic.subscriber_display, "3.8M");

        // Regression test: recommended/featured channel elsewhere in HTML MUST be ignored
        let html_only_recommended = r#"
            <html><body><script>
            var ytInitialData = {
                "header": {
                    "pageHeaderRenderer": {
                        "content": {
                            "pageHeaderViewModel": {
                                "metadata": {
                                    "contentMetadataViewModel": {
                                        "metadataRows": [
                                            {"metadataParts": [{"text": {"content": "@emptychan"}}]}
                                        ]
                                    }
                                }
                            }
                        }
                    }
                },
                "contents": {
                    "twoColumnBrowseResultsRenderer": {
                        "featuredChannel": {
                            "c4TabbedHeaderRenderer": {
                                "subscriberCountText": {"simpleText": "12.5M subscribers"}
                            }
                        }
                    }
                }
            };
            </script></body></html>
        "#;
        assert!(parse_youtube_channel_html(html_only_recommended, "emptychan").is_err());

        // Normalization edge cases (including comma-grouped numbers)
        assert_eq!(
            normalize_subscriber_count("7.42 thousand subscribers, 13 videos").as_deref(),
            Some("7.42K")
        );
        assert_eq!(
            normalize_subscriber_count("3.8 million subscribers").as_deref(),
            Some("3.8M")
        );
        assert_eq!(
            normalize_subscriber_count("12K subscribers").as_deref(),
            Some("12K")
        );
        assert_eq!(
            normalize_subscriber_count("420 subscribers").as_deref(),
            Some("420")
        );
        assert_eq!(
            normalize_subscriber_count("1,250 subscribers").as_deref(),
            Some("1.25K")
        );
        assert_eq!(
            normalize_subscriber_count("12,345 subscribers, 40 videos").as_deref(),
            Some("12.3K")
        );
        assert_eq!(
            normalize_subscriber_count("1,200,000 subscribers").as_deref(),
            Some("1.2M")
        );
        assert_eq!(
            normalize_subscriber_count("999,950 subscribers").as_deref(),
            Some("1M")
        );
        assert_eq!(
            normalize_subscriber_count("No subscribers").as_deref(),
            Some("0")
        );
        assert_eq!(
            normalize_subscriber_count("No subscribers, 0 videos").as_deref(),
            Some("0")
        );
        assert_eq!(format_compact_count(999_950), "1M");
        assert_eq!(format_compact_count(999_499), "999K");
        assert_eq!(format_compact_count(999_950_000), "1B");
    }

    #[test]
    fn extract_html_attr_terminates_cleanly_on_self_closing_and_stray_slashes() {
        assert_eq!(extract_html_attr(r#"class="x" /"#, "data-date"), None);
        assert_eq!(extract_html_attr(r#"<td class="x" />"#, "data-date"), None);
        assert_eq!(extract_html_attr(r#"<tool-tip />"#, "for"), None);
        assert_eq!(
            extract_html_attr(r#"class="x" / data-date="2026-12-25""#, "data-date").as_deref(),
            Some("2026-12-25")
        );
        assert_eq!(extract_html_attr(r#"=== / === "#, "id"), None);
    }

    #[test]
    fn sanitize_x_handle_validates_official_rules() {
        assert_eq!(sanitize_x_handle("imnotchalz"), Some("imnotchalz".into()));
        assert_eq!(sanitize_x_handle("  @Chalz_01  "), Some("Chalz_01".into()));
        assert_eq!(sanitize_x_handle("a"), Some("a".into()));
        assert_eq!(sanitize_x_handle(&"x".repeat(15)), Some("x".repeat(15)));
        assert_eq!(
            x_profile_url("@imnotchalz"),
            Some("https://x.com/imnotchalz".into())
        );

        for bad in [
            "",
            "   ",
            "@",
            "@@imnotchalz",
            "bad-dash",
            "bad.dot",
            "user/status",
            "user?foo=1",
            "bad space",
            &"x".repeat(16),
            "中文账号",
            "chalz🔥",
            "../etc",
        ] {
            assert_eq!(sanitize_x_handle(bad), None, "expected rejection for {bad:?}");
            assert_eq!(x_profile_url(bad), None);
        }
    }

    #[test]
    fn parse_fxtwitter_profile_handles_ok_404_and_malformed() {
        let ok_body = r#"{
            "code": 200,
            "message": "OK",
            "user": {
                "screen_name": "imnotchalz",
                "followers": 12450,
                "following": 180
            }
        }"#;
        let parsed = parse_fxtwitter_profile(ok_body, "imnotchalz").unwrap();
        assert_eq!(parsed.handle, "imnotchalz");
        assert_eq!(parsed.followers, 12_450);
        assert_eq!(parsed.followers_display, "12.5K");

        let ok_small = r#"{"code":200,"user":{"followers":420}}"#;
        assert_eq!(
            parse_fxtwitter_profile(ok_small, "chalz")
                .unwrap()
                .followers_display,
            "420"
        );

        // 404 or non-200 code fails cleanly
        assert!(parse_fxtwitter_profile(
            r#"{"code":404,"message":"User not found"}"#,
            "ghost"
        )
        .is_err());
        assert!(parse_fxtwitter_profile(
            r#"{"code":401,"message":"Protected","user":{"followers":99}}"#,
            "priv"
        )
        .is_err());

        // Missing followers or malformed JSON fails cleanly
        assert!(parse_fxtwitter_profile(r#"{"code":200,"user":{}}"#, "chalz").is_err());
        assert!(parse_fxtwitter_profile("not json at all", "chalz").is_err());
    }

    #[test]
    fn full_year_calendar_aligns_weekdays_computes_non_overlapping_months_and_year_commits() {
        // Known weekday verification: 1970-01-01 = Thu (4), 2026-01-04 = Sun (0), 2026-12-25 = Fri (5)
        assert_eq!(iso_date_weekday("1970-01-01"), Some(4));
        assert_eq!(iso_date_weekday("2026-01-04"), Some(0));
        assert_eq!(iso_date_weekday("2026-03-30"), Some(1));
        assert_eq!(iso_date_weekday("2026-12-25"), Some(5));

        // Build a full 370-day calendar ending on 2026-12-25 (Friday)
        let end_day = parse_iso_date_days("2026-12-25").unwrap();
        let start_day = end_day - 369;
        let mut days_owned: Vec<(String, u8, String)> = Vec::with_capacity(370);
        for i in 0..370 {
            let d = format_days_to_iso(start_day + i);
            let count = if i >= 70 { 2u32 } else { 0u32 }; // 300-day active streak!
            let lvl = if count > 0 { 2 } else { 0 };
            let tip = if count > 0 {
                format!("{count} contributions on day {i}.")
            } else {
                "No contributions.".to_string()
            };
            days_owned.push((d, lvl, tip));
        }
        let refs: Vec<(&str, u8, &str)> = days_owned
            .iter()
            .map(|(d, l, t)| (d.as_str(), *l, t.as_str()))
            .collect();
        let html = build_contrib_html(&refs);

        let mut parsed =
            parse_github_contributions_with_today(&html, "imnotchalz", "2026-12-25").unwrap();
        assert_eq!(parsed.grid_cells.len(), 370);
        assert_eq!(parsed.year_commits, 600);
        assert_eq!(parsed.today_commits, 2);
        assert_eq!(parsed.week_commits, 14);
        assert_eq!(parsed.streak_days, 300);

        // Calendar grid aligns every cell to its true weekday (0=Sun..6=Sat) within <=53 cols
        let grid = build_github_calendar_grid(&parsed.grid_cells, "2026-12-25");
        assert!(grid.weeks >= 52 && grid.weeks <= PULSE_CALENDAR_MAX_WEEKS);
        assert!(!grid.cells.is_empty());
        for cell in &grid.cells {
            assert_eq!(
                Some(cell.row),
                iso_date_weekday(&cell.date),
                "cell {} row {} != weekday",
                cell.date,
                cell.row
            );
            assert!(cell.col < grid.weeks);
        }
        let today_cells: Vec<&PulseCalendarCell> =
            grid.cells.iter().filter(|c| c.is_today).collect();
        assert_eq!(today_cells.len(), 1);
        assert_eq!(today_cells[0].date, "2026-12-25");
        assert_eq!(today_cells[0].row, 5); // Friday

        // Non-overlapping month labels: strictly spaced >= 3 columns apart, valid months 1..=12
        // Calendar starts on Sunday 2025-12-21 (leading stub) -> col 0 Dec is replaced by col 2 Jan,
        // so ALL 12 full months (1..=12, including January) are present!
        assert_eq!(grid.month_labels.len(), 12);
        let months: Vec<u8> = grid.month_labels.iter().map(|&(_, m)| m).collect();
        assert_eq!(months, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        for pair in grid.month_labels.windows(2) {
            assert!(
                pair[1].0 >= pair[0].0 + 3,
                "month labels {:?} and {:?} are closer than 3 columns",
                pair[0],
                pair[1]
            );
        }

        // 300-day streak recompute over full 370-day calendar:
        // Next day (2026-12-26) before today's commit keeps 300-day streak intact, today=0
        recompute_github_stats_for_today(&mut parsed, "2026-12-26");
        assert_eq!(parsed.today_commits, 0);
        assert_eq!(parsed.streak_days, 300);
        assert_eq!(parsed.year_commits, 600);

        // Two days later (2026-12-27) breaks streak to 0
        recompute_github_stats_for_today(&mut parsed, "2026-12-27");
        assert_eq!(parsed.today_commits, 0);
        assert_eq!(parsed.streak_days, 0);
    }

    #[test]
    fn retry_interval_keeps_normal_cadence_for_permanent_404_and_backs_off_for_transient_errors() {
        let healthy = Ok(PulseSnapshot {
            has_data: true,
            ..Default::default()
        });
        assert_eq!(
            next_pulse_refresh_delay(&healthy, 2),
            (Duration::from_secs(HEALTHY_REFRESH_SECS), 0)
        );

        // Single provider permanent 404 alongside healthy providers stays on 20-min cadence
        let partial_404 = Ok(PulseSnapshot {
            has_data: true,
            error: Some("X: fxtwitter code 404".into()),
            ..Default::default()
        });
        assert_eq!(
            next_pulse_refresh_delay(&partial_404, 0),
            (Duration::from_secs(HEALTHY_REFRESH_SECS), 0)
        );

        let all_404_err: Result<PulseSnapshot, String> =
            Err("GitHub: Contributions HTTP 404 | X: X HTTP 404".into());
        assert_eq!(
            next_pulse_refresh_delay(&all_404_err, 1),
            (Duration::from_secs(HEALTHY_REFRESH_SECS), 0)
        );

        // Mixed 404 + transient 503 uses fast retry backoff
        let mixed_err = Ok(PulseSnapshot {
            has_data: true,
            error: Some("X: fxtwitter code 404 | YouTube: YouTube HTTP 503".into()),
            ..Default::default()
        });
        assert_eq!(
            next_pulse_refresh_delay(&mixed_err, 0),
            (Duration::from_secs(RETRY_SECS[0]), 1)
        );
        assert_eq!(
            next_pulse_refresh_delay(&mixed_err, 1),
            (Duration::from_secs(RETRY_SECS[1]), 2)
        );
        assert_eq!(
            next_pulse_refresh_delay(&mixed_err, 3),
            (Duration::from_secs(RETRY_SECS[3]), 3)
        );

        // Transient network error backs off along RETRY_SECS
        let transient_err: Result<PulseSnapshot, String> =
            Err("GitHub: WinHttpSendRequest failed".into());
        assert_eq!(
            next_pulse_refresh_delay(&transient_err, 0),
            (Duration::from_secs(RETRY_SECS[0]), 1)
        );
    }

    #[test]
    fn pulse_cache_round_trips_atomically_and_invalidates_on_handle_change() {
        let dir = std::env::temp_dir().join(format!(
            "chalzdock_pulse_cache_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cache_path = dir.join("pulse_cache.json");

        let snap = PulseSnapshot {
            github_user: "imnotchalz".into(),
            youtube_handle: "imnotchalz".into(),
            x_handle: "imnotchalz".into(),
            github: Some(PulseGitHubStats {
                username: "imnotchalz".into(),
                today_commits: 5,
                week_commits: 24,
                year_commits: 5,
                streak_days: 14,
                grid_cells: vec![PulseDayCell {
                    date: "2026-03-30".into(),
                    level: 3,
                    count: 5,
                }],
            }),
            youtube: Some(PulseYouTubeStats {
                handle: "imnotchalz".into(),
                subscriber_display: "7.42K".into(),
                raw_label: "7.42 thousand subscribers".into(),
            }),
            x: Some(PulseXStats {
                handle: "imnotchalz".into(),
                followers: 12_450,
                followers_display: "12.5K".into(),
            }),
            updated_unix: 1_775_000_000,
            has_data: true,
            loading: false,
            error: None,
        };

        save_pulse_cache_to(&cache_path, &snap).unwrap();
        assert!(cache_path.is_file());

        // Exact (and case-insensitive) 3-handle match loads cached snapshot & recomputes for today
        let loaded = load_pulse_cache_from_for_today(
            &cache_path,
            "ImNotChalz",
            "imnotchalz",
            "ImNotChalz",
            "2026-03-30",
        )
        .unwrap();
        assert_eq!(loaded.github.as_ref().unwrap().today_commits, 5);
        assert_eq!(loaded.github.as_ref().unwrap().year_commits, 5);
        assert_eq!(loaded.github.as_ref().unwrap().streak_days, 14);
        assert_eq!(loaded.youtube.as_ref().unwrap().subscriber_display, "7.42K");
        assert_eq!(loaded.x.as_ref().unwrap().followers_display, "12.5K");

        // M5: Loading a cache snapshot 3 days later recomputes today_commits == 0 and streak_days == 0
        let stale = load_pulse_cache_from_for_today(
            &cache_path,
            "imnotchalz",
            "imnotchalz",
            "imnotchalz",
            "2026-04-02",
        )
        .unwrap();
        assert_eq!(stale.github.as_ref().unwrap().today_commits, 0);
        assert_eq!(stale.github.as_ref().unwrap().streak_days, 0);

        // Changing any of the 3 handles invalidates cache cleanly
        assert!(load_pulse_cache_from_for_today(
            &cache_path,
            "otheruser",
            "imnotchalz",
            "imnotchalz",
            "2026-03-30"
        )
        .is_none());
        assert!(load_pulse_cache_from_for_today(
            &cache_path,
            "imnotchalz",
            "otherchannel",
            "imnotchalz",
            "2026-03-30"
        )
        .is_none());
        assert!(load_pulse_cache_from_for_today(
            &cache_path,
            "imnotchalz",
            "imnotchalz",
            "otherx",
            "2026-03-30"
        )
        .is_none());
        assert!(load_pulse_cache_from_for_today(&cache_path, "", "", "", "2026-03-30").is_none());

        // L5: clearing cache deletes the file
        clear_pulse_cache_at(&cache_path);
        assert!(!cache_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zero_network_gate_parks_worker_when_all_handles_empty_or_disabled() {
        assert!(!should_poll_pulse(true, "", "", ""));
        assert!(!should_poll_pulse(false, "chalz", "chalz", "chalz"));
        assert!(should_poll_pulse(true, "chalz", "", ""));
        assert!(should_poll_pulse(true, "", "chalz", ""));
        assert!(should_poll_pulse(true, "", "", "chalz"));

        // Spawning PulseWorker with empty handles or disabled=false never enters loading state
        let parked_empty = PulseWorker::start_if(true, "", "", "");
        assert!(!parked_empty.snapshot().loading);
        assert!(!parked_empty.snapshot().is_configured());

        let parked_disabled = PulseWorker::start_if(false, "chalz", "chalz", "chalz");
        assert!(!parked_disabled.snapshot().loading);
        assert!(parked_disabled.snapshot().is_configured());
    }

    #[test]
    fn recompute_preserves_long_streak_when_active_run_reaches_oldest_cached_cell() {
        let base_day = parse_iso_date_days("2026-02-03").unwrap();
        let make_56_cells = |today_active: bool| -> Vec<PulseDayCell> {
            (0..56)
                .map(|i| {
                    let date = format_days_to_iso(base_day + i);
                    let active = i < 55 || today_active;
                    PulseDayCell {
                        date,
                        level: if active { 2 } else { 0 },
                        count: if active { 3 } else { 0 },
                    }
                })
                .collect()
        };
        let today_iso = format_days_to_iso(base_day + 55);

        // Case 1: 56 cached days all active with stored_streak = 300 -> stays 300
        let mut gh_active = PulseGitHubStats {
            username: "chalz".into(),
            today_commits: 3,
            week_commits: 21,
            year_commits: 168,
            streak_days: 300,
            grid_cells: make_56_cells(true),
        };
        recompute_github_stats_for_today(&mut gh_active, &today_iso);
        assert_eq!(gh_active.today_commits, 3);
        assert_eq!(gh_active.year_commits, 168);
        assert_eq!(gh_active.streak_days, 300);

        // Case 2: today == 0, yesterday active (all prior 55 active), stored_streak = 300 -> stays 300 (NOT 55!)
        let mut gh_before_first_commit = PulseGitHubStats {
            username: "chalz".into(),
            today_commits: 9,
            week_commits: 21,
            year_commits: 165,
            streak_days: 300,
            grid_cells: make_56_cells(false),
        };
        recompute_github_stats_for_today(&mut gh_before_first_commit, &today_iso);
        assert_eq!(gh_before_first_commit.today_commits, 0);
        assert_eq!(gh_before_first_commit.year_commits, 165);
        assert_eq!(gh_before_first_commit.streak_days, 300);

        // Case 3: crossing midnight 2 days later -> streak breaks to 0
        let two_days_later = format_days_to_iso(base_day + 57);
        recompute_github_stats_for_today(&mut gh_active, &two_days_later);
        assert_eq!(gh_active.today_commits, 0);
        assert_eq!(gh_active.streak_days, 0);
    }

    #[test]
    fn legacy_cache_json_with_removed_github_api_fields_deserializes_cleanly() {
        let legacy_json = r#"{
            "github_user": "imnotchalz",
            "youtube_handle": "imnotchalz",
            "x_handle": "imnotchalz",
            "github": {
                "username": "imnotchalz",
                "today_commits": 4,
                "week_commits": 12,
                "year_commits": 420,
                "streak_days": 9,
                "total_stars": 250,
                "followers": 90,
                "grid_cells": [],
                "api_rate_limited": false
            },
            "has_data": true
        }"#;
        let parsed: PulseSnapshot = serde_json::from_str(legacy_json).unwrap();
        let gh = parsed.github.unwrap();
        assert_eq!(gh.username, "imnotchalz");
        assert_eq!(gh.year_commits, 420);
        assert_eq!(gh.streak_days, 9);
    }

    fn format_days_to_iso(days_since_epoch: i64) -> String {
        // Howard Hinnant civil_from_days
        let z = days_since_epoch + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        let year = y + if m <= 2 { 1 } else { 0 };
        format!("{year:04}-{m:02}-{d:02}")
    }
}
