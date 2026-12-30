use crate::config::StartPinnedApp;
use crate::i18n::{tr, tr_fmt};
use crate::shell::icons::{extract_icon, RawIcon};
use crate::shell::windows::{apps_folder_id, extract_package_family, DockAppItem};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, INFINITE};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem,
    KF_FLAG_DEFAULT, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    QS_ALLINPUT, WM_QUIT,
};

fn next_catalog_version() -> u64 {
    static NEXT_VERSION: AtomicU64 = AtomicU64::new(1);
    NEXT_VERSION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone)]
pub struct AppEntry {
    #[allow(dead_code)]
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub target: String,
    pub is_pinned: bool,
    pub is_system: bool,
    name_lower: String,
    subtitle_lower: String,
    package_family: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct RecentFile {
    #[serde(default)]
    recent: Vec<String>,
}

#[derive(Default)]
struct IconCache {
    icons: HashMap<String, Option<RawIcon>>,
    in_flight: HashSet<String>,
}

struct IconWakeEvent(HANDLE);

// The kernel event supports concurrent waits and signals. Arc keeps it open for both.
unsafe impl Send for IconWakeEvent {}
unsafe impl Sync for IconWakeEvent {}

impl IconWakeEvent {
    fn signal(&self) {
        if let Err(error) = unsafe { SetEvent(self.0) } {
            eprintln!("Failed to signal catalog icon worker: {error}");
        }
    }
}

impl Drop for IconWakeEvent {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct IconWorker {
    queue: Sender<String>,
    wake_event: Arc<IconWakeEvent>,
    shutdown: Arc<AtomicBool>,
    #[cfg(test)]
    thread: Option<thread::JoinHandle<()>>,
}

impl Drop for IconWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        self.wake_event.signal();
    }
}

#[derive(Debug, Clone, Default)]
struct StartPinRules {
    pinned: Vec<StartPinnedApp>,
    unpinned: Vec<String>,
    /// Legacy non-AppsFolder Store pins (e.g. TaskBar `.lnk` or `WindowsApps\...`) that were
    /// unpinned, keyed by `(package_family_lower, name_lower)` so scanned `AppsFolder` entries
    /// stay unpinned without conflating distinct apps in a multi-app package.
    unpinned_store_apps: Vec<(String, String)>,
    /// Pre-heal legacy targets recorded in memory on startup (`pin.id` or canonical healed
    /// target -> original legacy `launch_target`), never persisted to `pinned.json`.
    legacy_targets: HashMap<String, String>,
}

/// Normalizes a launch target path/URI for stable cross-reload Start pin identity.
pub fn canonical_target_key(target: &str) -> String {
    let trimmed = target.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed.replace('/', "\\").to_ascii_lowercase()
}

/// Returns the best canonical target string for a Dock item (`launch_target` preferred over `exe_path`).
pub fn canonical_item_target(item: &DockAppItem) -> String {
    let raw = if !item.launch_target.trim().is_empty() {
        item.launch_target.as_str()
    } else {
        item.exe_path.as_str()
    };
    raw.trim().trim_matches('"').trim().to_string()
}

/// Produces a stable Start pin/unpin key that distinguishes same-name shortcuts with different targets.
pub fn stable_start_pin_key(id: &str, target: &str, name: &str) -> String {
    let norm_target = canonical_target_key(target);
    if !norm_target.is_empty() {
        return format!("target:{norm_target}");
    }
    let norm_id = id.trim().to_ascii_lowercase();
    if !norm_id.is_empty() {
        return format!("id:{norm_id}");
    }
    format!("name:{}", name.trim().to_ascii_lowercase())
}

fn entry_dedupe_key(id: &str, target: &str, name_lower: &str) -> String {
    stable_start_pin_key(id, target, name_lower)
}

fn same_store_app_identity(
    a_target: &str,
    a_name_lower: &str,
    a_family: Option<&str>,
    b_target: &str,
    b_name_lower: &str,
    b_family: Option<&str>,
) -> bool {
    let fam_a = a_family
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| extract_package_family(a_target));
    let fam_b = b_family
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| extract_package_family(b_target));
    let (Some(fam_a), Some(fam_b)) = (fam_a, fam_b) else {
        return false;
    };
    if fam_a != fam_b {
        return false;
    }
    if let (Some(id_a), Some(id_b)) = (apps_folder_id(a_target), apps_folder_id(b_target)) {
        return id_a.eq_ignore_ascii_case(id_b);
    }
    !a_name_lower.is_empty() && a_name_lower == b_name_lower
}

fn same_app_identity(
    a_id: &str,
    a_target: &str,
    a_name_lower: &str,
    b_id: &str,
    b_target: &str,
    b_name_lower: &str,
) -> bool {
    let at = canonical_target_key(a_target);
    let bt = canonical_target_key(b_target);
    if !at.is_empty() && !bt.is_empty() {
        return at == bt
            || same_store_app_identity(a_target, a_name_lower, None, b_target, b_name_lower, None);
    }
    if !a_id.is_empty() && !b_id.is_empty() && a_id.eq_ignore_ascii_case(b_id) {
        return true;
    }
    at.is_empty() && bt.is_empty() && a_name_lower == b_name_lower
}

fn is_legacy_unpin_unambiguous(
    key_lower: &str,
    name_counts: &HashMap<String, usize>,
    id_counts: &HashMap<String, usize>,
) -> bool {
    let by_name = name_counts.get(key_lower).copied().unwrap_or(0);
    let by_id = id_counts.get(key_lower).copied().unwrap_or(0);
    (by_name == 1 && by_id <= 1) || (by_id == 1 && by_name <= 1)
}

fn legacy_windows_apps_rule_matches_store_app(
    rule_target: &str,
    entry_target: &str,
    entry_name_lower: &str,
    entry_family: &str,
) -> bool {
    if apps_folder_id(rule_target).is_some()
        || extract_package_family(rule_target).as_deref() != Some(entry_family)
    {
        return false;
    }
    let stem = Path::new(rule_target)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let app_id_lower = apps_folder_id(entry_target)
        .and_then(|id| id.split_once('!').map(|(_, app)| app.to_ascii_lowercase()));
    !stem.is_empty()
        && (stem == entry_name_lower
            || app_id_lower.as_deref() == Some(stem.as_str())
            || (!entry_name_lower.is_empty()
                && (stem.contains(entry_name_lower) || entry_name_lower.contains(&stem))))
}

fn unpin_rule_matches_item_with_legacy(
    raw_rule: &str,
    item: &DockAppItem,
    extra_keys: &[String],
    legacy_targets: &HashMap<String, String>,
) -> bool {
    let key = raw_rule.trim().to_ascii_lowercase();
    if key.is_empty() {
        return false;
    }
    let target = canonical_item_target(item);
    let stable_key = stable_start_pin_key(&item.id, &target, &item.name);
    if key == stable_key || extra_keys.iter().any(|ek| ek == &key) {
        return true;
    }
    let norm_target = canonical_target_key(&target);
    let legacy_target = legacy_targets
        .get(&item.id)
        .or_else(|| legacy_targets.get(&norm_target))
        .map(String::as_str);
    if let Some(lt) = legacy_target {
        if key == stable_start_pin_key(&item.id, lt, &item.name)
            || key.strip_prefix("target:") == Some(canonical_target_key(lt).as_str())
        {
            return true;
        }
    }
    if let Some(t) = key.strip_prefix("target:") {
        let item_family = item
            .package_family
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .or_else(|| extract_package_family(&target));
        if let Some(ref fam) = item_family {
            let name_lower = item.name.to_ascii_lowercase();
            if legacy_windows_apps_rule_matches_store_app(t, &target, &name_lower, fam) {
                return true;
            }
        }
    }
    false
}

fn matches_unpin_rule(
    id: &str,
    target: &str,
    name_lower: &str,
    package_family: Option<&str>,
    unpinned: &[String],
    unpinned_store_apps: &[(String, String)],
    name_counts: &HashMap<String, usize>,
    id_counts: &HashMap<String, usize>,
) -> bool {
    let target_norm = canonical_target_key(target);
    let id_lower = id.trim().to_ascii_lowercase();
    let entry_family = package_family
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| extract_package_family(target));

    if let Some(ref fam) = entry_family {
        if !name_lower.is_empty()
            && unpinned_store_apps
                .iter()
                .any(|(u_fam, u_name)| u_fam == fam && u_name == name_lower)
        {
            return true;
        }
    }

    for raw in unpinned {
        let key = raw.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        if let Some(t) = key.strip_prefix("target:") {
            if !target_norm.is_empty() && target_norm == t {
                return true;
            }
            if let Some(ref fam) = entry_family {
                // Only match legacy non-AppsFolder Store target rules (e.g. WindowsApps\...\App.exe)
                // by package family; explicit AppsFolder rules require exact AUMID match above so
                // multi-app packages never conflate.
                if legacy_windows_apps_rule_matches_store_app(t, target, name_lower, fam) {
                    return true;
                }
            }
        } else if let Some(rule_id) = key.strip_prefix("id:") {
            if !id_lower.is_empty() && id_lower == rule_id {
                return true;
            }
        } else if let Some(rule_name) = key.strip_prefix("name:") {
            if target_norm.is_empty()
                && name_lower == rule_name
                && name_counts.get(name_lower).copied().unwrap_or(0) <= 1
            {
                return true;
            }
        } else {
            // Legacy bare string (name or id): only apply when unambiguous across distinct apps
            if (name_lower == key || id_lower == key)
                && is_legacy_unpin_unambiguous(&key, name_counts, id_counts)
            {
                return true;
            }
        }
    }
    false
}

pub struct AppCatalog {
    entries: Arc<Mutex<Vec<AppEntry>>>,
    entries_version: Arc<AtomicU64>,
    pin_rules: Arc<Mutex<StartPinRules>>,
    recent: Vec<String>,
    icon_cache: Arc<Mutex<IconCache>>,
    icons_version: Arc<AtomicU64>,
    icon_worker: Mutex<Option<IconWorker>>,
}

impl Default for AppCatalog {
    fn default() -> Self {
        Self {
            entries: Arc::default(),
            entries_version: Arc::new(AtomicU64::new(next_catalog_version())),
            pin_rules: Arc::default(),
            recent: Vec::new(),
            icon_cache: Arc::default(),
            icons_version: Arc::new(AtomicU64::new(next_catalog_version())),
            icon_worker: Mutex::default(),
        }
    }
}

impl AppCatalog {
    #[allow(dead_code)]
    pub fn start(pinned: &[DockAppItem]) -> Self {
        Self::start_with_pins(pinned, &[], &[])
    }

    #[allow(dead_code)]
    pub fn start_with_pins(
        pinned: &[DockAppItem],
        start_pinned: &[StartPinnedApp],
        start_unpinned: &[String],
    ) -> Self {
        Self::start_with_pins_and_legacy(pinned, start_pinned, start_unpinned, &HashMap::new())
    }

    pub fn start_with_pins_and_legacy(
        pinned: &[DockAppItem],
        start_pinned: &[StartPinnedApp],
        start_unpinned: &[String],
        legacy_targets: &HashMap<String, String>,
    ) -> Self {
        let catalog =
            Self::build_initial_with_legacy(pinned, start_pinned, start_unpinned, legacy_targets);
        catalog.spawn_scan(scan_installed_apps);
        catalog
    }

    #[cfg(test)]
    fn build_initial(
        pinned: &[DockAppItem],
        start_pinned: &[StartPinnedApp],
        start_unpinned: &[String],
    ) -> Self {
        Self::build_initial_with_legacy(pinned, start_pinned, start_unpinned, &HashMap::new())
    }

    pub(crate) fn build_initial_with_legacy(
        pinned: &[DockAppItem],
        start_pinned: &[StartPinnedApp],
        start_unpinned: &[String],
        legacy_targets: &HashMap<String, String>,
    ) -> Self {
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        let mut id_counts: HashMap<String, usize> = HashMap::new();
        let mut seen_for_count: HashSet<String> = HashSet::new();
        for sp in start_pinned {
            let nl = sp.name.to_ascii_lowercase();
            let dk = entry_dedupe_key(&sp.id, &sp.target, &nl);
            if seen_for_count.insert(dk) {
                *name_counts.entry(nl).or_insert(0) += 1;
                *id_counts.entry(sp.id.to_ascii_lowercase()).or_insert(0) += 1;
            }
        }
        for p in pinned {
            let nl = p.name.to_ascii_lowercase();
            let tgt = canonical_item_target(p);
            let dk = entry_dedupe_key(&p.id, &tgt, &nl);
            if seen_for_count.insert(dk) {
                *name_counts.entry(nl).or_insert(0) += 1;
                *id_counts.entry(p.id.to_ascii_lowercase()).or_insert(0) += 1;
            }
        }

        let mut stored_legacy_targets: HashMap<String, String> = HashMap::new();
        let mut initial = Vec::new();
        let mut seen = HashSet::new();
        let mut unpinned_store_apps: Vec<(String, String)> = Vec::new();
        for p in pinned {
            let name_lower = p.name.to_ascii_lowercase();
            let target = canonical_item_target(p);
            let norm_target = canonical_target_key(&target);
            let legacy_target = legacy_targets
                .get(&p.id)
                .or_else(|| legacy_targets.get(&norm_target))
                .map(String::as_str);
            if let Some(lt) = legacy_target {
                stored_legacy_targets.insert(p.id.clone(), lt.to_string());
                if !norm_target.is_empty() {
                    stored_legacy_targets.insert(norm_target.clone(), lt.to_string());
                }
            }
            let pkg_family = p
                .package_family
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
                .or_else(|| extract_package_family(&target))
                .or_else(|| legacy_target.and_then(extract_package_family));
            let matches_current = matches_unpin_rule(
                &p.id,
                &target,
                &name_lower,
                pkg_family.as_deref(),
                start_unpinned,
                &unpinned_store_apps,
                &name_counts,
                &id_counts,
            );
            let matches_legacy = legacy_target.is_some_and(|lt| {
                matches_unpin_rule(
                    &p.id,
                    lt,
                    &name_lower,
                    pkg_family.as_deref(),
                    start_unpinned,
                    &unpinned_store_apps,
                    &name_counts,
                    &id_counts,
                )
            });
            let is_legacy_non_apps_folder = apps_folder_id(&target).is_none()
                || legacy_target.is_some_and(|lt| apps_folder_id(lt).is_none());
            if is_legacy_non_apps_folder && (matches_current || matches_legacy) {
                if let Some(fam) = pkg_family {
                    if !name_lower.is_empty()
                        && !unpinned_store_apps
                            .iter()
                            .any(|(f, n)| f == &fam && n == &name_lower)
                    {
                        unpinned_store_apps.push((fam, name_lower));
                    }
                }
            }
        }

        for sp in start_pinned {
            let name_lower = sp.name.to_ascii_lowercase();
            let sp_family = extract_package_family(&sp.target);
            if matches_unpin_rule(
                &sp.id,
                &sp.target,
                &name_lower,
                sp_family.as_deref(),
                start_unpinned,
                &unpinned_store_apps,
                &name_counts,
                &id_counts,
            ) {
                if let Some(fam) = sp_family {
                    if apps_folder_id(&sp.target).is_none()
                        && !name_lower.is_empty()
                        && !unpinned_store_apps
                            .iter()
                            .any(|(f, n)| f == &fam && n == &name_lower)
                    {
                        unpinned_store_apps.push((fam, name_lower));
                    }
                }
                continue;
            }
            let dedupe = entry_dedupe_key(&sp.id, &sp.target, &name_lower);
            if seen.insert(dedupe) {
                let pinned_sub = tr("catalog.pinned_app");
                initial.push(AppEntry {
                    id: sp.id.clone(),
                    name: sp.name.clone(),
                    subtitle: pinned_sub.to_string(),
                    target: sp.target.clone(),
                    is_pinned: true,
                    is_system: false,
                    name_lower,
                    subtitle_lower: pinned_subtitle_lower(pinned_sub),
                    package_family: sp_family,
                });
            }
        }

        for p in pinned {
            let name_lower = p.name.to_ascii_lowercase();
            let target = canonical_item_target(p);
            let norm_target = canonical_target_key(&target);
            let legacy_target = stored_legacy_targets
                .get(&p.id)
                .or_else(|| stored_legacy_targets.get(&norm_target))
                .map(String::as_str);
            let pkg_family = p
                .package_family
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
                .or_else(|| extract_package_family(&target))
                .or_else(|| legacy_target.and_then(extract_package_family));
            let is_unpinned = matches_unpin_rule(
                &p.id,
                &target,
                &name_lower,
                pkg_family.as_deref(),
                start_unpinned,
                &unpinned_store_apps,
                &name_counts,
                &id_counts,
            ) || legacy_target.is_some_and(|lt| {
                matches_unpin_rule(
                    &p.id,
                    lt,
                    &name_lower,
                    pkg_family.as_deref(),
                    start_unpinned,
                    &unpinned_store_apps,
                    &name_counts,
                    &id_counts,
                )
            });
            if is_unpinned {
                continue;
            }
            let dedupe = entry_dedupe_key(&p.id, &target, &name_lower);
            let already_present = initial.iter().any(|e| {
                same_store_app_identity(
                    &e.target,
                    &e.name_lower,
                    e.package_family.as_deref(),
                    &target,
                    &name_lower,
                    pkg_family.as_deref(),
                )
            });
            if !already_present && seen.insert(dedupe) {
                let pinned_sub = tr("catalog.pinned_app");
                initial.push(AppEntry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    subtitle: pinned_sub.to_string(),
                    target,
                    is_pinned: true,
                    is_system: false,
                    name_lower,
                    subtitle_lower: pinned_subtitle_lower(pinned_sub),
                    package_family: pkg_family,
                });
            }
        }

        for b in builtin_entries() {
            let dedupe = entry_dedupe_key(&b.id, &b.target, &b.name_lower);
            if seen.insert(dedupe) {
                initial.push(b);
            }
        }

        Self {
            entries: Arc::new(Mutex::new(initial)),
            pin_rules: Arc::new(Mutex::new(StartPinRules {
                pinned: start_pinned.to_vec(),
                unpinned: start_unpinned.to_vec(),
                unpinned_store_apps,
                legacy_targets: stored_legacy_targets,
            })),
            recent: load_recent(),
            ..Self::default()
        }
    }

    /// Returns true if a persisted `start_unpinned_apps` rule refers to `item`, including any
    /// pre-heal legacy target or legacy `WindowsApps\<family>` target for the same Store app.
    pub fn unpin_rule_matches_item(&self, raw_rule: &str, item: &DockAppItem) -> bool {
        let Ok(rules) = self.pin_rules.lock() else {
            return unpin_rule_matches_item_with_legacy(raw_rule, item, &[], &HashMap::new());
        };
        unpin_rule_matches_item_with_legacy(raw_rule, item, &[], &rules.legacy_targets)
    }

    /// Returns true if a persisted `StartPinnedApp` entry refers to `item`, including healed
    /// Store identities and pre-heal legacy targets.
    pub fn start_pin_matches_item(&self, sp: &StartPinnedApp, item: &DockAppItem) -> bool {
        let name_l = item.name.to_ascii_lowercase();
        let target = canonical_item_target(item);
        let sp_nl = sp.name.to_ascii_lowercase();
        if same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, &target, &name_l)
            || same_store_app_identity(
                &sp.target,
                &sp_nl,
                None,
                &target,
                &name_l,
                item.package_family.as_deref(),
            )
        {
            return true;
        }
        let norm_target = canonical_target_key(&target);
        if let Ok(rules) = self.pin_rules.lock() {
            if let Some(lt) = rules
                .legacy_targets
                .get(&item.id)
                .or_else(|| rules.legacy_targets.get(&norm_target))
            {
                return same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, lt, &name_l);
            }
        }
        false
    }

    pub fn is_start_pinned(&self, item: &DockAppItem) -> bool {
        let name_l = item.name.to_ascii_lowercase();
        let target = canonical_item_target(item);
        let Ok(list) = self.entries.lock() else {
            return false;
        };
        list.iter().any(|e| {
            e.is_pinned
                && (same_app_identity(&e.id, &e.target, &e.name_lower, &item.id, &target, &name_l)
                    || same_store_app_identity(
                        &e.target,
                        &e.name_lower,
                        e.package_family.as_deref(),
                        &target,
                        &name_l,
                        item.package_family.as_deref(),
                    ))
        })
    }

    pub fn set_start_pinned(&self, item: &DockAppItem, pinned: bool) {
        let name_l = item.name.to_ascii_lowercase();
        let target = canonical_item_target(item);
        let stable_key = stable_start_pin_key(&item.id, &target, &item.name);
        let item_family = item
            .package_family
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .or_else(|| extract_package_family(&target));

        let mut extra_keys: Vec<String> = Vec::new();
        if let Ok(mut list) = self.entries.lock() {
            let mut matched = false;
            for entry in list.iter_mut() {
                if same_app_identity(
                    &entry.id,
                    &entry.target,
                    &entry.name_lower,
                    &item.id,
                    &target,
                    &name_l,
                ) || same_store_app_identity(
                    &entry.target,
                    &entry.name_lower,
                    entry.package_family.as_deref(),
                    &target,
                    &name_l,
                    item_family.as_deref(),
                ) {
                    let entry_key = stable_start_pin_key(&entry.id, &entry.target, &entry.name);
                    if entry_key != stable_key && !extra_keys.contains(&entry_key) {
                        extra_keys.push(entry_key);
                    }
                    entry.is_pinned = pinned;
                    if pinned && entry.subtitle.is_empty() {
                        let pinned_sub = tr("catalog.pinned_app");
                        entry.subtitle = pinned_sub.to_string();
                        entry.subtitle_lower = pinned_subtitle_lower(pinned_sub);
                    }
                    matched = true;
                }
            }
            if !matched && pinned {
                let pinned_sub = tr("catalog.pinned_app");
                list.push(AppEntry {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    subtitle: pinned_sub.to_string(),
                    target: target.clone(),
                    is_pinned: true,
                    is_system: false,
                    name_lower: name_l.clone(),
                    subtitle_lower: pinned_subtitle_lower(pinned_sub),
                    package_family: item_family.clone(),
                });
            }
            list.sort_by(|a, b| {
                b.is_pinned
                    .cmp(&a.is_pinned)
                    .then_with(|| a.name_lower.cmp(&b.name_lower))
                    .then_with(|| canonical_target_key(&a.target).cmp(&canonical_target_key(&b.target)))
            });
        }

        if let Ok(mut rules) = self.pin_rules.lock() {
            let norm_target = canonical_target_key(&target);
            let legacy_target = rules
                .legacy_targets
                .get(&item.id)
                .or_else(|| rules.legacy_targets.get(&norm_target))
                .cloned();
            if pinned {
                let legacy_snapshot = rules.legacy_targets.clone();
                rules.unpinned.retain(|k| {
                    !unpin_rule_matches_item_with_legacy(k, item, &extra_keys, &legacy_snapshot)
                });
                if let Some(ref fam) = item_family {
                    rules
                        .unpinned_store_apps
                        .retain(|(f, n)| !(f == fam && n == &name_l));
                }
                if !rules.pinned.iter().any(|sp| {
                    let sp_nl = sp.name.to_ascii_lowercase();
                    same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, &target, &name_l)
                        || same_store_app_identity(
                            &sp.target,
                            &sp_nl,
                            None,
                            &target,
                            &name_l,
                            item_family.as_deref(),
                        )
                        || legacy_target.as_deref().is_some_and(|lt| {
                            same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, lt, &name_l)
                        })
                }) {
                    rules.pinned.push(StartPinnedApp {
                        id: item.id.clone(),
                        name: item.name.clone(),
                        target: target.clone(),
                    });
                }
            } else {
                rules.pinned.retain(|sp| {
                    let sp_nl = sp.name.to_ascii_lowercase();
                    !(same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, &target, &name_l)
                        || same_store_app_identity(
                            &sp.target,
                            &sp_nl,
                            None,
                            &target,
                            &name_l,
                            item_family.as_deref(),
                        )
                        || legacy_target.as_deref().is_some_and(|lt| {
                            same_app_identity(&sp.id, &sp.target, &sp_nl, &item.id, lt, &name_l)
                        }))
                });
                for key in std::iter::once(stable_key).chain(extra_keys) {
                    if !rules
                        .unpinned
                        .iter()
                        .any(|k| k.trim().eq_ignore_ascii_case(&key))
                    {
                        rules.unpinned.push(key);
                    }
                }
                if let Some(fam) = item_family {
                    if (apps_folder_id(&target).is_none()
                        || legacy_target
                            .as_deref()
                            .is_some_and(|lt| apps_folder_id(lt).is_none()))
                        && !name_l.is_empty()
                        && !rules
                            .unpinned_store_apps
                            .iter()
                            .any(|(f, n)| f == &fam && n == &name_l)
                    {
                        rules.unpinned_store_apps.push((fam, name_l));
                    }
                }
            }
        }

        self.entries_version
            .store(next_catalog_version(), Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn scan_apps_folder_entry_for_test(&self, name: &str, aumid: &str) {
        let target = format!("shell:AppsFolder\\{aumid}");
        let package_family = extract_package_family(&target);
        let entry = AppEntry {
            id: format!("apps:{}", aumid.to_ascii_lowercase()),
            name: name.to_string(),
            subtitle: "Microsoft Store app".into(),
            target,
            is_pinned: false,
            is_system: false,
            name_lower: name.to_ascii_lowercase(),
            subtitle_lower: "microsoft store app".into(),
            package_family,
        };
        let handle = self.spawn_scan(move || vec![entry]);
        handle.join().unwrap();
    }

    fn spawn_scan(
        &self,
        scan: impl FnOnce() -> Vec<AppEntry> + Send + 'static,
    ) -> thread::JoinHandle<()> {
        let bg_entries = Arc::clone(&self.entries);
        let version = Arc::clone(&self.entries_version);
        let pin_rules = Arc::clone(&self.pin_rules);
        thread::spawn(move || {
            let scanned = scan();
            let rules_snap = pin_rules
                .lock()
                .map(|r| r.clone())
                .unwrap_or_default();
            if let Ok(mut list) = bg_entries.lock() {
                let mut existing: HashSet<String> = list
                    .iter()
                    .map(|e| entry_dedupe_key(&e.id, &e.target, &e.name_lower))
                    .collect();

                let mut name_counts: HashMap<String, usize> = HashMap::new();
                let mut id_counts: HashMap<String, usize> = HashMap::new();
                for e in list.iter().chain(scanned.iter()) {
                    *name_counts.entry(e.name_lower.clone()).or_insert(0) += 1;
                    *id_counts.entry(e.id.to_ascii_lowercase()).or_insert(0) += 1;
                }

                for mut item in scanned {
                    let dedupe = entry_dedupe_key(&item.id, &item.target, &item.name_lower);
                    if let Some(existing_entry) = list.iter_mut().find(|e| {
                        same_store_app_identity(
                            &e.target,
                            &e.name_lower,
                            e.package_family.as_deref(),
                            &item.target,
                            &item.name_lower,
                            item.package_family.as_deref(),
                        )
                    }) {
                        if apps_folder_id(&existing_entry.target).is_none()
                            && apps_folder_id(&item.target).is_some()
                        {
                            existing_entry.target = item.target.clone();
                        }
                        if existing_entry.package_family.is_none() {
                            existing_entry.package_family = item.package_family.clone();
                        }
                        existing.insert(dedupe);
                        continue;
                    }
                    if existing.insert(dedupe) {
                        let explicitly_unpinned = matches_unpin_rule(
                            &item.id,
                            &item.target,
                            &item.name_lower,
                            item.package_family.as_deref(),
                            &rules_snap.unpinned,
                            &rules_snap.unpinned_store_apps,
                            &name_counts,
                            &id_counts,
                        );
                        let explicitly_pinned = !explicitly_unpinned
                            && rules_snap.pinned.iter().any(|sp| {
                                let sp_nl = sp.name.to_ascii_lowercase();
                                same_app_identity(
                                    &sp.id,
                                    &sp.target,
                                    &sp_nl,
                                    &item.id,
                                    &item.target,
                                    &item.name_lower,
                                ) || same_store_app_identity(
                                    &sp.target,
                                    &sp_nl,
                                    None,
                                    &item.target,
                                    &item.name_lower,
                                    item.package_family.as_deref(),
                                )
                            });
                        item.is_pinned = explicitly_pinned;
                        list.push(item);
                    }
                }
                list.sort_by(|a, b| {
                    b.is_pinned
                        .cmp(&a.is_pinned)
                        .then_with(|| a.name_lower.cmp(&b.name_lower))
                        .then_with(|| {
                            canonical_target_key(&a.target).cmp(&canonical_target_key(&b.target))
                        })
                });
            }
            version.store(next_catalog_version(), Ordering::Release);
        })
    }

    pub fn entries_version(&self) -> u64 {
        self.entries_version.load(Ordering::Acquire)
    }

    pub fn icons_version(&self) -> u64 {
        self.icons_version.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> Vec<AppEntry> {
        self.entries.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn pinned_entries(&self) -> Vec<AppEntry> {
        self.snapshot()
            .into_iter()
            .filter(|e| e.is_pinned)
            .collect()
    }

    pub fn recent_entries(&self, limit: usize) -> Vec<AppEntry> {
        let all = self.snapshot();
        let mut out: Vec<AppEntry> = Vec::new();
        for key in &self.recent {
            if let Some(found) = all.iter().find(|e| recent_key_matches_entry(key, e)) {
                if !out.iter().any(|existing| {
                    existing.id.eq_ignore_ascii_case(&found.id)
                        && existing.target.eq_ignore_ascii_case(&found.target)
                }) {
                    out.push(found.clone());
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        if out.is_empty() {
            out = all.into_iter().take(limit).collect();
        }
        out
    }

    pub fn record_launch(&mut self, name: &str) {
        let matched = self
            .snapshot()
            .into_iter()
            .find(|e| recent_key_matches_entry(name, e));
        let stored_key = match matched.as_ref() {
            Some(entry) if entry.is_system && entry.id.starts_with("sys:") => entry.id.clone(),
            _ => name.to_string(),
        };
        if let Some(entry) = matched.as_ref() {
            self.recent.retain(|x| !recent_key_matches_entry(x, entry));
        } else {
            self.recent.retain(|x| !x.eq_ignore_ascii_case(&stored_key));
        }
        self.recent.insert(0, stored_key);
        self.recent.truncate(12);
        save_recent(&self.recent);
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<AppEntry> {
        let q = query.trim();
        if q.is_empty() {
            return self.recent_entries(limit);
        }
        let q = q.to_ascii_lowercase();
        let Ok(all) = self.entries.lock() else {
            return Vec::new();
        };
        let mut scored: Vec<(i32, &AppEntry)> = all
            .iter()
            .filter_map(|e| {
                let s = fuzzy_score_lower(&q, &e.name_lower)
                    .max(fuzzy_score_lower(&q, &e.subtitle_lower) - 18)
                    + if e.is_pinned { 8 } else { 0 };
                if s > 0 {
                    Some((s, e))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name_lower.cmp(&b.1.name_lower))
        });
        scored
            .into_iter()
            .take(limit)
            .map(|(_, e)| e.clone())
            .collect()
    }

    /// Drops every cached CPU icon and the extraction worker once no launcher popup uses them.
    /// Late worker results land in the detached cache, so they cannot refill this one.
    /// Returns whether anything was released.
    pub fn clear_icon_cache(&mut self) -> bool {
        let worker = self
            .icon_worker
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let is_empty = self
            .icon_cache
            .lock()
            .is_ok_and(|cache| cache.icons.is_empty() && cache.in_flight.is_empty());
        if worker.is_none() && is_empty {
            return false;
        }
        self.icon_cache = Arc::default();
        true
    }

    pub fn get_icon_async(&self, target: &str) -> Option<RawIcon> {
        let mut cache = self.icon_cache.try_lock().ok()?;
        if let Some(icon) = cache.icons.get(target) {
            return icon.clone();
        }
        if target.is_empty()
            || target.starts_with("ms-settings:")
            || target.starts_with("action:")
            || target.starts_with("https://")
        {
            cache.icons.insert(target.to_owned(), None);
            return None;
        }
        if cache.in_flight.contains(target) {
            return None;
        }
        let mut worker = self.icon_worker.try_lock().ok()?;
        if worker.is_none() {
            let (send, receive) = mpsc::channel::<String>();
            let wake_event = Arc::new(IconWakeEvent(
                unsafe { CreateEventW(None, false, false, PCWSTR::null()) }.ok()?,
            ));
            let shutdown = Arc::new(AtomicBool::new(false));
            let worker_event = Arc::clone(&wake_event);
            let worker_shutdown = Arc::clone(&shutdown);
            let icon_cache = Arc::clone(&self.icon_cache);
            let version = Arc::clone(&self.icons_version);
            let _thread = thread::Builder::new()
                .name("catalog-icons".to_owned())
                .spawn(move || {
                    let initialized =
                        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                    'worker: loop {
                        // Read shutdown before draining so the final pass sees all sends.
                        let stopping = worker_shutdown.load(Ordering::Acquire);
                        if !pump_icon_messages() {
                            break;
                        }
                        for target in receive.try_iter() {
                            let icon = initialized.then(|| extract_icon(&target, 48)).flatten();
                            finish_icon(&icon_cache, &version, target, icon);
                            if !pump_icon_messages() {
                                break 'worker;
                            }
                        }
                        if stopping {
                            break;
                        }
                        let result = unsafe {
                            MsgWaitForMultipleObjects(
                                Some(&[worker_event.0]),
                                false,
                                INFINITE,
                                QS_ALLINPUT,
                            )
                        };
                        if result == WAIT_FAILED {
                            eprintln!(
                                "Catalog icon worker wait failed: {}",
                                windows::core::Error::from_win32()
                            );
                            break;
                        }
                    }
                    if let Ok(mut cache) = icon_cache.lock() {
                        drop(receive);
                        cache.in_flight.clear();
                    }
                    if initialized {
                        unsafe { CoUninitialize() };
                    }
                })
                .ok()?;
            *worker = Some(IconWorker {
                queue: send,
                wake_event,
                shutdown,
                #[cfg(test)]
                thread: Some(_thread),
            });
        }
        let active_worker = worker.as_ref()?;
        if active_worker.queue.send(target.to_owned()).is_ok() {
            cache.in_flight.insert(target.to_owned());
            active_worker.wake_event.signal();
        } else {
            *worker = None;
        }
        None
    }
}

fn pump_icon_messages() -> bool {
    let mut message = MSG::default();
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

fn finish_icon(
    cache: &Mutex<IconCache>,
    version: &AtomicU64,
    target: String,
    icon: Option<RawIcon>,
) {
    if let Ok(mut cache) = cache.lock() {
        cache.in_flight.remove(&target);
        cache.icons.insert(target, icon);
    }
    // A redraw triggered by this version must be able to acquire the cache.
    version.store(next_catalog_version(), Ordering::Release);
}

fn pinned_subtitle_lower(localized: &str) -> String {
    let lower = localized.to_lowercase();
    if lower == "pinned app" {
        lower
    } else {
        format!("{lower} pinned app")
    }
}

const BUILTIN_SPECS: [(&str, &str, &str, &str, &str); 19] = [
    (
        "Windows Settings",
        "System settings",
        "catalog.builtin.windows_settings.name",
        "catalog.builtin.windows_settings.sub",
        "ms-settings:",
    ),
    (
        "Windows Update",
        "Check for Windows updates",
        "catalog.builtin.windows_update.name",
        "catalog.builtin.windows_update.sub",
        "ms-settings:windowsupdate",
    ),
    (
        "File Explorer",
        "Browse files and folders",
        "catalog.builtin.file_explorer.name",
        "catalog.builtin.file_explorer.sub",
        "explorer.exe",
    ),
    (
        "Task Manager",
        "Monitor processes and performance",
        "catalog.builtin.task_manager.name",
        "catalog.builtin.task_manager.sub",
        "taskmgr.exe",
    ),
    (
        "Calculator",
        "Standard & scientific calculator",
        "catalog.builtin.calculator.name",
        "catalog.builtin.calculator.sub",
        "calc.exe",
    ),
    (
        "Notepad",
        "Quick plain text editor",
        "catalog.builtin.notepad.name",
        "catalog.builtin.notepad.sub",
        "notepad.exe",
    ),
    (
        "Paint",
        "Drawing and image editor",
        "catalog.builtin.paint.name",
        "catalog.builtin.paint.sub",
        "mspaint.exe",
    ),
    (
        "Snipping Tool",
        "Screen capture utility",
        "catalog.builtin.snipping_tool.name",
        "catalog.builtin.snipping_tool.sub",
        "ms-screenclip:",
    ),
    (
        "Downloads",
        "Open Downloads folder",
        "catalog.builtin.downloads.name",
        "catalog.builtin.downloads.sub",
        "",
    ),
    (
        "Documents",
        "Open Documents folder",
        "catalog.builtin.documents.name",
        "catalog.builtin.documents.sub",
        "",
    ),
    (
        "Lock PC",
        "Lock Windows session",
        "catalog.builtin.lock_pc.name",
        "catalog.builtin.lock_pc.sub",
        "action:lock",
    ),
    (
        "Restart PC",
        "Reboot computer",
        "catalog.builtin.restart_pc.name",
        "catalog.builtin.restart_pc.sub",
        "action:restart",
    ),
    (
        "Shut Down",
        "Power off computer",
        "catalog.builtin.shutdown.name",
        "catalog.builtin.shutdown.sub",
        "action:shutdown",
    ),
    (
        "Color Picker",
        "Pick any screen color to Clipboard & Shelf (Ctrl+Alt+P)",
        "catalog.builtin.color_picker.name",
        "catalog.builtin.color_picker.sub",
        "action:color_picker",
    ),
    (
        "Snip to Shelf",
        "Capture screen region to Clipboard & Shelf (Ctrl+Alt+S)",
        "catalog.builtin.snip_to_shelf.name",
        "catalog.builtin.snip_to_shelf.sub",
        "action:region_snip",
    ),
    (
        "Do Not Disturb",
        "Silence Dynamic Island notification alerts",
        "catalog.builtin.dnd.name",
        "catalog.builtin.dnd.sub",
        "action:toggle_dnd",
    ),
    (
        "Text Extractor (OCR)",
        "Extract offline text from screen to Clipboard & Shelf (Ctrl+Alt+O)",
        "catalog.builtin.ocr.name",
        "catalog.builtin.ocr.sub",
        "action:text_extract",
    ),
    (
        "Keep Awake (Caffeine)",
        "Prevent display and system sleep (30m / 1h / \u{221e})",
        "catalog.builtin.keep_awake.name",
        "catalog.builtin.keep_awake.sub",
        "action:cycle_awake",
    ),
    (
        "Check for ChalzDock Updates",
        "Check and install the latest ChalzDock update",
        "catalog.builtin.check_updates.name",
        "catalog.builtin.check_updates.sub",
        "action:check_updates",
    ),
];

fn recent_key_matches_entry(saved: &str, entry: &AppEntry) -> bool {
    if entry.name.eq_ignore_ascii_case(saved)
        || (!entry.target.is_empty() && entry.target.eq_ignore_ascii_case(saved))
        || entry.id.eq_ignore_ascii_case(saved)
    {
        return true;
    }
    if let Some(en_id) = entry.id.strip_prefix("sys:") {
        if en_id.eq_ignore_ascii_case(saved) {
            return true;
        }
        if let Some(&(_, _, name_key, _, _)) = BUILTIN_SPECS
            .iter()
            .find(|(en_name, _, _, _, _)| en_name.eq_ignore_ascii_case(en_id))
        {
            return crate::i18n::tr_for(crate::i18n::Locale::En, name_key).eq_ignore_ascii_case(saved)
                || crate::i18n::tr_for(crate::i18n::Locale::ZhCn, name_key)
                    .eq_ignore_ascii_case(saved);
        }
    }
    false
}

fn builtin_entries() -> Vec<AppEntry> {
    builtin_entries_for_locale(crate::i18n::current_locale())
}

fn builtin_entries_for_locale(locale: crate::i18n::Locale) -> Vec<AppEntry> {
    let user_profile = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string());

    BUILTIN_SPECS
        .into_iter()
        .map(|(en_name, en_sub, name_key, sub_key, tgt)| {
            let target = if en_name == "Downloads" {
                format!("{}\\Downloads", user_profile)
            } else if en_name == "Documents" {
                format!("{}\\Documents", user_profile)
            } else {
                tgt.to_string()
            };
            let name = crate::i18n::tr_for(locale, name_key);
            let sub = crate::i18n::tr_for(locale, sub_key);
            let name_lower = name.to_lowercase();
            let sub_lower = sub.to_lowercase();
            // Keep English aliases searchable when localized to non-English so both English and localized queries match.
            let subtitle_lower = if name == en_name && sub == en_sub {
                sub_lower
            } else {
                format!(
                    "{sub_lower} {} {}",
                    en_name.to_ascii_lowercase(),
                    en_sub.to_ascii_lowercase()
                )
            };
            AppEntry {
                id: format!("sys:{}", en_name.to_ascii_lowercase()),
                name: name.to_string(),
                subtitle: sub.to_string(),
                target,
                is_pinned: false,
                is_system: true,
                name_lower,
                subtitle_lower,
                package_family: None,
            }
        })
        .collect()
}

fn is_noise_app_name(lower: &str) -> bool {
    lower.is_empty()
        || lower.contains("uninstall")
        || lower.contains("readme")
        || lower.contains("help")
        || lower.contains("manual")
        || lower.contains("license")
}

struct ComApartmentGuard(bool);

impl ComApartmentGuard {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn shell_item_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let name = item.GetDisplayName(kind).ok()?;
        let result = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        result
    }
}

fn is_packaged_aumid(aumid: &str) -> bool {
    let Some((family, app_id)) = aumid.split_once('!') else {
        return false;
    };
    family.contains('_')
        && !app_id.is_empty()
        && aumid
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._-!".contains(ch))
}

fn scan_installed_apps() -> Vec<AppEntry> {
    let mut out = scan_start_menu_shortcuts();
    let mut seen_names: HashSet<String> = out.iter().map(|e| e.name_lower.clone()).collect();
    let mut seen_targets: HashSet<String> =
        out.iter().map(|e| e.target.to_ascii_lowercase()).collect();

    for entry in scan_apps_folder() {
        let target_lower = entry.target.to_ascii_lowercase();
        if !seen_names.contains(&entry.name_lower) && !seen_targets.contains(&target_lower) {
            seen_names.insert(entry.name_lower.clone());
            seen_targets.insert(target_lower);
            out.push(entry);
        }
    }
    out
}

fn scan_apps_folder() -> Vec<AppEntry> {
    let _com = ComApartmentGuard::enter();
    let mut out = Vec::new();
    unsafe {
        let Ok(folder): windows::core::Result<IShellItem> =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, HANDLE::default())
        else {
            return out;
        };
        let Ok(items): windows::core::Result<IEnumShellItems> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return out;
        };
        loop {
            let mut slot = [None];
            let mut fetched = 0;
            if items.Next(&mut slot, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = slot[0].take() else {
                break;
            };
            let Some(aumid) = shell_item_name(&item, SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let aumid = aumid.trim();
            if aumid.is_empty()
                || aumid
                    .chars()
                    .any(|c| matches!(c, '&' | '|' | '^' | '%' | '<' | '>' | ';' | '"' | '\r' | '\n' | '\0'))
            {
                continue;
            }
            let Some(name) = shell_item_name(&item, SIGDN_NORMALDISPLAY) else {
                continue;
            };
            let name = name.trim().to_string();
            let lower = name.to_ascii_lowercase();
            if is_noise_app_name(&lower) {
                continue;
            }
            let subtitle = if is_packaged_aumid(aumid) {
                "Microsoft Store app"
            } else {
                "Application"
            };
            let target = format!("shell:AppsFolder\\{aumid}");
            let package_family = extract_package_family(&target);
            out.push(AppEntry {
                id: format!("apps:{}", aumid.to_ascii_lowercase()),
                name,
                subtitle: subtitle.to_string(),
                target,
                is_pinned: false,
                is_system: false,
                name_lower: lower,
                subtitle_lower: subtitle.to_ascii_lowercase(),
                package_family,
            });
        }
    }
    out
}

fn scan_start_menu_shortcuts() -> Vec<AppEntry> {
    let mut roots = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData") {
        roots.push(
            PathBuf::from(pd)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(ad) = std::env::var_os("APPDATA") {
        roots.push(
            PathBuf::from(ad)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let mut out = Vec::new();
    for root in roots {
        walk_links(&root, &mut out, 0);
    }
    out
}

fn walk_links(dir: &Path, out: &mut Vec<AppEntry>, depth: usize) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_links(&path, out, depth + 1);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            == Some(true)
        {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let lower = name.to_ascii_lowercase();
            if is_noise_app_name(&lower) {
                continue;
            }
            let target = path.to_string_lossy().to_string();
            let norm_target = canonical_target_key(&target);
            let package_family = extract_package_family(&target);
            out.push(AppEntry {
                id: format!("lnk:{norm_target}"),
                name,
                subtitle: tr("catalog.application").to_string(),
                target,
                is_pinned: false,
                is_system: false,
                name_lower: lower,
                subtitle_lower: "application".to_string(),
                package_family,
            });
        }
    }
}

fn recent_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OpenTaskbar")
        .join("recent_launches.json")
}

fn load_recent() -> Vec<String> {
    let Ok(raw) = fs::read_to_string(recent_path()) else {
        return Vec::new();
    };
    let clean = raw.trim_start_matches('\u{feff}');
    if let Ok(v) = serde_json::from_str::<Vec<String>>(clean) {
        return v;
    }
    if let Ok(f) = serde_json::from_str::<RecentFile>(clean) {
        return f.recent;
    }
    Vec::new()
}

fn save_recent(recent: &[String]) {
    let path = recent_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(json) = serde_json::to_string_pretty(recent) {
        let _ = fs::write(path, json);
    }
}

#[cfg(test)]
fn fuzzy_score(query: &str, candidate: &str) -> i32 {
    fuzzy_score_lower(
        &query.trim().to_ascii_lowercase(),
        &candidate.to_ascii_lowercase(),
    )
}

fn fuzzy_score_lower(q: &str, c: &str) -> i32 {
    if q.is_empty() || c.is_empty() {
        return 0;
    }
    if c == q {
        return 100;
    }
    if c.starts_with(q) {
        return 85;
    }
    for word in c.split(|ch: char| !ch.is_alphanumeric()) {
        if word.starts_with(q) {
            return 72;
        }
    }
    if c.contains(q) {
        return 54;
    }
    // Ordered subsequence check
    let mut qi = q.chars();
    let mut cur = qi.next();
    for ch in c.chars() {
        if Some(ch) == cur {
            cur = qi.next();
            if cur.is_none() {
                return 32;
            }
        }
    }
    0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitConversion {
    pub display: String,
    pub copy_value: String,
    pub subtitle: String,
}

#[derive(PartialEq, Eq)]
enum UnitDomain {
    Length,
    Mass,
    Temperature,
    Storage,
    Typography,
}

struct Unit {
    domain: UnitDomain,
    symbol: &'static str,
    scale: f64,
    // Reading in this unit at zero in the domain's base unit (e.g. 32 °F at 0 °C).
    zero: f64,
}

fn lookup_unit(name: &str) -> Option<Unit> {
    use UnitDomain::*;
    let (domain, symbol, scale, zero) = match name {
        "mm" => (Length, "mm", 0.001, 0.0),
        "cm" => (Length, "cm", 0.01, 0.0),
        "m" => (Length, "m", 1.0, 0.0),
        "km" => (Length, "km", 1000.0, 0.0),
        "in" | "inch" | "inches" => (Length, "in", 0.0254, 0.0),
        "ft" | "foot" | "feet" => (Length, "ft", 0.3048, 0.0),
        "yd" | "yard" | "yards" => (Length, "yd", 0.9144, 0.0),
        "mi" | "mile" | "miles" => (Length, "mi", 1609.344, 0.0),
        "mg" => (Mass, "mg", 0.001, 0.0),
        "g" => (Mass, "g", 1.0, 0.0),
        "kg" => (Mass, "kg", 1000.0, 0.0),
        "oz" => (Mass, "oz", 28.349_523_125, 0.0),
        "lb" | "lbs" => (Mass, "lb", 453.592_37, 0.0),
        "c" | "celsius" => (Temperature, "°C", 1.0, 0.0),
        "f" | "fahrenheit" => (Temperature, "°F", 5.0 / 9.0, 32.0),
        "k" | "kelvin" => (Temperature, "K", 1.0, 273.15),
        "b" | "bytes" => (Storage, "B", 1.0, 0.0),
        "kb" => (Storage, "kB", 1e3, 0.0),
        "mb" => (Storage, "MB", 1e6, 0.0),
        "gb" => (Storage, "GB", 1e9, 0.0),
        "tb" => (Storage, "TB", 1e12, 0.0),
        "kib" => (Storage, "KiB", 1024.0, 0.0),
        "mib" => (Storage, "MiB", 1_048_576.0, 0.0),
        "gib" => (Storage, "GiB", 1_073_741_824.0, 0.0),
        "tib" => (Storage, "TiB", 1_099_511_627_776.0, 0.0),
        "px" => (Typography, "px", 1.0, 0.0),
        "rem" => (Typography, "rem", 16.0, 0.0),
        "em" => (Typography, "em", 16.0, 0.0),
        "pt" => (Typography, "pt", 4.0 / 3.0, 0.0),
        _ => return None,
    };
    Some(Unit {
        domain,
        symbol,
        scale,
        zero,
    })
}

/// Scientific notation for values that fixed decimals would round to zero, e.g. `5e-7`.
fn format_tiny(value: f64) -> Option<String> {
    let formatted = format!("{value:.4e}");
    let (mantissa, exponent) = formatted.split_once('e')?;
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    Some(format!("{mantissa}e{exponent}"))
}

pub fn evaluate_unit_conversion(query: &str) -> Option<UnitConversion> {
    let query = query.trim();
    let lower = query.to_ascii_lowercase();
    // Read word separators from the right so "12 in in ft" keeps the source inch.
    let (source, target) =
        if let Some(pair) = lower.split_once("->").or_else(|| lower.split_once('=')) {
            pair
        } else {
            let (head, target) = lower.rsplit_once(char::is_whitespace)?;
            let (source, separator) = head.trim_end().rsplit_once(char::is_whitespace)?;
            if !matches!(separator, "to" | "in") {
                return None;
            }
            (source, target)
        };
    let source = source.trim_end();
    let number = source.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let from = lookup_unit(&source[number.len()..])?;
    let to = lookup_unit(target.trim())?;
    let value = number.trim_end().parse::<f64>().ok()?;
    if from.domain != to.domain || !value.is_finite() {
        return None;
    }
    let converted = (value - from.zero) * (from.scale / to.scale) + to.zero;
    if !converted.is_finite() {
        return None;
    }
    let result = if converted == 0.0 {
        "0".to_owned()
    } else if converted.abs() < 0.0001 {
        format_tiny(converted)?
    } else {
        format!("{converted:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Some(UnitConversion {
        display: format!("{result} {}", to.symbol),
        copy_value: result,
        subtitle: tr_fmt("spotlight.calc_subtitle", &[("query", query)]),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotlightCommandKind {
    Sleep,
    Lock,
    Restart,
    Shutdown,
    EmptyRecycleBin,
    OpenSettings,
    OpenControlCenter,
    OpenSystemMonitor,
    ToggleKeepAwake,
    ToggleDnd,
    StartColorPicker,
    StartRegionSnip,
    StartTextExtract,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpotlightCommandMatch {
    pub kind: SpotlightCommandKind,
    pub title: String,
    pub subtitle: String,
}

pub fn match_spotlight_commands(query: &str) -> Vec<SpotlightCommandMatch> {
    use SpotlightCommandKind::*;
    let query = query.trim();
    if query.chars().nth(1).is_none() {
        return Vec::new();
    }
    let query = query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let commands: &[(SpotlightCommandKind, &str, &str, &[&str])] = &[
        (
            Sleep,
            tr("catalog.cmd.sleep.title"),
            tr("catalog.cmd.sleep.sub"),
            &["sleep", "睡眠"],
        ),
        (
            Lock,
            tr("catalog.cmd.lock.title"),
            tr("catalog.cmd.lock.sub"),
            &["lock", "lock pc", "锁定", "锁屏"],
        ),
        (
            Restart,
            tr("catalog.cmd.restart.title"),
            tr("catalog.cmd.restart.sub"),
            &["restart", "reboot", "重启"],
        ),
        (
            Shutdown,
            tr("catalog.cmd.shutdown.title"),
            tr("catalog.cmd.shutdown.sub"),
            &["shutdown", "shut down", "power off", "关机"],
        ),
        (
            EmptyRecycleBin,
            tr("catalog.cmd.empty_bin.title"),
            tr("catalog.cmd.empty_bin.sub"),
            &["empty bin", "empty recycle bin", "empty trash", "清空回收站"],
        ),
        (
            OpenSettings,
            tr("catalog.cmd.settings.title"),
            tr("catalog.cmd.settings.sub"),
            &["settings", "设置"],
        ),
        (
            OpenControlCenter,
            tr("catalog.cmd.control_center.title"),
            tr("catalog.cmd.control_center.sub"),
            &["control center", "控制中心"],
        ),
        (
            OpenSystemMonitor,
            tr("catalog.cmd.system_monitor.title"),
            tr("catalog.cmd.system_monitor.sub"),
            &["system monitor", "系统监控"],
        ),
        (
            ToggleKeepAwake,
            tr("catalog.cmd.keep_awake.title"),
            tr("catalog.cmd.keep_awake.sub"),
            &["keep awake", "caffeine", "保持唤醒"],
        ),
        (
            ToggleDnd,
            tr("catalog.cmd.dnd.title"),
            tr("catalog.cmd.dnd.sub"),
            &["dnd", "do not disturb", "focus", "勿扰", "专注"],
        ),
        (
            StartColorPicker,
            tr("catalog.cmd.color_picker.title"),
            tr("catalog.cmd.color_picker.sub"),
            &["color picker", "取色器", "取色"],
        ),
        (
            StartRegionSnip,
            tr("catalog.cmd.region_snip.title"),
            tr("catalog.cmd.region_snip.sub"),
            &["snip", "screenshot", "截图"],
        ),
        (
            StartTextExtract,
            tr("catalog.cmd.text_extract.title"),
            tr("catalog.cmd.text_extract.sub"),
            &["ocr", "extract text", "文字识别"],
        ),
    ];
    commands
        .iter()
        .filter(|(kind, _, _, aliases)| match kind {
            Sleep | Lock | Restart | Shutdown | EmptyRecycleBin => {
                aliases.contains(&query.as_str())
            }
            OpenSettings | OpenControlCenter | OpenSystemMonitor | ToggleKeepAwake | ToggleDnd
            | StartColorPicker | StartRegionSnip | StartTextExtract => {
                aliases.iter().any(|alias| alias.contains(&query))
            }
        })
        .map(|&(kind, title, subtitle, _)| SpotlightCommandMatch {
            kind,
            title: title.to_owned(),
            subtitle: subtitle.to_owned(),
        })
        .collect()
}

/// Safe pure-Rust arithmetic evaluator for Spotlight (`+ - * / % ( )` and decimals).
/// Returns `Some(formatted_result)` only when the input actually contains an operator.
pub fn evaluate_math(expr: &str) -> Option<String> {
    let s = expr.trim();
    if s.len() < 3 || s.len() > 80 {
        return None;
    }
    let has_op = s
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | 'x' | 'X'));
    let has_digit = s.chars().any(|c| c.is_ascii_digit());
    if !has_op || !has_digit {
        return None;
    }
    // Reject anything outside math characters
    if !s.chars().all(|c| {
        c.is_ascii_digit()
            || matches!(
                c,
                '+' | '-' | '*' | '/' | '%' | '(' | ')' | '.' | ' ' | 'x' | 'X'
            )
    }) {
        return None;
    }
    let normalized = s.replace(['x', 'X'], "*");
    let mut parser = MathParser {
        bytes: normalized.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() || !val.is_finite() {
        return None;
    }
    if (val - val.round()).abs() < 1e-9 && val.abs() < 1e15 {
        Some(format!("{}", val.round() as i64))
    } else if val.abs() < 0.0001 {
        format_tiny(val)
    } else {
        let s = format!("{:.6}", val);
        Some(s.trim_end_matches('0').trim_end_matches('.').to_string())
    }
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut left = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    left += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    left -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    left *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let r = self.parse_unary()?;
                    if r.abs() < 1e-15 {
                        return None;
                    }
                    left /= r;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let r = self.parse_unary()?;
                    if r.abs() < 1e-15 {
                        return None;
                    }
                    left %= r;
                }
                _ => break,
            }
        }
        Some(left)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let val = self.parse_expr()?;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        self.skip_ws();
        let start = self.pos;
        let mut dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !dot {
                dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()?
            .parse::<f64>()
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn assert_conversions(cases: &[(&str, &str)]) {
        for &(query, expected) in cases {
            let result = evaluate_unit_conversion(query).unwrap_or_else(|| panic!("{query}"));
            assert_eq!(result.display, expected, "{query}");
            assert_eq!(
                result.copy_value,
                expected.split_once(' ').unwrap().0,
                "{query}"
            );
            assert!(result.subtitle.contains(query.trim()));
        }
    }

    #[test]
    fn conversion_length_supports_aliases_and_unambiguous_inches() {
        assert_conversions(&[
            ("10km to mi", "6.2137 mi"),
            ("  1 MILE   IN   yards  ", "1760 yd"),
            ("3 feet -> inches", "36 in"),
            ("12 in in ft", "1 ft"),
            ("1inch=mm", "25.4 mm"),
            ("1 foot to cm", "30.48 cm"),
            ("1 yard to m", "0.9144 m"),
            ("1760 yd to miles", "1 mi"),
            ("-.00001m to km", "-1e-8 km"),
        ]);
    }

    #[test]
    fn conversion_mass_rounds_to_four_decimals_and_trims_zeroes() {
        assert_conversions(&[
            ("1kg to lbs", "2.2046 lb"),
            ("1 lb = g", "453.5924 g"),
            ("16oz->lb", "1 lb"),
            ("500mg in g", "0.5 g"),
            (".5 lbs to oz", "8 oz"),
        ]);
    }

    #[test]
    fn conversion_temperature_applies_offsets_in_both_directions() {
        assert_conversions(&[
            ("32 c in f", "89.6 °F"),
            ("-40 f to c", "-40 °C"),
            ("32 Fahrenheit to Kelvin", "273.15 K"),
            ("-273.15 Celsius = k", "0 K"),
            ("0K -> fahrenheit", "-459.67 °F"),
            ("273.15K to celsius", "0 °C"),
        ]);
    }

    #[test]
    fn conversion_storage_distinguishes_decimal_and_binary_prefixes() {
        assert_conversions(&[
            ("2048 mb to gb", "2.048 GB"),
            ("1TB to GB", "1000 GB"),
            ("1 TiB to GiB", "1024 GiB"),
            ("1 GiB to MB", "1073.7418 MB"),
            ("1 gb in mib", "953.6743 MiB"),
            ("1kib to bytes", "1024 B"),
            ("1000b to KB", "1 kB"),
        ]);
    }

    #[test]
    fn conversion_preserves_small_nonzero_display_and_copy_values() {
        assert_conversions(&[
            ("1 B to GB", "1e-9 GB"),
            ("1 B to TB", "1e-12 TB"),
            ("1 B to GiB", "9.3132e-10 GiB"),
            ("-1 B to GB", "-1e-9 GB"),
            ("0.0001 m to m", "0.0001 m"),
            ("-0 m to m", "0 m"),
        ]);
    }

    #[test]
    fn conversion_typography_uses_sixteen_pixel_em_and_rem() {
        assert_conversions(&[
            ("24 px to rem", "1.5 rem"),
            ("1em to pt", "12 pt"),
            ("12 pt in px", "16 px"),
            ("1rem=em", "1 em"),
        ]);
    }

    #[test]
    fn conversion_rejects_invalid_queries_and_nonfinite_results() {
        for query in [
            "",
            "to",
            "km to mi",
            "10 km",
            "10 km to kg",
            "1 px to mm",
            "1 gb to g",
            "1 c in cm",
            "10 km as mi",
            "1 ft to unknown",
            "1 in to in extra",
            "1..2m to cm",
            "1m=cm=mm",
            "1 km to 🐈",
            "NaN m to km",
            "-inf g to kg",
            "1e999 m to km",
            "1e308 tb to b",
        ] {
            assert_eq!(evaluate_unit_conversion(query), None, "{query}");
        }
    }

    #[test]
    fn spotlight_commands_match_each_alias_once() {
        use SpotlightCommandKind::*;
        for (query, kind) in [
            ("sleep", Sleep),
            ("lock", Lock),
            ("lock pc", Lock),
            ("restart", Restart),
            ("reboot", Restart),
            ("shutdown", Shutdown),
            ("shut down", Shutdown),
            ("power off", Shutdown),
            ("empty bin", EmptyRecycleBin),
            ("empty recycle bin", EmptyRecycleBin),
            ("empty trash", EmptyRecycleBin),
            ("  EMPTY  Recycle\tBIN  ", EmptyRecycleBin),
            ("settings", OpenSettings),
            ("control center", OpenControlCenter),
            ("system monitor", OpenSystemMonitor),
            ("keep awake", ToggleKeepAwake),
            ("caffeine", ToggleKeepAwake),
            ("dnd", ToggleDnd),
            ("do not disturb", ToggleDnd),
            ("focus", ToggleDnd),
            ("color picker", StartColorPicker),
            ("snip", StartRegionSnip),
            ("screenshot", StartRegionSnip),
            ("ocr", StartTextExtract),
            ("extract text", StartTextExtract),
        ] {
            let results = match_spotlight_commands(query);
            assert_eq!(results.len(), 1, "{query}");
            assert_eq!(results[0].kind, kind, "{query}");
            assert!(!results[0].title.is_empty() && !results[0].subtitle.is_empty());
        }
    }

    #[test]
    fn power_and_recycle_commands_reject_partial_aliases_and_extra_words() {
        use SpotlightCommandKind::*;
        for query in [
            "re",
            "em",
            "sh",
            "sl",
            "lo",
            "  REB  ",
            "recy",
            "bin",
            "empty recycle",
            "shut",
            "power",
            "sleep now",
            "restart later",
            "empty trash now",
        ] {
            assert!(
                !match_spotlight_commands(query).iter().any(|row| matches!(
                    row.kind,
                    Sleep | Lock | Restart | Shutdown | EmptyRecycleBin
                )),
                "{query}"
            );
        }
    }

    #[test]
    fn spotlight_commands_match_prefixes_and_words_without_one_letter_noise() {
        use SpotlightCommandKind::*;
        for (query, kind) in [
            ("  SET  ", OpenSettings),
            ("  SYSTEM   mo", OpenSystemMonitor),
            ("pick", StartColorPicker),
            ("awake", ToggleKeepAwake),
            ("ffei", ToggleKeepAwake),
            ("do", ToggleDnd),
            ("disturb", ToggleDnd),
        ] {
            let results = match_spotlight_commands(query);
            assert_eq!(results.len(), 1, "{query}");
            assert_eq!(results[0].kind, kind);
        }
        let shared = match_spotlight_commands("co");
        assert_eq!(shared.len(), 2);
        assert!(shared.iter().any(|row| row.kind == OpenControlCenter));
        assert!(shared.iter().any(|row| row.kind == StartColorPicker));
        for query in [
            "",
            " ",
            " s ",
            "é",
            "ocra",
            "boot",
            "reboot later",
            "kill app",
        ] {
            assert!(match_spotlight_commands(query).is_empty(), "{query}");
        }
    }

    #[test]
    fn entries_version_advances_after_scan_even_when_empty() {
        let catalog = AppCatalog::default();
        let initial = catalog.entries_version();

        catalog.spawn_scan(builtin_entries).join().unwrap();
        let scanned = catalog.entries_version();
        assert!(scanned > initial);
        assert!(!catalog.snapshot().is_empty());
        catalog.spawn_scan(Vec::new).join().unwrap();
        assert!(catalog.entries_version() > scanned);
    }

    #[test]
    fn icons_version_advances_for_positive_and_negative_completions() {
        let catalog = AppCatalog::default();
        let mut previous = catalog.icons_version();

        let icon = RawIcon {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        for (target, icon) in [("example.exe", Some(icon)), ("missing.exe", None)] {
            catalog
                .icon_cache
                .lock()
                .unwrap()
                .in_flight
                .insert(target.to_owned());
            finish_icon(
                &catalog.icon_cache,
                &catalog.icons_version,
                target.to_owned(),
                icon,
            );
            let updated = catalog.icons_version();
            assert!(updated > previous);
            previous = updated;
        }

        assert!(catalog.icon_cache.lock().unwrap().in_flight.is_empty());
        assert_eq!(catalog.get_icon_async("example.exe").unwrap().width, 1);
        assert!(catalog.get_icon_async("missing.exe").is_none());
        assert!(catalog.icon_worker.lock().unwrap().is_none());
    }

    #[test]
    fn skips_targets_without_spawning_an_icon_worker() {
        let catalog = AppCatalog::default();
        let initial = catalog.icons_version();
        for target in ["ms-settings:wifi", "https://example.org", "action:lock", ""] {
            assert!(catalog.get_icon_async(target).is_none());
            assert!(matches!(
                catalog.icon_cache.lock().unwrap().icons.get(target),
                Some(None)
            ));
        }
        assert!(catalog.icon_worker.lock().unwrap().is_none());
        assert_eq!(catalog.icons_version(), initial);
    }

    #[test]
    fn icon_worker_processes_new_requests_and_exits_when_catalog_drops() {
        fn wait_until(mut ready: impl FnMut() -> bool, failure: &str) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready() {
                assert!(Instant::now() < deadline, "{failure}");
                thread::sleep(Duration::from_millis(1));
            }
        }

        let catalog = AppCatalog::default();
        let cache = Arc::clone(&catalog.icon_cache);
        for target in ["chalzdock-test-first.exe", "chalzdock-test-second.exe"] {
            let version = catalog.icons_version();
            catalog.get_icon_async(target);
            wait_until(
                || catalog.icons_version() > version,
                "icon worker did not process the queued target",
            );
            assert!(cache.lock().unwrap().icons.contains_key(target));
        }
        let worker_thread = catalog
            .icon_worker
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .thread
            .take()
            .unwrap();
        assert!(!worker_thread.is_finished());

        let last_target = "chalzdock-test-final.exe";
        catalog.get_icon_async(last_target);
        drop(catalog);
        wait_until(
            || worker_thread.is_finished(),
            "icon worker did not exit after catalog drop",
        );
        worker_thread.join().unwrap();
        assert!(cache.lock().unwrap().icons.contains_key(last_target));
    }

    #[test]
    fn clear_icon_cache_releases_icons_and_ignores_late_results() {
        let mut catalog = AppCatalog::default();
        assert!(!catalog.clear_icon_cache(), "an unused cache has nothing to release");

        let icon = RawIcon {
            width: 1,
            height: 1,
            bgra: vec![0; 4],
        };
        finish_icon(
            &catalog.icon_cache,
            &catalog.icons_version,
            "kept.exe".into(),
            Some(icon),
        );
        assert!(catalog.get_icon_async("kept.exe").is_some());
        assert!(catalog.get_icon_async("chalzdock-test-pending.exe").is_none());
        assert!(catalog.icon_worker.lock().unwrap().is_some());

        let detached = Arc::clone(&catalog.icon_cache);
        assert!(catalog.clear_icon_cache());
        assert!(catalog.icon_worker.lock().unwrap().is_none());
        finish_icon(&detached, &catalog.icons_version, "late.exe".into(), None);
        {
            let cache = catalog.icon_cache.lock().unwrap();
            assert!(cache.icons.is_empty() && cache.in_flight.is_empty());
        }
        assert!(!catalog.clear_icon_cache());

        // The next open extracts again through a fresh worker.
        assert!(catalog.get_icon_async("chalzdock-test-pending.exe").is_none());
        assert!(catalog.icon_worker.lock().unwrap().is_some());
    }

    #[test]
    fn replacement_versions_are_newer_and_late_updates_do_not_collide() {
        let old = AppCatalog::default();
        old.spawn_scan(Vec::new).join().unwrap();
        finish_icon(&old.icon_cache, &old.icons_version, "old.exe".into(), None);

        let replacement = AppCatalog::default();
        assert!(replacement.entries_version() > old.entries_version());
        assert!(replacement.icons_version() > old.icons_version());
        finish_icon(&old.icon_cache, &old.icons_version, "late.exe".into(), None);
        finish_icon(
            &replacement.icon_cache,
            &replacement.icons_version,
            "new.exe".into(),
            None,
        );
        assert!(replacement.icons_version() > old.icons_version());
    }

    #[test]
    fn precomputed_search_preserves_scores_and_order() {
        let catalog = AppCatalog::default();
        let mut entries = builtin_entries();
        entries[0].is_pinned = true;
        *catalog.entries.lock().unwrap() = entries.clone();
        for query in ["  S  ", "Sys", " CALC ", "pro perf", "eXpl", "xyz"] {
            let mut expected: Vec<_> = entries
                .iter()
                .filter_map(|entry| {
                    let score = fuzzy_score(query, &entry.name)
                        .max(fuzzy_score(query, &entry.subtitle) - 18)
                        + if entry.is_pinned { 8 } else { 0 };
                    (score > 0).then_some((score, entry.name.to_ascii_lowercase(), &entry.id))
                })
                .collect();
            expected.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let actual = catalog.search(query, 4);
            assert_eq!(
                actual.iter().map(|entry| &entry.id).collect::<Vec<_>>(),
                expected
                    .into_iter()
                    .take(4)
                    .map(|(_, _, id)| id)
                    .collect::<Vec<_>>(),
            );
        }
    }

    #[test]
    fn evaluates_spotlight_math_safely() {
        assert_eq!(evaluate_math("2 + 2"), Some("4".into()));
        assert_eq!(evaluate_math("(1366 * 2) + 48 / 4"), Some("2744".into()));
        assert_eq!(evaluate_math("10 / 4"), Some("2.5".into()));
        assert_eq!(evaluate_math("5 / 10000000"), Some("5e-7".into()));
        assert_eq!(evaluate_math("0 - 1 / 3000000"), Some("-3.3333e-7".into()));
        assert_eq!(evaluate_math("0.1 + 0.2 - 0.3"), Some("0".into()));
        assert_eq!(evaluate_math("10 / 0"), None);
        assert_eq!(evaluate_math("spotify"), None);
    }

    #[test]
    fn fuzzy_matcher_ranks_prefix_above_subsequence() {
        assert!(fuzzy_score("spo", "Spotify") > fuzzy_score("sft", "Spotify"));
        assert_eq!(fuzzy_score("discord", "Discord"), 100);
        assert_eq!(fuzzy_score("xyz", "Spotify"), 0);
    }

    #[test]
    fn searching_update_finds_windows_update_entry() {
        let catalog = AppCatalog::default();
        *catalog.entries.lock().unwrap() = builtin_entries();
        let results = catalog.search("update", 8);
        assert!(
            results
                .iter()
                .any(|entry| entry.name == "Windows Update" && entry.target == "ms-settings:windowsupdate"),
            "expected Windows Update in search results for 'update', got: {:?}",
            results.iter().map(|e| (&e.name, &e.target)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn apps_folder_scan_finds_store_apps_and_extracts_icon() {
        let _com = ComApartmentGuard::enter();
        let apps = scan_apps_folder();
        assert!(!apps.is_empty(), "FOLDERID_AppsFolder should enumerate apps");
        for entry in &apps {
            assert!(entry.target.starts_with("shell:AppsFolder\\"));
            assert!(entry.target.len() > "shell:AppsFolder\\".len());
            assert!(
                !entry
                    .target
                    .chars()
                    .any(|c| matches!(c, '&' | '|' | '^' | '%' | '<' | '>' | ';' | '"' | '\r' | '\n')),
                "unsafe cmd metacharacter in target: {}",
                entry.target
            );
        }
        if let Some(store) = apps
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case("Microsoft Store"))
        {
            let icon = extract_icon(&store.target, 48).expect("Microsoft Store icon should extract");
            assert!(icon.width > 0 && icon.height > 0);
            assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
        }
    }

    #[test]
    fn store_search_ranks_microsoft_store_above_subsequence_matches() {
        let catalog = AppCatalog::default();
        let entries = vec![
            AppEntry {
                id: "lnk:steps recorder".into(),
                name: "Steps Recorder".into(),
                subtitle: "Application".into(),
                target: "psr.exe".into(),
                is_pinned: false,
                is_system: false,
                name_lower: "steps recorder".into(),
                subtitle_lower: "application".into(),
                package_family: None,
            },
            AppEntry {
                id: "lnk:install additional".into(),
                name: "Install Additional...".into(),
                subtitle: "Application".into(),
                target: "setup.exe".into(),
                is_pinned: false,
                is_system: false,
                name_lower: "install additional...".into(),
                subtitle_lower: "application".into(),
                package_family: None,
            },
            AppEntry {
                id: "apps:yappity".into(),
                name: "Yappity".into(),
                subtitle: "Microsoft Store app".into(),
                target: "shell:AppsFolder\\Yappity_example!App".into(),
                is_pinned: false,
                is_system: false,
                name_lower: "yappity".into(),
                subtitle_lower: "microsoft store app".into(),
                package_family: Some("yappity_example".into()),
            },
            AppEntry {
                id: "apps:microsoft.windowsstore".into(),
                name: "Microsoft Store".into(),
                subtitle: "Microsoft Store app".into(),
                target: "shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App".into(),
                is_pinned: false,
                is_system: false,
                name_lower: "microsoft store".into(),
                subtitle_lower: "microsoft store app".into(),
                package_family: Some("microsoft.windowsstore_8wekyb3d8bbwe".into()),
            },
        ];
        *catalog.entries.lock().unwrap() = entries;

        let results = catalog.search("store", 6);
        assert!(!results.is_empty());
        assert_eq!(results[0].name, "Microsoft Store");
    }

    #[test]
    fn searching_focus_and_tools_entries_finds_exact_targets() {
        let catalog = AppCatalog::default();
        *catalog.entries.lock().unwrap() = builtin_entries();

        for (query, expected_name, expected_target) in [
            ("color", "Color Picker", "action:color_picker"),
            ("snip", "Snip to Shelf", "action:region_snip"),
            ("disturb", "Do Not Disturb", "action:toggle_dnd"),
            ("ocr", "Text Extractor (OCR)", "action:text_extract"),
            ("text extractor", "Text Extractor (OCR)", "action:text_extract"),
            ("awake", "Keep Awake (Caffeine)", "action:cycle_awake"),
            ("caffeine", "Keep Awake (Caffeine)", "action:cycle_awake"),
            (
                "chalzdock update",
                "Check for ChalzDock Updates",
                "action:check_updates",
            ),
            (
                "check for chalzdock updates",
                "Check for ChalzDock Updates",
                "action:check_updates",
            ),
        ] {
            let results = catalog.search(query, 8);
            assert!(
                results
                    .iter()
                    .any(|entry| entry.name == expected_name && entry.target == expected_target),
                "expected {expected_name} ({expected_target}) for query '{query}', got: {:?}",
                results.iter().map(|e| (&e.name, &e.target)).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn distinct_same_name_shortcuts_persist_independent_start_pin_state_across_reload_reset_and_rescan() {
        let make_dock_item = |id: &str, name: &str, target: &str| DockAppItem {
            id: id.into(),
            name: name.into(),
            launch_target: target.into(),
            exe_path: target.into(),
            package_family: None,
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };

        let term_a = make_dock_item("pin:term_a", "Terminal", r"C:\ToolsA\Terminal.exe");
        let term_b = make_dock_item("pin:term_b", "Terminal", r"C:\ToolsB\Terminal.exe");
        let dock_pinned = vec![term_a.clone(), term_b.clone()];

        // Both distinct same-name apps start pinned independently without conflation
        let cat = AppCatalog::build_initial(&dock_pinned, &[], &[]);
        assert!(cat.is_start_pinned(&term_a));
        assert!(cat.is_start_pinned(&term_b));

        // Unpin only Terminal A; Terminal B must remain pinned
        cat.set_start_pinned(&term_a, false);
        assert!(!cat.is_start_pinned(&term_a));
        assert!(cat.is_start_pinned(&term_b));

        // Reload with persisted target-scoped unpin key keeps A unpinned and B pinned
        let key_a = stable_start_pin_key(&term_a.id, &term_a.launch_target, &term_a.name);
        let reloaded = AppCatalog::build_initial(&dock_pinned, &[], std::slice::from_ref(&key_a));
        assert!(!reloaded.is_start_pinned(&term_a));
        assert!(reloaded.is_start_pinned(&term_b));

        // Background rescan returning both same-name shortcuts preserves both entries & pin states
        let handle = reloaded.spawn_scan(move || {
            vec![
                AppEntry {
                    id: r"lnk:c:\toolsa\terminal.exe".into(),
                    name: "Terminal".into(),
                    subtitle: "Application".into(),
                    target: r"C:\ToolsA\Terminal.exe".into(),
                    is_pinned: false,
                    is_system: false,
                    name_lower: "terminal".into(),
                    subtitle_lower: "application".into(),
                    package_family: None,
                },
                AppEntry {
                    id: r"lnk:c:\toolsb\terminal.exe".into(),
                    name: "Terminal".into(),
                    subtitle: "Application".into(),
                    target: r"C:\ToolsB\Terminal.exe".into(),
                    is_pinned: false,
                    is_system: false,
                    name_lower: "terminal".into(),
                    subtitle_lower: "application".into(),
                    package_family: None,
                },
            ]
        });
        handle.join().unwrap();
        assert!(!reloaded.is_start_pinned(&term_a));
        assert!(reloaded.is_start_pinned(&term_b));
        let terminals: Vec<_> = reloaded
            .snapshot()
            .into_iter()
            .filter(|e| e.name == "Terminal")
            .collect();
        assert_eq!(terminals.len(), 2, "both distinct same-name shortcuts must coexist");

        // Ambiguous legacy bare name ("terminal") does not conflate two distinct same-name apps
        let legacy_ambiguous = AppCatalog::build_initial(&dock_pinned, &[], &["terminal".into()]);
        assert!(legacy_ambiguous.is_start_pinned(&term_a));
        assert!(legacy_ambiguous.is_start_pinned(&term_b));

        // Unambiguous legacy bare name still works for a single unique app
        let single_dock = vec![term_a.clone()];
        let legacy_unique = AppCatalog::build_initial(&single_dock, &[], &["terminal".into()]);
        assert!(!legacy_unique.is_start_pinned(&term_a));

        // Reset clears custom overrides and restores both default Dock-pinned Start entries
        let reset = AppCatalog::build_initial(&dock_pinned, &[], &[]);
        assert!(reset.is_start_pinned(&term_a));
        assert!(reset.is_start_pinned(&term_b));
    }

    #[test]
    fn recent_entries_preserve_builtins_across_en_and_zh_cn_switches() {
        let zh_calc = crate::i18n::tr_for(
            crate::i18n::Locale::ZhCn,
            "catalog.builtin.calculator.name",
        )
        .to_string();
        let zh_settings = crate::i18n::tr_for(
            crate::i18n::Locale::ZhCn,
            "catalog.builtin.windows_settings.name",
        )
        .to_string();

        // Simulate switching from English to zh-CN with legacy English name, stable sys: id, and target
        let mut zh_catalog = AppCatalog::default();
        *zh_catalog.entries.lock().unwrap() =
            builtin_entries_for_locale(crate::i18n::Locale::ZhCn);
        zh_catalog.recent = vec![
            "Windows Settings".into(),
            "sys:calculator".into(),
            "notepad.exe".into(),
        ];
        let zh_recents = zh_catalog.recent_entries(6);
        let zh_ids: Vec<&str> = zh_recents.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(zh_ids, vec!["sys:windows settings", "sys:calculator", "sys:notepad"]);
        assert_eq!(zh_recents[0].name, zh_settings);
        assert_eq!(zh_recents[1].name, zh_calc);

        // Simulate switching from zh-CN back to English with Chinese names + deduplication
        let mut en_catalog = AppCatalog::default();
        *en_catalog.entries.lock().unwrap() =
            builtin_entries_for_locale(crate::i18n::Locale::En);
        en_catalog.recent = vec![zh_calc, "Calculator".into(), zh_settings];
        let en_recents = en_catalog.recent_entries(6);
        let en_ids: Vec<&str> = en_recents.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(en_ids, vec!["sys:calculator", "sys:windows settings"]);
        assert_eq!(en_recents[0].name, "Calculator");
        assert_eq!(en_recents[1].name, "Windows Settings");
    }

    #[test]
    fn store_pin_deduplicates_against_apps_folder_scan_without_collapsing_multi_app_packages() {
        let spotify_family = "spotifyab.spotifymusic_zpdnekdrzrea0";
        let spotify_aumid_target =
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string();

        // Legacy Dock pin using a TaskBar .lnk with package_family + another using WindowsApps exe
        let pinned_lnk = DockAppItem {
            id: "pin:spotify".into(),
            name: "Spotify".into(),
            launch_target: r"C:\Users\Example\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Spotify.lnk".into(),
            exe_path: String::new(),
            package_family: Some(spotify_family.into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let pinned_xbox_home = DockAppItem {
            id: "pin:xbox_home".into(),
            name: "Xbox Home".into(),
            launch_target: r"shell:AppsFolder\Microsoft.Xbox_example!Home".into(),
            exe_path: String::new(),
            package_family: Some("microsoft.xbox_example".into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };

        let cat = AppCatalog::build_initial(&[pinned_lnk.clone(), pinned_xbox_home], &[], &[]);
        let spotify_target_for_scan = spotify_aumid_target.clone();
        let handle = cat.spawn_scan(move || {
            vec![
                AppEntry {
                    id: "apps:spotifyab.spotifymusic_zpdnekdrzrea0!spotify".into(),
                    name: "Spotify".into(),
                    subtitle: "Microsoft Store app".into(),
                    target: spotify_target_for_scan,
                    is_pinned: false,
                    is_system: false,
                    name_lower: "spotify".into(),
                    subtitle_lower: "microsoft store app".into(),
                    package_family: Some(spotify_family.into()),
                },
                AppEntry {
                    id: "apps:microsoft.xbox_example!companion".into(),
                    name: "Xbox Companion".into(),
                    subtitle: "Microsoft Store app".into(),
                    target: r"shell:AppsFolder\Microsoft.Xbox_example!Companion".into(),
                    is_pinned: false,
                    is_system: false,
                    name_lower: "xbox companion".into(),
                    subtitle_lower: "microsoft store app".into(),
                    package_family: Some("microsoft.xbox_example".into()),
                },
            ]
        });
        handle.join().unwrap();

        let spotify_entries: Vec<_> = cat
            .snapshot()
            .into_iter()
            .filter(|e| e.name.eq_ignore_ascii_case("spotify"))
            .collect();
        assert_eq!(
            spotify_entries.len(),
            1,
            "pinned Spotify and scanned AppsFolder Spotify must deduplicate into one entry"
        );
        assert_eq!(spotify_entries[0].target, spotify_aumid_target);
        assert!(spotify_entries[0].is_pinned);
        assert!(cat.is_start_pinned(&pinned_lnk));
        let top_search = cat.search("spotify", 10);
        assert_eq!(top_search[0].name, "Spotify");
        assert_eq!(top_search[0].target, spotify_aumid_target);
        assert_eq!(
            top_search
                .iter()
                .filter(|e| e.name.eq_ignore_ascii_case("spotify"))
                .count(),
            1
        );

        let xbox_results: Vec<_> = cat
            .snapshot()
            .into_iter()
            .filter(|e| e.package_family.as_deref() == Some("microsoft.xbox_example"))
            .collect();
        assert_eq!(
            xbox_results.len(),
            2,
            "distinct AUMIDs within the same package family must remain separate"
        );
    }

    #[test]
    fn unpinned_legacy_store_lnk_stays_unpinned_across_apps_folder_upgrade_and_toggle() {
        let spotify_family = "spotifyab.spotifymusic_zpdnekdrzrea0";
        let legacy_lnk = r"C:\Users\Example\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Spotify.lnk";
        let apps_target = r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify";

        let pinned_lnk = DockAppItem {
            id: "pin:spotify".into(),
            name: "Spotify".into(),
            launch_target: legacy_lnk.into(),
            exe_path: String::new(),
            package_family: Some(spotify_family.into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let upgraded_item = DockAppItem {
            launch_target: apps_target.into(),
            ..pinned_lnk.clone()
        };

        // 1. Legacy Store .lnk explicitly unpinned (even with a stale start_pinned WindowsApps record)
        let legacy_unpin_key = stable_start_pin_key(&pinned_lnk.id, legacy_lnk, &pinned_lnk.name);
        let stale_start_pin = StartPinnedApp {
            id: "pin:spotify".into(),
            name: "Spotify".into(),
            target: r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.80.1_x64__zpdnekdrzrea0\Spotify.exe".into(),
        };
        let cat = AppCatalog::build_initial(
            std::slice::from_ref(&pinned_lnk),
            std::slice::from_ref(&stale_start_pin),
            std::slice::from_ref(&legacy_unpin_key),
        );
        let handle = cat.spawn_scan(move || {
            vec![AppEntry {
                id: "apps:spotifyab.spotifymusic_zpdnekdrzrea0!spotify".into(),
                name: "Spotify".into(),
                subtitle: "Microsoft Store app".into(),
                target: apps_target.into(),
                is_pinned: false,
                is_system: false,
                name_lower: "spotify".into(),
                subtitle_lower: "microsoft store app".into(),
                package_family: Some(spotify_family.into()),
            }]
        });
        handle.join().unwrap();

        assert!(
            !cat.is_start_pinned(&pinned_lnk),
            "unpinned legacy Store .lnk must stay unpinned after AppsFolder scan"
        );
        assert!(
            !cat.is_start_pinned(&upgraded_item),
            "upgraded AppsFolder Store item must also report unpinned"
        );

        // 2. Starting pinned with legacy .lnk -> scan upgrades to AppsFolder -> set_start_pinned(false) unpins cleanly
        let cat2 = AppCatalog::build_initial(std::slice::from_ref(&pinned_lnk), &[], &[]);
        let h2 = cat2.spawn_scan(move || {
            vec![AppEntry {
                id: "apps:spotifyab.spotifymusic_zpdnekdrzrea0!spotify".into(),
                name: "Spotify".into(),
                subtitle: "Microsoft Store app".into(),
                target: apps_target.into(),
                is_pinned: false,
                is_system: false,
                name_lower: "spotify".into(),
                subtitle_lower: "microsoft store app".into(),
                package_family: Some(spotify_family.into()),
            }]
        });
        h2.join().unwrap();
        assert!(cat2.is_start_pinned(&pinned_lnk));
        assert!(cat2.is_start_pinned(&upgraded_item));

        cat2.set_start_pinned(&pinned_lnk, false);
        assert!(!cat2.is_start_pinned(&pinned_lnk));
        assert!(!cat2.is_start_pinned(&upgraded_item));

        // 3. Unpinning one app in a multi-app package must NOT unpin sibling AUMID in same package
        let xbox_home = DockAppItem {
            id: "pin:xbox_home".into(),
            name: "Xbox Home".into(),
            launch_target: r"shell:AppsFolder\Microsoft.Xbox_example!Home".into(),
            exe_path: String::new(),
            package_family: Some("microsoft.xbox_example".into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let xbox_companion = DockAppItem {
            id: "pin:xbox_companion".into(),
            name: "Xbox Companion".into(),
            launch_target: r"shell:AppsFolder\Microsoft.Xbox_example!Companion".into(),
            exe_path: String::new(),
            package_family: Some("microsoft.xbox_example".into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let unpin_home = stable_start_pin_key(
            &xbox_home.id,
            &xbox_home.launch_target,
            &xbox_home.name,
        );
        let cat_multi = AppCatalog::build_initial(
            &[xbox_home.clone(), xbox_companion.clone()],
            &[],
            std::slice::from_ref(&unpin_home),
        );
        assert!(!cat_multi.is_start_pinned(&xbox_home));
        assert!(cat_multi.is_start_pinned(&xbox_companion));
    }

    #[test]
    fn healed_store_pin_preserves_legacy_lnk_unpin_state_on_startup_and_scan() {
        let spotify_family = "spotifyab.spotifymusic_zpdnekdrzrea0";
        let legacy_lnk = r"C:\Users\Example\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Spotify.lnk";
        let apps_target = r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify";

        let healed_spotify = DockAppItem {
            id: "pin:spotify".into(),
            name: "Spotify".into(),
            launch_target: apps_target.into(),
            exe_path: String::new(),
            package_family: Some(spotify_family.into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let legacy_unpin_key = stable_start_pin_key(&healed_spotify.id, legacy_lnk, "Spotify");
        let legacy_map = HashMap::from([(healed_spotify.id.clone(), legacy_lnk.to_string())]);

        let cat = AppCatalog::build_initial_with_legacy(
            std::slice::from_ref(&healed_spotify),
            &[],
            std::slice::from_ref(&legacy_unpin_key),
            &legacy_map,
        );
        assert!(
            !cat.is_start_pinned(&healed_spotify),
            "already-healed Store pin must respect persisted legacy .lnk unpin key on startup"
        );

        let handle = cat.spawn_scan(move || {
            vec![AppEntry {
                id: "apps:spotifyab.spotifymusic_zpdnekdrzrea0!spotify".into(),
                name: "Spotify".into(),
                subtitle: "Microsoft Store app".into(),
                target: apps_target.into(),
                is_pinned: false,
                is_system: false,
                name_lower: "spotify".into(),
                subtitle_lower: "microsoft store app".into(),
                package_family: Some(spotify_family.into()),
            }]
        });
        handle.join().unwrap();
        assert!(
            !cat.is_start_pinned(&healed_spotify),
            "already-healed Store pin must stay unpinned after scan_apps_folder()"
        );
        assert!(
            cat.unpin_rule_matches_item(&legacy_unpin_key, &healed_spotify),
            "legacy .lnk unpin rule must match healed Store pin for cleanup on re-pin"
        );

        // Multi-app package: legacy WindowsApps Writer.exe unpin must NOT wildcard-match sibling !App ("Contoso Suite")
        assert!(!legacy_windows_apps_rule_matches_store_app(
            r"c:\program files\windowsapps\contoso.suite_1.0.0.0_x64__12345\writer.exe",
            r"shell:AppsFolder\Contoso.Suite_12345!App",
            "contoso suite",
            "contoso.suite_12345",
        ));
        assert!(legacy_windows_apps_rule_matches_store_app(
            r"c:\program files\windowsapps\contoso.suite_1.0.0.0_x64__12345\writer.exe",
            r"shell:AppsFolder\Contoso.Suite_12345!Writer",
            "contoso writer",
            "contoso.suite_12345",
        ));
    }
}
