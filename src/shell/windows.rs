use crate::shell::icons::{extract_icon, extract_window_icon, RawIcon};
use crate::shell::taskbar::{is_window_cloaked, window_class_name};
use crate::shell::tray::{
    find_live_native_tray_target, invoke_native_tray_activate, live_tray_targets, NativeTrayTarget,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, BSTR, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, HANDLE, HWND, LPARAM, POINT, RECT, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, BHID_EnumItems, FOLDERID_AppsFolder,
    IApplicationActivationManager, IEnumShellItems, IShellItem, IShellLinkW, SHGetKnownFolderItem,
    ShellExecuteExW, ShellExecuteW, ShellLink, AO_NONE, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
    SHELLEXECUTEINFOW, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumChildWindows, EnumWindows, GetCursorPos,
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, ShowWindowAsync,
    SwitchToThisWindow, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SHOW_WINDOW_CMD, SW_MINIMIZE,
    SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WINDOWPLACEMENT, WM_CLOSE,
    WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_CHILD, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

#[derive(Clone)]
pub struct DockAppItem {
    pub id: String,
    pub name: String,
    pub launch_target: String,
    pub exe_path: String,
    pub package_family: Option<String>,
    pub is_pinned: bool,
    pub is_running: bool,
    pub is_active: bool,
    pub hwnds: Vec<HWND>,
    pub window_titles: Vec<(HWND, String)>,
    pub hidden_hwnds: Vec<HWND>,
    pub is_tray_resident: bool,
    pub icon: Option<RawIcon>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PinnedRecord {
    id: String,
    name: String,
    launch_target: String,
    exe_path: String,
    package_family: Option<String>,
}

fn pinned_store_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("ChalzDock")
        .join("pinned.json")
}

fn save_pinned_records_atomic(path: &Path, records: &[PinnedRecord]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(records).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub fn save_pinned_apps(pinned: &[DockAppItem]) {
    let _ = try_save_pinned_apps(pinned);
}

pub fn try_save_pinned_apps(pinned: &[DockAppItem]) -> std::io::Result<()> {
    let records: Vec<PinnedRecord> = pinned
        .iter()
        .map(|p| PinnedRecord {
            id: p.id.clone(),
            name: p.name.clone(),
            launch_target: p.launch_target.clone(),
            exe_path: p.exe_path.clone(),
            package_family: p.package_family.clone(),
        })
        .collect();
    save_pinned_records_atomic(&pinned_store_path(), &records)
}

const FAILED_ICON_RETRY_COOLDOWN: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct CachedIcon {
    pub icon: Option<RawIcon>,
    retry_after: Option<Instant>,
}

impl CachedIcon {
    pub fn ready(icon: RawIcon) -> Self {
        Self {
            icon: Some(icon),
            retry_after: None,
        }
    }

    pub fn failed_at(now: Instant) -> Self {
        Self {
            icon: None,
            retry_after: Some(now + FAILED_ICON_RETRY_COOLDOWN),
        }
    }

    fn is_fresh_at(&self, now: Instant) -> bool {
        self.icon.is_some() || self.retry_after.is_some_and(|until| now < until)
    }
}

fn canonical_dock_target(item: &DockAppItem) -> String {
    let raw = if !item.launch_target.trim().is_empty() {
        item.launch_target.trim()
    } else if !item.exe_path.trim().is_empty() && !is_application_frame_host(&item.exe_path) {
        item.exe_path.trim()
    } else {
        ""
    };
    raw.trim_matches('"')
        .trim()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

pub fn dock_pin_id_for(item: &DockAppItem) -> String {
    let target = canonical_dock_target(item);
    if !target.is_empty() {
        format!("pin:target:{target}")
    } else {
        format!("pin:name:{}", item.name.trim().to_ascii_lowercase())
    }
}

pub fn pin_app_in_memory(pinned: &mut Vec<DockAppItem>, item: &DockAppItem) -> bool {
    let target_key = canonical_dock_target(item);
    let pin_id = dock_pin_id_for(item);
    let already_pinned = pinned.iter().any(|p| {
        if p.id.eq_ignore_ascii_case(&pin_id) {
            return true;
        }
        let p_target = canonical_dock_target(p);
        if !target_key.is_empty() && !p_target.is_empty() {
            return p_target == target_key;
        }
        target_key.is_empty()
            && p_target.is_empty()
            && p.name.trim().eq_ignore_ascii_case(item.name.trim())
    });
    if already_pinned {
        return false;
    }
    let mut next = item.clone();
    next.id = pin_id;
    next.is_pinned = true;
    pinned.push(next);
    true
}

pub fn unpin_app_in_memory(pinned: &mut Vec<DockAppItem>, id: &str) -> bool {
    let before = pinned.len();
    pinned.retain(|p| p.id != id);
    pinned.len() != before
}

#[allow(dead_code)]
pub fn pin_app_to_dock(pinned: &mut Vec<DockAppItem>, item: &DockAppItem) {
    if pin_app_in_memory(pinned, item) {
        save_pinned_apps(pinned);
    }
}

#[allow(dead_code)]
pub fn unpin_app_from_dock(pinned: &mut Vec<DockAppItem>, id: &str) {
    if unpin_app_in_memory(pinned, id) {
        save_pinned_apps(pinned);
    }
}

pub fn reorder_pinned_in_memory(pinned: &mut Vec<DockAppItem>, id: &str, to_index: usize) -> bool {
    if pinned.is_empty() {
        return false;
    }
    let Some(from_idx) = pinned.iter().position(|p| p.id == id) else {
        return false;
    };
    let target = to_index.min(pinned.len() - 1);
    if target == from_idx {
        return false;
    }
    let item = pinned.remove(from_idx);
    pinned.insert(target, item);
    true
}

#[allow(dead_code)]
pub fn reorder_pinned_app(pinned: &mut Vec<DockAppItem>, id: &str, to_index: usize) -> bool {
    if !reorder_pinned_in_memory(pinned, id, to_index) {
        return false;
    }
    #[cfg(not(test))]
    save_pinned_apps(pinned);
    true
}

#[derive(Clone)]
pub struct RunningWindow {
    pub hwnd: HWND,
    pub title: String,
    pub exe_path: String,
    pub package_family: Option<String>,
    pub aumid: Option<String>,
    pub is_active: bool,
}

/// Extracts WindowsApps package family prefix (e.g. `SpotifyAB.SpotifyMusic_zpdnekdrzrea0`)
/// so Store apps like Spotify and ChatGPT never duplicate on the dock.
pub fn extract_package_family(path_or_aumid: &str) -> Option<String> {
    let lower = path_or_aumid.to_ascii_lowercase();
    if let Some(pos) = lower.find("windowsapps\\") {
        let rest = &path_or_aumid[pos + "windowsapps\\".len()..];
        let folder = rest.split(['\\', '/']).next().unwrap_or("");
        // Format: Name_Version_Arch_ResourceId_PublisherId -> Name_PublisherId
        let parts: Vec<&str> = folder.split('_').collect();
        if parts.len() >= 2 {
            return Some(format!("{}_{}", parts[0], parts[parts.len() - 1]).to_ascii_lowercase());
        }
    }
    if let Some(pos) = lower.find("appsfolder\\") {
        let rest = &path_or_aumid[pos + "appsfolder\\".len()..];
        if let Some(bang) = rest.find('!') {
            return Some(rest[..bang].to_ascii_lowercase());
        }
    }
    None
}

// PKEY_AppUserModel_ID.
const APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct AppsFolderEntry {
    aumid: String,
    display_name: String,
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Validates an `AppsFolder` AUMID string so control characters, quotes, shell metacharacters,
/// and path traversal segments are rejected before passing to Windows Shell APIs.
pub(crate) fn is_valid_apps_folder_aumid(aumid: &str) -> bool {
    let trimmed = aumid.trim();
    if trimmed.is_empty() || trimmed != aumid || trimmed.contains("..") {
        return false;
    }
    !trimmed.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '&' | '|' | '^' | '%' | '<' | '>' | ';' | '"' | '\'' | '`'
            )
    })
}

fn is_packaged_aumid(aumid: &str) -> bool {
    let Some((family, app_id)) = aumid.split_once('!') else {
        return false;
    };
    family.contains('_') && !app_id.is_empty() && is_valid_apps_folder_aumid(aumid)
}

fn shell_item_display_name(item: &IShellItem, sigdn: SIGDN) -> Option<String> {
    unsafe {
        let raw = item.GetDisplayName(sigdn).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        text
    }
}

fn enumerate_apps_folder_entries() -> Vec<AppsFolderEntry> {
    let _com = ComStaGuard::enter();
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
            let Some(aumid) = shell_item_display_name(&item, SIGDN_PARENTRELATIVEPARSING) else {
                continue;
            };
            let aumid = aumid.trim();
            if !is_valid_apps_folder_aumid(aumid) {
                continue;
            }
            let display_name = shell_item_display_name(&item, SIGDN_NORMALDISPLAY)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            out.push(AppsFolderEntry {
                aumid: aumid.to_string(),
                display_name,
            });
        }
    }
    out
}

fn normalize_store_hint(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".lnk"))
        .unwrap_or(&lower)
        .trim();
    (!stripped.is_empty()).then(|| stripped.to_string())
}

fn select_apps_folder_target_for_family(
    entries: &[AppsFolderEntry],
    family: &str,
    preferred_name_or_stem: Option<&str>,
) -> Option<String> {
    let family_lower = family.trim().to_ascii_lowercase();
    if family_lower.is_empty() {
        return None;
    }
    let pref = preferred_name_or_stem.and_then(normalize_store_hint);

    let mut best: Option<(u32, usize, String, &str)> = None;
    for entry in entries {
        if !is_valid_apps_folder_aumid(&entry.aumid) {
            continue;
        }
        let Some((entry_family, app_id)) = entry.aumid.split_once('!') else {
            continue;
        };
        if app_id.is_empty() || !entry_family.eq_ignore_ascii_case(&family_lower) {
            continue;
        }
        let app_id_lower = app_id.to_ascii_lowercase();
        let display_lower = entry.display_name.trim().to_ascii_lowercase();
        let mut score = 1u32;
        if let Some(ref pref) = pref {
            let last_seg = app_id_lower.rsplit('.').next().unwrap_or(&app_id_lower);
            if app_id_lower == *pref {
                score = 60;
            } else if !display_lower.is_empty() && display_lower == *pref {
                score = 55;
            } else if last_seg == *pref {
                score = 50;
            } else if app_id_lower != "app"
                && (app_id_lower.contains(pref.as_str()) || pref.contains(app_id_lower.as_str()))
            {
                score = 40;
            } else if !display_lower.is_empty()
                && (display_lower.contains(pref.as_str()) || pref.contains(display_lower.as_str()))
            {
                score = 35;
            }
        }
        if app_id_lower == "app" {
            score += 10;
        }
        let key_len = app_id.len();
        let key_lower = entry.aumid.to_ascii_lowercase();
        let replace = match best {
            None => true,
            Some((best_score, best_len, ref best_lower, _)) => {
                score > best_score
                    || (score == best_score
                        && (key_len < best_len
                            || (key_len == best_len && key_lower < *best_lower)))
            }
        };
        if replace {
            best = Some((score, key_len, key_lower, entry.aumid.as_str()));
        }
    }

    best.map(|(_, _, _, aumid)| format!("shell:AppsFolder\\{aumid}"))
}

fn resolve_apps_folder_target_cached(
    cache: &mut Option<Vec<AppsFolderEntry>>,
    family: &str,
    preferred_name_or_stem: Option<&str>,
) -> Option<String> {
    let entries = cache.get_or_insert_with(enumerate_apps_folder_entries);
    select_apps_folder_target_for_family(entries, family, preferred_name_or_stem)
}

pub(crate) fn resolve_apps_folder_target_for_family(
    family: &str,
    preferred_name_or_stem: Option<&str>,
) -> Option<String> {
    let entries = enumerate_apps_folder_entries();
    select_apps_folder_target_for_family(&entries, family, preferred_name_or_stem)
}

fn heal_pinned_store_target<R, A, F>(
    record: &PinnedRecord,
    resolve_lnk_target_fn: R,
    resolve_lnk_aumid_fn: A,
    mut resolve_family: F,
) -> (String, Option<String>)
where
    R: Fn(&Path) -> Option<String>,
    A: Fn(&Path) -> Option<String>,
    F: FnMut(&str, Option<&str>) -> Option<String>,
{
    let trimmed = record.launch_target.trim();
    let mut family = record
        .package_family
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| extract_package_family(trimmed))
        .or_else(|| extract_package_family(&record.exe_path));

    if apps_folder_id(trimmed).is_some_and(is_valid_apps_folder_aumid) {
        return (record.launch_target.clone(), family);
    }

    let target_path = Path::new(trimmed);
    let is_win_apps = is_windows_apps_path(target_path);
    let is_lnk = is_lnk_path(target_path);
    let lnk_exists = is_lnk && target_path.exists();
    let lnk_missing = is_lnk && !lnk_exists;
    let lnk_resolved = if lnk_exists {
        resolve_lnk_target_fn(target_path)
    } else {
        None
    };
    let lnk_points_to_win_apps = lnk_resolved
        .as_deref()
        .is_some_and(|p| is_windows_apps_path(Path::new(p)));
    let lnk_aumid = if lnk_exists && (lnk_resolved.is_none() || lnk_points_to_win_apps) {
        resolve_lnk_aumid_fn(target_path)
    } else {
        None
    };

    if family.is_none() {
        family = lnk_aumid
            .as_deref()
            .and_then(|id| id.split_once('!'))
            .map(|(f, _)| f.to_ascii_lowercase())
            .or_else(|| lnk_resolved.as_deref().and_then(extract_package_family));
    }

    let should_heal = is_win_apps
        || lnk_missing
        || lnk_points_to_win_apps
        || (is_lnk && lnk_resolved.is_none() && (family.is_some() || lnk_aumid.is_some()));

    if should_heal {
        if let Some(aumid) = lnk_aumid {
            return (format!("shell:AppsFolder\\{aumid}"), family);
        }
        if let Some(ref fam) = family {
            let preferred = if is_win_apps {
                target_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .or_else(|| (!record.name.trim().is_empty()).then_some(record.name.trim()))
            } else {
                (!record.name.trim().is_empty())
                    .then_some(record.name.trim())
                    .or_else(|| {
                        lnk_resolved
                            .as_deref()
                            .and_then(|p| Path::new(p).file_stem().and_then(|s| s.to_str()))
                    })
                    .or_else(|| target_path.file_stem().and_then(|s| s.to_str()))
            };
            if let Some(healed) = resolve_family(fam, preferred) {
                return (healed, family);
            }
        }
    }

    (record.launch_target.clone(), family)
}

#[allow(dead_code)]
pub fn load_pinned_apps() -> Vec<DockAppItem> {
    load_pinned_apps_with_legacy().0
}

/// Loads pinned apps and returns an in-memory map of `pin.id -> pre-heal launch_target`
/// for any Store pins healed on load (never persisted back to `pinned.json`).
pub fn load_pinned_apps_with_legacy() -> (Vec<DockAppItem>, HashMap<String, String>) {
    load_pinned_apps_from_with_legacy(&pinned_store_path(), import_taskbar_pins)
}

#[cfg(test)]
fn load_pinned_apps_from(
    store: &Path,
    import: impl FnOnce() -> Vec<DockAppItem>,
) -> Vec<DockAppItem> {
    load_pinned_apps_from_with_legacy(store, import).0
}

fn load_pinned_apps_from_with_legacy(
    store: &Path,
    import: impl FnOnce() -> Vec<DockAppItem>,
) -> (Vec<DockAppItem>, HashMap<String, String>) {
    let mut apps_cache: Option<Vec<AppsFolderEntry>> = None;
    load_pinned_apps_from_with(
        store,
        import,
        resolve_lnk_target_path,
        resolve_lnk_packaged_aumid,
        |family, preferred| resolve_apps_folder_target_cached(&mut apps_cache, family, preferred),
    )
}

fn load_pinned_apps_from_with<R, A, F>(
    store: &Path,
    import: impl FnOnce() -> Vec<DockAppItem>,
    resolve_lnk_target_fn: R,
    resolve_lnk_aumid_fn: A,
    mut resolve_family: F,
) -> (Vec<DockAppItem>, HashMap<String, String>)
where
    R: Fn(&Path) -> Option<String>,
    A: Fn(&Path) -> Option<String>,
    F: FnMut(&str, Option<&str>) -> Option<String>,
{
    let records = std::fs::read_to_string(store)
        .and_then(|raw| serde_json::from_str::<Vec<PinnedRecord>>(&raw).map_err(io::Error::other));
    match records {
        Ok(records) => {
            let mut legacy_targets = HashMap::new();
            let items = records
                .into_iter()
                .map(|record| {
                    let (launch_target, package_family) = heal_pinned_store_target(
                        &record,
                        &resolve_lnk_target_fn,
                        &resolve_lnk_aumid_fn,
                        &mut resolve_family,
                    );
                    if !launch_target.eq_ignore_ascii_case(&record.launch_target) {
                        legacy_targets.insert(record.id.clone(), record.launch_target.clone());
                    }
                    let icon = extract_icon(&launch_target, 64)
                        .or_else(|| {
                            (launch_target != record.launch_target)
                                .then(|| extract_icon(&record.launch_target, 64))
                                .flatten()
                        })
                        .or_else(|| {
                            (!record.exe_path.is_empty())
                                .then(|| extract_icon(&record.exe_path, 64))
                                .flatten()
                        });
                    DockAppItem {
                        id: record.id,
                        name: record.name,
                        launch_target,
                        exe_path: record.exe_path,
                        package_family,
                        is_pinned: true,
                        is_running: false,
                        is_active: false,
                        hwnds: Vec::new(),
                        window_titles: Vec::new(),
                        hidden_hwnds: Vec::new(),
                        is_tray_resident: false,
                        icon,
                    }
                })
                .collect();
            (items, legacy_targets)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (import(), HashMap::new()),
        Err(error) => {
            eprintln!("Could not load pinned apps: {error}");
            (Vec::new(), HashMap::new())
        }
    }
}

fn import_taskbar_pins() -> Vec<DockAppItem> {
    let pinned_dir = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");

    // Preferred curated display order matching your OpenTaskbar dock
    let preferred_order = [
        "brave",
        "file explorer",
        "antigravity",
        "chatgpt",
        "zeron",
        "cursor",
        "visual studio code",
        "terminal",
        "discord",
        "spotify",
    ];

    let mut apps_cache: Option<Vec<AppsFolderEntry>> = None;
    let mut items = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&pinned_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                != Some(true)
            {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string();
            let path_str = path.to_string_lossy().to_string();
            let resolved = resolve_lnk_target_path(&path).unwrap_or_default();
            let lnk_aumid = resolve_lnk_packaged_aumid(&path);
            let store_shaped =
                resolved.is_empty() || is_windows_apps_path(Path::new(&resolved));
            let family = lnk_aumid
                .as_deref()
                .and_then(|id| id.split_once('!'))
                .map(|(f, _)| f.to_ascii_lowercase())
                .or_else(|| extract_package_family(&resolved));
            let launch_target = if store_shaped {
                if let Some(aumid) = lnk_aumid {
                    format!("shell:AppsFolder\\{aumid}")
                } else if let Some(ref fam) = family {
                    resolve_apps_folder_target_cached(&mut apps_cache, fam, Some(&name))
                        .unwrap_or_else(|| path_str.clone())
                } else {
                    path_str.clone()
                }
            } else {
                path_str.clone()
            };
            let icon = extract_icon(&launch_target, 64)
                .or_else(|| {
                    (launch_target != path_str)
                        .then(|| extract_icon(&path_str, 64))
                        .flatten()
                })
                .or_else(|| {
                    (!resolved.is_empty())
                        .then(|| extract_icon(&resolved, 64))
                        .flatten()
                });
            items.push(DockAppItem {
                id: format!("pin:{}", name.to_ascii_lowercase()),
                name,
                launch_target,
                exe_path: resolved.to_ascii_lowercase(),
                package_family: family,
                is_pinned: true,
                is_running: false,
                is_active: false,
                hwnds: Vec::new(),
                window_titles: Vec::new(),
                hidden_hwnds: Vec::new(),
                is_tray_resident: false,
                icon,
            });
        }
    }

    items.sort_by_key(|item| {
        let lower = item.name.to_ascii_lowercase();
        preferred_order
            .iter()
            .position(|k| lower.contains(k))
            .unwrap_or(99)
    });
    if !items.is_empty() {
        save_pinned_apps(&items);
    }
    items
}

pub(crate) fn resolve_lnk_target_path(path: &Path) -> Option<String> {
    let _com = ComStaGuard::enter();
    resolve_lnk_target(path)
}

fn resolve_lnk_packaged_aumid(path: &Path) -> Option<String> {
    let _com = ComStaGuard::enter();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let wide = wide_null(&path.to_string_lossy());
        pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let store: IPropertyStore = link.cast().ok()?;
        let value = store.GetValue(&APP_USER_MODEL_ID).ok()?;
        let id = BSTR::try_from(&value).ok()?.to_string();
        let trimmed = id.trim();
        is_packaged_aumid(trimmed).then(|| trimmed.to_string())
    }
}

fn resolve_lnk_target(path: &Path) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        pf.Load(windows::core::PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        let _ = link.GetPath(&mut buf, std::ptr::null_mut(), 0);
        let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
        if len > 0 {
            Some(String::from_utf16_lossy(&buf[..len]))
        } else {
            None
        }
    }
}

const MIN_HIDDEN_MAIN_WINDOW_DIM: i32 = 100;

/// Strict predicate that separates real hidden top-level app main windows (e.g. WeChat 4.x
/// `Qt51514QWindowIcon` titled `"微信"`, QQ NT `Chrome_WidgetWin_1`) from invisible helper,
/// IME, tray-message, COM, GDI+, tool, or zero-sized background windows.
pub(crate) fn is_eligible_hidden_main_window(
    class_name: &str,
    title: &str,
    style: u32,
    ex_style: u32,
    has_owner: bool,
    width: i32,
    height: i32,
) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return false;
    }
    if width < MIN_HIDDEN_MAIN_WINDOW_DIM || height < MIN_HIDDEN_MAIN_WINDOW_DIM {
        return false;
    }
    if (style & WS_CHILD.0) != 0 {
        return false;
    }

    let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_no_activate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
    if is_tool_window {
        return false;
    }
    if has_owner && !is_app_window {
        return false;
    }
    if is_no_activate && !is_app_window {
        return false;
    }

    let app_style_mask = WS_CAPTION.0
        | WS_THICKFRAME.0
        | WS_SYSMENU.0
        | WS_MINIMIZEBOX.0
        | WS_MAXIMIZEBOX.0;
    if (style & app_style_mask) == 0 && !is_app_window {
        return false;
    }

    let cls = class_name.trim();
    if cls.is_empty() {
        return false;
    }
    let cls_lower = cls.to_ascii_lowercase();
    if matches!(
        cls_lower.as_str(),
        "progman"
            | "workerw"
            | "shell_traywnd"
            | "shell_secondarytraywnd"
            | "windows.ui.core.corewindow"
            | "msctfime ui"
            | "ime"
            | "gdi+ hook window class"
            | "olemainthreadwndclass"
            | "cicmarshalwndclass"
            | "cicloaderwndclass"
            | "cicerouiwndframe"
            | "taskhostwindow"
            | "chrome_widgetwin_0"
            | "dummydwmlistenerwindow"
            | "applicationmanager_desktopshellwindow"
            | "ms_webcheckmonitor"
            | "consolewindowclass"
    ) {
        return false;
    }
    if cls_lower.contains("messagewindow")
        || cls_lower.contains("trayicon")
        || cls_lower.contains("hook window")
        || cls_lower.ends_with("messagewnd")
        || cls_lower.ends_with("messageonly")
        || cls_lower.ends_with("msgwnd")
    {
        return false;
    }

    let title_lower = title.to_ascii_lowercase();
    if matches!(
        title_lower.as_str(),
        "default ime"
            | "msctfime ui"
            | "gdi+ window"
            | "cicerouiwndframe"
            | "olechannelwnd"
    ) {
        return false;
    }

    true
}

unsafe fn hidden_window_dimensions(hwnd: HWND) -> (i32, i32) {
    let mut best_w = 0i32;
    let mut best_h = 0i32;

    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if GetWindowPlacement(hwnd, &mut wp).is_ok() {
        best_w = best_w.max(wp.rcNormalPosition.right - wp.rcNormalPosition.left);
        best_h = best_h.max(wp.rcNormalPosition.bottom - wp.rcNormalPosition.top);
    }

    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        best_w = best_w.max(rc.right - rc.left);
        best_h = best_h.max(rc.bottom - rc.top);
    }

    (best_w, best_h)
}

unsafe fn hidden_main_window_metadata(hwnd: HWND) -> Option<(String, String)> {
    if is_window_cloaked(hwnd) {
        return None;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let has_owner = !GetWindow(hwnd, GW_OWNER).unwrap_or_default().0.is_null();
    let (width, height) = hidden_window_dimensions(hwnd);
    let mut title_buf = [0u16; 256];
    let tlen = GetWindowTextW(hwnd, &mut title_buf);
    if tlen <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
    let cls = window_class_name(hwnd);
    if !is_eligible_hidden_main_window(&cls, &title, style, ex, has_owner, width, height) {
        return None;
    }
    Some((cls, title))
}

pub(crate) unsafe fn is_hwnd_eligible_hidden_main_window(hwnd: HWND) -> bool {
    hidden_main_window_metadata(hwnd).is_some()
}

/// Strict visible-window predicate for tray wake/focus checks so floating widgets,
/// untitled/owned/tool helpers, or tiny overlays never mask a tray-resident main window.
pub(crate) fn is_eligible_visible_tray_window(
    class_name: &str,
    title: &str,
    ex_style: u32,
    has_owner: bool,
    width: i32,
    height: i32,
) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return false;
    }
    if width < MIN_HIDDEN_MAIN_WINDOW_DIM || height < MIN_HIDDEN_MAIN_WINDOW_DIM {
        return false;
    }
    let is_app_window = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_no_activate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
    if is_tool_window {
        return false;
    }
    if has_owner && !is_app_window {
        return false;
    }
    if is_no_activate && !is_app_window {
        return false;
    }
    let cls = class_name.trim();
    if cls.is_empty() {
        return false;
    }
    let cls_lower = cls.to_ascii_lowercase();
    if matches!(
        cls_lower.as_str(),
        "progman"
            | "workerw"
            | "shell_traywnd"
            | "shell_secondarytraywnd"
            | "windows.ui.core.corewindow"
            | "msctfime ui"
            | "ime"
            | "gdi+ hook window class"
            | "olemainthreadwndclass"
            | "cicmarshalwndclass"
            | "cicloaderwndclass"
            | "cicerouiwndframe"
            | "taskhostwindow"
            | "chrome_widgetwin_0"
            | "dummydwmlistenerwindow"
            | "applicationmanager_desktopshellwindow"
            | "ms_webcheckmonitor"
    ) {
        return false;
    }
    if cls_lower.contains("messagewindow")
        || cls_lower.contains("trayicon")
        || cls_lower.contains("hook window")
        || cls_lower.ends_with("messagewnd")
        || cls_lower.ends_with("messageonly")
        || cls_lower.ends_with("msgwnd")
    {
        return false;
    }
    true
}

pub(crate) unsafe fn is_hwnd_eligible_visible_tray_window(hwnd: HWND) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || is_window_cloaked(hwnd) {
        return false;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let has_owner = !GetWindow(hwnd, GW_OWNER).unwrap_or_default().0.is_null();
    let (width, height) = hidden_window_dimensions(hwnd);
    let mut title_buf = [0u16; 256];
    let tlen = GetWindowTextW(hwnd, &mut title_buf);
    if tlen <= 0 {
        return false;
    }
    let title = String::from_utf16_lossy(&title_buf[..tlen as usize]);
    let cls = window_class_name(hwnd);
    is_eligible_visible_tray_window(&cls, &title, ex, has_owner, width, height)
}

pub struct RunningWindowSnapshot {
    pub visible: Vec<RunningWindow>,
    pub hidden: Vec<RunningWindow>,
}

fn enumerate_windows_internal(include_hidden: bool) -> RunningWindowSnapshot {
    struct Ctx {
        own_pid: u32,
        fg: HWND,
        include_hidden: bool,
        visible: Vec<RunningWindow>,
        hidden: Vec<RunningWindow>,
    }
    unsafe extern "system" fn proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if is_window_cloaked(hwnd) {
            return BOOL(1);
        }
        let is_visible = IsWindowVisible(hwnd).as_bool();
        if !is_visible && !ctx.include_hidden {
            return BOOL(1);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }

        let (cls, title) = if is_visible {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let app = (ex & WS_EX_APPWINDOW.0) != 0;
            let no_act = (ex & WS_EX_NOACTIVATE.0) != 0;
            let tool = (ex & WS_EX_TOOLWINDOW.0) != 0;
            let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
            let eligible = if owner.0.is_null() {
                (!no_act || app) && !tool
            } else {
                app
            };
            if !eligible {
                return BOOL(1);
            }
            let cls = window_class_name(hwnd);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "ApplicationFrameWindow"
            ) {
                // Allow ApplicationFrameWindow only if titled (real UWP window)
                if cls != "ApplicationFrameWindow" {
                    return BOOL(1);
                }
            }
            let mut title_buf = [0u16; 256];
            let tlen = GetWindowTextW(hwnd, &mut title_buf);
            if tlen <= 0 {
                return BOOL(1);
            }
            (cls, String::from_utf16_lossy(&title_buf[..tlen as usize]))
        } else {
            let Some(meta) = hidden_main_window_metadata(hwnd) else {
                return BOOL(1);
            };
            meta
        };

        let Some((exe_path, aumid)) = window_identity(hwnd, pid, &cls) else {
            return BOOL(1);
        };
        let family = aumid
            .as_deref()
            .and_then(|id| id.split_once('!'))
            .map(|(family, _)| family.to_ascii_lowercase())
            .or_else(|| extract_package_family(&exe_path));
        let entry = RunningWindow {
            hwnd,
            title,
            exe_path: exe_path.to_ascii_lowercase(),
            package_family: family,
            aumid,
            is_active: is_visible && hwnd == ctx.fg,
        };
        if is_visible {
            ctx.visible.push(entry);
        } else {
            ctx.hidden.push(entry);
        }
        BOOL(1)
    }

    let mut ctx = Ctx {
        own_pid: std::process::id(),
        fg: unsafe { GetForegroundWindow() },
        include_hidden,
        visible: Vec::new(),
        hidden: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    RunningWindowSnapshot {
        visible: ctx.visible,
        hidden: ctx.hidden,
    }
}

/// Enumerates visible top-level application windows (used by Alt-Tab and callers that
/// must never list hidden/tray-resident windows).
pub fn enumerate_running_windows() -> Vec<RunningWindow> {
    enumerate_windows_internal(false).visible
}

/// Single-pass enumeration of both visible windows and eligible hidden main windows
/// (such as tray-resident WeChat/QQ main windows).
pub fn enumerate_window_snapshot() -> RunningWindowSnapshot {
    enumerate_windows_internal(true)
}

pub(crate) fn is_application_frame_host(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|f| f.eq_ignore_ascii_case("applicationframehost.exe"))
}

fn query_process_image_path(handle: HANDLE) -> Option<String> {
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    (ok && len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

fn find_hosted_uwp_child(frame_hwnd: HWND, frame_pid: u32) -> Option<(HWND, u32)> {
    struct ChildCtx {
        frame_pid: u32,
        core_window: Option<(HWND, u32)>,
        fallback: Option<(HWND, u32)>,
    }
    unsafe extern "system" fn child_proc(child: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut ChildCtx);
        let mut child_pid = 0u32;
        GetWindowThreadProcessId(child, Some(&mut child_pid));
        if child_pid == 0 || child_pid == ctx.frame_pid {
            return BOOL(1);
        }
        let cls = window_class_name(child);
        if cls == "Windows.UI.Core.CoreWindow" {
            ctx.core_window = Some((child, child_pid));
            return BOOL(0);
        }
        if ctx.fallback.is_none() {
            ctx.fallback = Some((child, child_pid));
        }
        BOOL(1)
    }

    let mut ctx = ChildCtx {
        frame_pid,
        core_window: None,
        fallback: None,
    };
    unsafe {
        let _ = EnumChildWindows(frame_hwnd, Some(child_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.core_window.or(ctx.fallback)
}

fn window_identity(hwnd: HWND, pid: u32, window_class: &str) -> Option<(String, Option<String>)> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let exe = query_process_image_path(handle);
        let frame_aumid = window_aumid(hwnd);

        let identity = exe.map(|exe| {
            if window_class == "ApplicationFrameWindow" || is_application_frame_host(&exe) {
                if let Some((child_hwnd, child_pid)) = find_hosted_uwp_child(hwnd, pid) {
                    let child_aumid = window_aumid(child_hwnd);
                    if let Ok(child_handle) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, child_pid)
                    {
                        let child_exe = query_process_image_path(child_handle);
                        let child_proc_aumid = process_aumid(child_handle);
                        let _ = CloseHandle(child_handle);
                        let resolved_exe = child_exe.unwrap_or(exe);
                        let resolved_aumid = frame_aumid.or(child_aumid).or(child_proc_aumid);
                        return (resolved_exe, resolved_aumid);
                    }
                    return (exe, frame_aumid.or(child_aumid));
                }
                return (exe, frame_aumid);
            }

            let aumid = frame_aumid.or_else(|| process_aumid(handle));
            (exe, aumid)
        });
        let _ = CloseHandle(handle);
        identity
    }
}

fn window_aumid(hwnd: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let value = store.GetValue(&APP_USER_MODEL_ID).ok()?;
        let id = BSTR::try_from(&value).ok()?.to_string();
        (!id.is_empty()).then_some(id)
    }
}

fn process_aumid(handle: HANDLE) -> Option<String> {
    // The Windows crate exposes this API under a feature outside this module's scope.
    #[link(name = "kernel32")]
    extern "system" {
        fn GetApplicationUserModelId(
            process: HANDLE,
            length: *mut u32,
            aumid: PWSTR,
        ) -> WIN32_ERROR;
    }

    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let status = unsafe { GetApplicationUserModelId(handle, &mut len, PWSTR(buf.as_mut_ptr())) };
    if status.is_err() {
        return None;
    }
    let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
    (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

pub(crate) fn apps_folder_id(target: &str) -> Option<&str> {
    let (prefix, id) = target.split_once(['\\', '/'])?;
    prefix.eq_ignore_ascii_case("shell:AppsFolder").then_some(id)
}

fn running_window_launch_target_with<F>(win: &RunningWindow, resolve_family: F) -> String
where
    F: FnOnce(&str, Option<&str>) -> Option<String>,
{
    if let Some(aumid) = win.aumid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("shell:AppsFolder\\{aumid}");
    }
    if is_windows_apps_path(Path::new(&win.exe_path)) {
        let family = win
            .package_family
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .or_else(|| extract_package_family(&win.exe_path));
        if let Some(family) = family {
            let preferred = Path::new(&win.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .or_else(|| (!win.title.trim().is_empty()).then_some(win.title.trim()));
            if let Some(target) = resolve_family(&family, preferred) {
                return target;
            }
        }
    }
    win.exe_path.clone()
}

fn running_window_launch_target(win: &RunningWindow) -> String {
    running_window_launch_target_with(win, resolve_apps_folder_target_for_family)
}

fn running_window_icon_cache_key(win: &RunningWindow) -> String {
    if let Some(aumid) = win.aumid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("shell:AppsFolder\\{}", aumid.to_ascii_lowercase());
    }
    if let Some(family) = win
        .package_family
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("family:{}", family.to_ascii_lowercase());
    }
    if is_application_frame_host(&win.exe_path) {
        let title_key = win.title.trim().to_ascii_lowercase();
        if !title_key.is_empty() {
            return format!("frame:{title_key}");
        }
        return format!("frame-hwnd:{:x}", win.hwnd.0 as usize);
    }
    win.exe_path.to_ascii_lowercase()
}

fn running_window_group_key(win: &RunningWindow) -> String {
    if let Some(id) = win.aumid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return format!("aumid:{}", id.to_ascii_lowercase());
    }
    if let Some(family) = win
        .package_family
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return family.to_ascii_lowercase();
    }
    if is_application_frame_host(&win.exe_path) {
        let title_key = win.title.trim().to_ascii_lowercase();
        if !title_key.is_empty() {
            return format!("frame:{title_key}");
        }
        return format!("frame-hwnd:{:x}", win.hwnd.0 as usize);
    }
    win.exe_path.clone()
}

fn extract_running_window_icon(win: &RunningWindow, launch_target: &str) -> Option<RawIcon> {
    if apps_folder_id(launch_target).is_some()
        || win.aumid.as_deref().map(str::trim).is_some_and(|s| !s.is_empty())
    {
        if let Some(icon) = extract_icon(launch_target, 64) {
            return Some(icon);
        }
    }
    if !win.exe_path.is_empty() && !is_application_frame_host(&win.exe_path) {
        if let Some(icon) = extract_icon(&win.exe_path, 64) {
            return Some(icon);
        }
    }
    if let Some(icon) = extract_window_icon(win.hwnd) {
        return Some(icon);
    }
    if !win.exe_path.is_empty() {
        return extract_icon(&win.exe_path, 64);
    }
    None
}

fn effective_pin_exe_path(pin: &DockAppItem) -> &str {
    let exe = pin.exe_path.trim();
    if !exe.is_empty() {
        return exe;
    }
    let target = pin.launch_target.trim().trim_matches('"').trim();
    if target
        .rsplit('.')
        .next()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return target;
    }
    ""
}

fn is_hidden_window_excluded_exe(win_file: &str) -> bool {
    matches!(
        win_file,
        "explorer.exe"
            | "applicationframehost.exe"
            | "textinputhost.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
    )
}

/// Strict matcher for hidden windows: requires an exact AUMID or exact executable path
/// match (never `package_family` or filename/name-prefix fallback, so helper processes
/// like `SpotifyLauncher.exe` or `explorer.exe` never attach to a pinned app).
fn matching_pin_index_strict_hidden(
    pinned: &[DockAppItem],
    window: &RunningWindow,
    win_file: &str,
) -> Option<usize> {
    if is_hidden_window_excluded_exe(win_file) || is_application_frame_host(&window.exe_path) {
        return None;
    }
    let mut best_score = 0;
    let mut best_index = None;
    for (index, pin) in pinned.iter().enumerate() {
        let score = if let (Some(pin_id), Some(window_id)) =
            (apps_folder_id(&pin.launch_target), &window.aumid)
        {
            if !pin_id.eq_ignore_ascii_case(window_id) {
                continue;
            }
            2
        } else {
            let pin_exe = effective_pin_exe_path(pin);
            if pin_exe.is_empty()
                || is_application_frame_host(pin_exe)
                || window.exe_path.is_empty()
                || !pin_exe.eq_ignore_ascii_case(&window.exe_path)
            {
                continue;
            }
            1
        };
        match score.cmp(&best_score) {
            std::cmp::Ordering::Greater => {
                best_score = score;
                best_index = Some(index);
            }
            std::cmp::Ordering::Equal => best_index = None,
            std::cmp::Ordering::Less => {}
        }
    }
    best_index
}

fn matching_pin_index(
    pinned: &[DockAppItem],
    window: &RunningWindow,
    win_file: &str,
) -> Option<usize> {
    let window_is_frame_host = is_application_frame_host(&window.exe_path)
        || win_file.eq_ignore_ascii_case("applicationframehost.exe");
    let mut best_score = 0;
    let mut best_index = None;
    for (index, pin) in pinned.iter().enumerate() {
        // Keep ties at the strongest identity level unassigned.
        let score = if let (Some(pin_id), Some(window_id)) =
            (apps_folder_id(&pin.launch_target), &window.aumid)
        {
            if !pin_id.eq_ignore_ascii_case(window_id) {
                continue;
            }
            5
        } else {
            let pin_exe = effective_pin_exe_path(pin);
            let pin_is_frame_host = is_application_frame_host(pin_exe);
            let exe = !window.exe_path.is_empty()
                && !window_is_frame_host
                && !pin_is_frame_host
                && !pin_exe.is_empty()
                && pin_exe.eq_ignore_ascii_case(&window.exe_path);
            let family = pin
                .package_family
                .as_deref()
                .zip(window.package_family.as_deref())
                .is_some_and(|(pin, window)| pin.eq_ignore_ascii_case(window));
            match (exe, family) {
                (true, true) => 4,
                (true, false) => 3,
                (false, true) => 2,
                (false, false)
                    if !window_is_frame_host
                        && !pin_is_frame_host
                        && matches_running_app_fallback(pin, win_file) =>
                {
                    1
                }
                (false, false) => continue,
            }
        };
        match score.cmp(&best_score) {
            std::cmp::Ordering::Greater => {
                best_score = score;
                best_index = Some(index);
            }
            std::cmp::Ordering::Equal => best_index = None,
            std::cmp::Ordering::Less => {}
        }
    }
    best_index
}

fn matches_running_app_fallback(pin: &DockAppItem, win_file: &str) -> bool {
    let pin_exe = effective_pin_exe_path(pin);
    if win_file.is_empty()
        || win_file.eq_ignore_ascii_case("applicationframehost.exe")
        || is_application_frame_host(pin_exe)
    {
        return false;
    }
    let pin_file = Path::new(pin_exe)
        .file_name()
        .and_then(|s| s.to_str());
    let name = pin.name.to_ascii_lowercase();
    pin_file.is_some_and(|file| file.eq_ignore_ascii_case(win_file))
        || (name.contains("discord") && win_file == "discord.exe")
        || (name.contains("spotify") && win_file.starts_with("spotify"))
        || (name.contains("file explorer") && win_file == "explorer.exe")
        || (name.contains("terminal") && win_file == "windowsterminal.exe")
        || (name.contains("chatgpt") && win_file == "chatgpt.exe")
}

fn get_or_extract_cached_icon<F>(
    icon_cache: &mut HashMap<String, CachedIcon>,
    cache_key: String,
    now: Instant,
    extract: F,
) -> Option<RawIcon>
where
    F: FnOnce() -> Option<RawIcon>,
{
    if let Some(entry) = icon_cache.get(&cache_key) {
        if entry.is_fresh_at(now) {
            return entry.icon.clone();
        }
    }
    let next = match extract() {
        Some(raw) => CachedIcon::ready(raw),
        None => CachedIcon::failed_at(now),
    };
    let out = next.icon.clone();
    icon_cache.insert(cache_key, next);
    out
}

/// Assigns running windows to uniquely matching pins and appends unmatched running apps.
#[cfg(test)]
pub fn merge_dock_items(
    pinned: &[DockAppItem],
    running: &[RunningWindow],
    icon_cache: &mut HashMap<String, CachedIcon>,
) -> Vec<DockAppItem> {
    merge_dock_items_with_tray_state(pinned, running, &[], &HashSet::new(), icon_cache)
}

/// Assigns visible windows to pins/unpinned items and attaches hidden main windows and
/// live tray-resident state strictly to already-pinned Dock items so Exposé/previews
/// never list hidden windows and background tray apps never clutter the Dock.
pub fn merge_dock_items_with_tray_state(
    pinned: &[DockAppItem],
    running: &[RunningWindow],
    hidden: &[RunningWindow],
    tray_exe_paths: &HashSet<String>,
    icon_cache: &mut HashMap<String, CachedIcon>,
) -> Vec<DockAppItem> {
    let mut items: Vec<DockAppItem> = pinned.to_vec();
    for item in &mut items {
        item.is_running = false;
        item.is_active = false;
        item.hwnds.clear();
        item.window_titles.clear();
        item.hidden_hwnds.clear();
        item.is_tray_resident = false;
    }

    let mut unpinned: HashMap<String, DockAppItem> = HashMap::new();
    let mut unpinned_order: Vec<String> = Vec::new();

    for win in running {
        let win_file = Path::new(&win.exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Skip background helper hosts
        if matches!(
            win_file.as_str(),
            "textinputhost.exe" | "searchhost.exe" | "startmenuexperiencehost.exe" | "shellexperiencehost.exe"
        ) {
            continue;
        }

        if let Some(index) = matching_pin_index(&items, win, &win_file) {
            let pin = &mut items[index];
            pin.is_running = true;
            if win.is_active {
                pin.is_active = true;
            }
            pin.hwnds.push(win.hwnd);
            pin.window_titles.push((win.hwnd, win.title.clone()));
        } else {
            let key = running_window_group_key(win);
            if let Some(existing) = unpinned.get_mut(&key) {
                if win.is_active {
                    existing.is_active = true;
                }
                existing.hwnds.push(win.hwnd);
                existing.window_titles.push((win.hwnd, win.title.clone()));
            } else {
                let launch_target = running_window_launch_target(win);
                let cache_key = running_window_icon_cache_key(win);
                let icon = get_or_extract_cached_icon(icon_cache, cache_key, Instant::now(), || {
                    extract_running_window_icon(win, &launch_target)
                });
                let raw_stem = Path::new(&win.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&win.title);
                let app_name = friendly_window_name(raw_stem, &win.title);
                unpinned_order.push(key.clone());
                unpinned.insert(
                    key.clone(),
                    DockAppItem {
                        id: format!("run:{}", key),
                        name: app_name,
                        launch_target,
                        exe_path: win.exe_path.clone(),
                        package_family: win.package_family.clone(),
                        is_pinned: false,
                        is_running: true,
                        is_active: win.is_active,
                        hwnds: vec![win.hwnd],
                        window_titles: vec![(win.hwnd, win.title.clone())],
                        hidden_hwnds: Vec::new(),
                        is_tray_resident: false,
                        icon,
                    },
                );
            }
        }
    }

    // Attach eligible hidden main windows only to pinned Dock items via strict exact
    // exe_path/AUMID matching (never create unpinned tiles, never match explorer.exe or
    // package_family/name-prefix siblings like SpotifyLauncher.exe).
    for win in hidden {
        let win_file = Path::new(&win.exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if is_hidden_window_excluded_exe(&win_file) {
            continue;
        }
        if let Some(index) = matching_pin_index_strict_hidden(&items, win, &win_file) {
            let pin = &mut items[index];
            pin.is_running = true;
            if !pin.hidden_hwnds.contains(&win.hwnd) {
                pin.hidden_hwnds.push(win.hwnd);
            }
            if pin.hwnds.is_empty() {
                pin.is_tray_resident = true;
            }
        }
    }

    // Attach live tray-resident state only to pinned Dock items (covers apps that destroy
    // their main HWND while sitting in the notification area).
    for exe_path in tray_exe_paths {
        let trimmed = exe_path.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let win_file = Path::new(&lower)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if win_file.is_empty() {
            continue;
        }
        let synthetic = RunningWindow {
            hwnd: HWND::default(),
            title: String::new(),
            exe_path: lower.clone(),
            package_family: extract_package_family(&lower),
            aumid: None,
            is_active: false,
        };
        if let Some(index) = matching_pin_index(&items, &synthetic, &win_file) {
            let pin = &mut items[index];
            pin.is_running = true;
            pin.is_tray_resident = true;
        }
    }

    for k in unpinned_order {
        if let Some(item) = unpinned.remove(&k) {
            items.push(item);
        }
    }
    items
}

fn friendly_window_name(stem: &str, title: &str) -> String {
    match stem.to_ascii_lowercase().as_str() {
        "applicationframehost" => {
            let cleaned = title.trim();
            if cleaned.is_empty() {
                "App".to_string()
            } else {
                cleaned.to_string()
            }
        }
        "systemsettings" => "Settings".to_string(),
        "microsoft.media.player" => "Media Player".to_string(),
        "taskmgr" => "Task Manager".to_string(),
        "perfmon" => "Resource Monitor".to_string(),
        "notepad" => "Notepad".to_string(),
        "mspaint" => "Paint".to_string(),
        "calc" | "calculatorapp" => "Calculator".to_string(),
        "explorer" => "File Explorer".to_string(),
        "windowsterminal" => "Terminal".to_string(),
        "snippingtool" => "Snipping Tool".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "" => title.trim().to_string(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => title.trim().to_string(),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DockActivationPlan {
    FocusOrToggleVisible(isize),
    WakeTrayThenFallbackHidden {
        tray_exe_path: String,
        target: NativeTrayTarget,
        fallback_hidden_hwnd: Option<isize>,
    },
    RestoreHiddenWindow(isize),
    LaunchNew,
}

pub(crate) fn decide_dock_activation(
    visible_hwnd: Option<isize>,
    tray_target: Option<(String, NativeTrayTarget)>,
    hidden_hwnd: Option<isize>,
) -> DockActivationPlan {
    if let Some(hwnd) = visible_hwnd {
        return DockActivationPlan::FocusOrToggleVisible(hwnd);
    }
    if let Some((tray_exe_path, target)) = tray_target {
        return DockActivationPlan::WakeTrayThenFallbackHidden {
            tray_exe_path,
            target,
            fallback_hidden_hwnd: hidden_hwnd,
        };
    }
    if let Some(hwnd) = hidden_hwnd {
        return DockActivationPlan::RestoreHiddenWindow(hwnd);
    }
    DockActivationPlan::LaunchNew
}

fn find_live_tray_target_for_dock_item(item: &DockAppItem) -> Option<(String, NativeTrayTarget)> {
    let pin_exe = effective_pin_exe_path(item);
    if !pin_exe.is_empty() {
        if let Some(target) = find_live_native_tray_target(pin_exe) {
            return Some((pin_exe.to_string(), target));
        }
    }

    let targets = live_tray_targets();
    if targets.is_empty() {
        return None;
    }

    // Check exact match against the process owning a tracked hidden main window.
    for &hwnd in &item.hidden_hwnds {
        if let Some(exe) = exe_path_for_live_hwnd(hwnd) {
            if let Some((path, target)) = targets
                .iter()
                .find(|(path, _)| path.eq_ignore_ascii_case(&exe))
            {
                return Some((path.clone(), target.clone()));
            }
        }
    }

    // Fallback: unambiguous filename/app match (e.g. Discord pinned via Update.exe or
    // versioned WeChat/QQ folders after an auto-update).
    let mut matched: Option<(String, NativeTrayTarget)> = None;
    for (path, target) in targets {
        let win_file = Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let synthetic = RunningWindow {
            hwnd: HWND::default(),
            title: String::new(),
            exe_path: path.to_ascii_lowercase(),
            package_family: extract_package_family(&path),
            aumid: None,
            is_active: false,
        };
        if matching_pin_index(std::slice::from_ref(item), &synthetic, &win_file) == Some(0) {
            if matched.is_some() {
                return None;
            }
            matched = Some((path, target));
        }
    }
    matched
}

fn exe_path_for_live_hwnd(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let cls = window_class_name(hwnd);
        window_identity(hwnd, pid, &cls).map(|(exe, _)| exe)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PostTrayWakeAction {
    AlreadyWoken,
    RestoredHiddenWindow,
    LaunchedFallback,
}

/// Pure decision seam for the delayed post-tray-activate verification step.
/// If the target app opened a visible window or took foreground (e.g. popup menu),
/// nothing further is done; otherwise tries hidden-window restore, then launch fallback.
pub(crate) fn resolve_post_tray_activate_fallback<FHasVisible, FTookFg, FRestore, FLaunch>(
    has_visible_window: FHasVisible,
    took_foreground: FTookFg,
    restore_hidden: FRestore,
    launch_fallback: FLaunch,
) -> PostTrayWakeAction
where
    FHasVisible: FnOnce() -> bool,
    FTookFg: FnOnce() -> bool,
    FRestore: FnOnce() -> bool,
    FLaunch: FnOnce(),
{
    if has_visible_window() || took_foreground() {
        return PostTrayWakeAction::AlreadyWoken;
    }
    if restore_hidden() {
        return PostTrayWakeAction::RestoredHiddenWindow;
    }
    launch_fallback();
    PostTrayWakeAction::LaunchedFallback
}

pub(crate) const TRAY_WAKE_VERIFY_DELAY: Duration = Duration::from_millis(450);

static IN_FLIGHT_TRAY_WAKES: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

struct TrayWakeSlotGuard(String);

impl TrayWakeSlotGuard {
    fn try_acquire(key: &str) -> Option<Self> {
        let lower = key.trim().to_ascii_lowercase();
        let mut set = IN_FLIGHT_TRAY_WAKES
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        set.insert(lower.clone()).then_some(Self(lower))
    }
}

impl Drop for TrayWakeSlotGuard {
    fn drop(&mut self) {
        IN_FLIGHT_TRAY_WAKES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

pub(crate) fn spawn_post_tray_wake_check(
    dedup_key: &str,
    work: impl FnOnce() + Send + 'static,
) {
    let Some(guard) = TrayWakeSlotGuard::try_acquire(dedup_key) else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("chalzdock-tray-wake".into())
        .spawn(move || {
            let _guard = guard;
            let _com = ComStaGuard::enter();
            std::thread::sleep(TRAY_WAKE_VERIFY_DELAY);
            work();
        });
}

pub(crate) fn foreground_window_matches_exe(expected_exe_path: &str) -> bool {
    let expected = expected_exe_path.trim();
    if expected.is_empty() {
        return false;
    }
    let fg = unsafe { GetForegroundWindow() };
    exe_path_for_live_hwnd(fg).is_some_and(|exe| exe.eq_ignore_ascii_case(expected))
}

fn foreground_window_matches_item_or_exe(item: &DockAppItem, tray_exe_path: &str) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    let Some(exe) = exe_path_for_live_hwnd(fg) else {
        return false;
    };
    if !tray_exe_path.trim().is_empty() && exe.eq_ignore_ascii_case(tray_exe_path.trim()) {
        return true;
    }
    let lower = exe.to_ascii_lowercase();
    let win_file = Path::new(&lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let candidate = RunningWindow {
        hwnd: fg,
        title: String::new(),
        exe_path: lower,
        package_family: extract_package_family(&exe),
        aumid: None,
        is_active: true,
    };
    matching_pin_index(std::slice::from_ref(item), &candidate, &win_file) == Some(0)
}

fn has_visible_window_for_item_or_exe(item: &DockAppItem, tray_exe_path: &str) -> bool {
    let visible = enumerate_running_windows();
    let tray_trimmed = tray_exe_path.trim();
    visible.iter().any(|win| {
        if !tray_trimmed.is_empty() && win.exe_path.eq_ignore_ascii_case(tray_trimmed) {
            return true;
        }
        let win_file = Path::new(&win.exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        matching_pin_index(std::slice::from_ref(item), win, &win_file) == Some(0)
    })
}

fn restore_hidden_window_with<FMatch, FElig, FShow, FVerify>(
    is_valid_window: bool,
    pid: u32,
    own_pid: u32,
    identity: Option<(String, Option<String>, Option<String>)>,
    was_visible: bool,
    matches_expected: FMatch,
    is_eligible_hidden: FElig,
    show_and_focus: FShow,
    verify_restored: FVerify,
) -> bool
where
    FMatch: FnOnce(&str, Option<&str>, Option<&str>) -> bool,
    FElig: FnOnce() -> bool,
    FShow: FnOnce(u32),
    FVerify: FnOnce() -> bool,
{
    if !is_valid_window || pid == 0 || pid == own_pid {
        return false;
    }
    let Some((exe_path, family, aumid)) = identity else {
        return false;
    };
    if !matches_expected(&exe_path, family.as_deref(), aumid.as_deref()) {
        return false;
    }
    if !was_visible && !is_eligible_hidden() {
        return false;
    }
    show_and_focus(pid);
    verify_restored()
}

/// Chooses the Win32 `ShowWindowAsync` command that preserves a window's maximized state
/// when restoring from minimized or unhiding from tray, avoiding accidental un-maximize.
pub(crate) fn restore_show_cmd_for_placement(
    was_iconic: bool,
    placement_flags: u32,
    is_zoomed: bool,
) -> SHOW_WINDOW_CMD {
    if was_iconic {
        if (placement_flags & WPF_RESTORETOMAXIMIZED.0) != 0 {
            SW_SHOWMAXIMIZED
        } else {
            SW_RESTORE
        }
    } else if is_zoomed {
        SW_SHOWMAXIMIZED
    } else {
        SW_SHOW
    }
}

/// Resolves a strict target PID for `AllowSetForegroundWindow` (never `ASFW_ANY`).
pub(crate) fn resolve_allow_foreground_pid(
    window_pid: u32,
    fallback_pid: Option<u32>,
) -> Option<u32> {
    (window_pid != 0)
        .then_some(window_pid)
        .or_else(|| fallback_pid.filter(|&pid| pid != 0))
}

/// `SwitchToThisWindow` only posts `SC_RESTORE` when the target window is STILL minimized
/// (`IsIconic == true`). Once `ShowWindowAsync` has cleared `IsIconic` (`is_iconic_now == false`),
/// calling `SwitchToThisWindow(hwnd, true)` preserves maximized state while bypassing Windows'
/// Foreground Lock for our `WS_EX_NOACTIVATE` Dock bar so the restored app rises in front of
/// other foreground windows (e.g. Chrome).
pub(crate) fn should_call_switch_to_this_window(_was_iconic: bool, is_iconic_now: bool) -> bool {
    !is_iconic_now
}

fn poll_until_bounded(
    timeout: Duration,
    step: Duration,
    mut is_aborted: impl FnMut() -> bool,
    mut check: impl FnMut() -> bool,
) -> bool {
    if is_aborted() {
        return false;
    }
    if check() {
        return true;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        std::thread::sleep(step);
        if is_aborted() {
            return false;
        }
        if check() {
            return true;
        }
    }
    !is_aborted() && check()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsyncRestoreOutcome {
    /// Target state (non-iconic / visible) was observed within the bounded poll window.
    Restored,
    /// `ShowWindowAsync` succeeded on a live, non-hung window, but the target's message loop
    /// has not processed the queued transition yet.
    Pending,
    /// `ShowWindowAsync` was rejected (e.g., UIPI), or the window was destroyed or hung.
    Failed,
}

pub(crate) fn classify_async_restore(
    verified: bool,
    show_async_queued: bool,
    still_valid: bool,
    is_hung: bool,
) -> AsyncRestoreOutcome {
    if verified {
        AsyncRestoreOutcome::Restored
    } else if show_async_queued && still_valid && !is_hung {
        AsyncRestoreOutcome::Pending
    } else {
        AsyncRestoreOutcome::Failed
    }
}

/// Returns `true` only when an async restore definitively failed and callers should fall
/// back to launching the target executable. Pending restores on slow apps must not spawn
/// duplicate instances.
pub(crate) fn should_fallback_to_launch_after_restore(outcome: AsyncRestoreOutcome) -> bool {
    matches!(outcome, AsyncRestoreOutcome::Failed)
}

/// Decides whether a Dock click on a visible window should fall back to Shell relaunch.
/// Never relaunches while a valid non-hung `ShowWindowAsync` restore is still `Pending`,
/// even for elevated single-instance tools whose foreground handoff has not completed yet.
pub(crate) fn should_relaunch_after_dock_activate(
    outcome: AsyncRestoreOutcome,
    is_single_instance_tool: bool,
    foreground_matches_target: bool,
) -> bool {
    match outcome {
        AsyncRestoreOutcome::Failed => true,
        AsyncRestoreOutcome::Pending => false,
        AsyncRestoreOutcome::Restored => is_single_instance_tool && !foreground_matches_target,
    }
}

static DEFERRED_ACTIVATE_GEN: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ForegroundSwitchAction {
    SwitchNow,
    DeferOffThread,
    Skip,
}

pub(crate) fn decide_foreground_switch_action(
    outcome: AsyncRestoreOutcome,
    was_iconic: bool,
    is_iconic_now: bool,
) -> ForegroundSwitchAction {
    if outcome == AsyncRestoreOutcome::Pending {
        ForegroundSwitchAction::DeferOffThread
    } else if should_call_switch_to_this_window(was_iconic, is_iconic_now) {
        ForegroundSwitchAction::SwitchNow
    } else {
        ForegroundSwitchAction::Skip
    }
}

fn current_last_input_tick() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe { GetLastInputInfo(&mut info).as_bool().then_some(info.dwTime) }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn should_run_deferred_activate(
    current_gen: u64,
    expected_gen: u64,
    still_valid: bool,
    is_hung: bool,
    is_iconic_now: bool,
    is_visible_now: bool,
    is_hidden_restore: bool,
    current_fg: isize,
    initial_fg: isize,
    target_hwnd: isize,
    current_input_tick: Option<u32>,
    initial_input_tick: Option<u32>,
) -> bool {
    current_gen == expected_gen
        && still_valid
        && !is_hung
        && !is_iconic_now
        && (!is_hidden_restore || is_visible_now)
        && current_fg != target_hwnd
        && current_fg == initial_fg
        && current_input_tick == initial_input_tick
}

fn spawn_deferred_switch_to_window(
    raw_hwnd: isize,
    fg_pid: Option<u32>,
    is_hidden_restore: bool,
    expected_gen: u64,
    initial_fg: isize,
    initial_input_tick: Option<u32>,
) {
    let _ = std::thread::Builder::new()
        .name("chalzdock-deferred-activate".to_owned())
        .spawn(move || {
            let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
            let deadline = Instant::now() + Duration::from_millis(250);
            while Instant::now() < deadline {
                if DEFERRED_ACTIVATE_GEN.load(std::sync::atomic::Ordering::Acquire) != expected_gen
                {
                    return;
                }
                if current_last_input_tick() != initial_input_tick {
                    return;
                }
                let ready = unsafe {
                    if !IsWindow(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool() {
                        return;
                    }
                    let fg = GetForegroundWindow().0 as isize;
                    if fg != initial_fg && fg != raw_hwnd {
                        return;
                    }
                    !IsIconic(hwnd).as_bool()
                        && (!is_hidden_restore || IsWindowVisible(hwnd).as_bool())
                };
                if ready {
                    unsafe {
                        let current_gen =
                            DEFERRED_ACTIVATE_GEN.load(std::sync::atomic::Ordering::Acquire);
                        let current_fg = GetForegroundWindow().0 as isize;
                        if should_run_deferred_activate(
                            current_gen,
                            expected_gen,
                            IsWindow(hwnd).as_bool(),
                            IsHungAppWindow(hwnd).as_bool(),
                            IsIconic(hwnd).as_bool(),
                            IsWindowVisible(hwnd).as_bool(),
                            is_hidden_restore,
                            current_fg,
                            initial_fg,
                            raw_hwnd,
                            current_last_input_tick(),
                            initial_input_tick,
                        ) {
                            if let Some(pid) = fg_pid {
                                let _ = AllowSetForegroundWindow(pid);
                            }
                            SwitchToThisWindow(hwnd, true);
                            let _ = BringWindowToTop(hwnd);
                            let _ = SetForegroundWindow(hwnd);
                        }
                    }
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
}

/// Restores (if hidden or minimized) and activates a top-level window while preserving its
/// maximized placement without blocking on hung foreign windows.
pub(crate) unsafe fn restore_and_activate_window(
    hwnd: HWND,
    allow_fg_pid: Option<u32>,
    is_hidden_restore: bool,
) -> AsyncRestoreOutcome {
    let activate_gen = DEFERRED_ACTIVATE_GEN
        .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
        .wrapping_add(1);
    if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool() {
        return AsyncRestoreOutcome::Failed;
    }
    let initial_fg = GetForegroundWindow().0 as isize;
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    let placement_flags = if GetWindowPlacement(hwnd, &mut wp).is_ok() {
        wp.flags.0
    } else {
        0
    };
    let was_iconic = IsIconic(hwnd).as_bool();
    let is_zoomed = IsZoomed(hwnd).as_bool();
    let restore_cmd = restore_show_cmd_for_placement(was_iconic, placement_flags, is_zoomed);

    let mut show_async_queued = true;
    let mut needs_verify = false;
    if is_hidden_restore && !IsWindowVisible(hwnd).as_bool() && !was_iconic {
        show_async_queued =
            ShowWindowAsync(hwnd, if is_zoomed { SW_SHOWMAXIMIZED } else { SW_SHOW }).as_bool();
        needs_verify = true;
    }
    if was_iconic {
        show_async_queued = ShowWindowAsync(hwnd, restore_cmd).as_bool();
        needs_verify = true;
    }

    // Keep synchronous UI-thread verification <= 15ms (< 1 frame at 60 Hz); slow apps finish
    // their foreground switch off-thread via `spawn_deferred_switch_to_window`.
    let verified = if needs_verify && show_async_queued {
        poll_until_bounded(
            Duration::from_millis(15),
            Duration::from_millis(5),
            || !IsWindow(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool(),
            || {
                !IsIconic(hwnd).as_bool()
                    && (!is_hidden_restore || IsWindowVisible(hwnd).as_bool())
            },
        )
    } else {
        !needs_verify
    };

    let still_valid = IsWindow(hwnd).as_bool();
    let is_hung = still_valid && IsHungAppWindow(hwnd).as_bool();
    let outcome = classify_async_restore(verified, show_async_queued, still_valid, is_hung);

    if still_valid && !is_hung {
        let mut win_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut win_pid));
        let fg_pid = resolve_allow_foreground_pid(win_pid, allow_fg_pid);
        if let Some(pid) = fg_pid {
            let _ = AllowSetForegroundWindow(pid);
        }

        let iconic_now = IsIconic(hwnd).as_bool();
        match decide_foreground_switch_action(outcome, was_iconic, iconic_now) {
            ForegroundSwitchAction::SwitchNow => {
                SwitchToThisWindow(hwnd, true);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
            ForegroundSwitchAction::DeferOffThread => {
                spawn_deferred_switch_to_window(
                    hwnd.0 as isize,
                    fg_pid,
                    is_hidden_restore,
                    activate_gen,
                    initial_fg,
                    current_last_input_tick(),
                );
            }
            ForegroundSwitchAction::Skip => {
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    outcome
}

fn restore_hidden_window_validated(
    hwnd: HWND,
    matches_expected: impl FnOnce(&str, Option<&str>, Option<&str>) -> bool,
) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let is_valid = IsWindow(hwnd).as_bool();
        let mut pid = 0u32;
        if is_valid {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        let own_pid = std::process::id();
        let identity = if is_valid && pid != 0 && pid != own_pid {
            let cls = window_class_name(hwnd);
            window_identity(hwnd, pid, &cls).map(|(exe_path, aumid)| {
                let family = aumid
                    .as_deref()
                    .and_then(|id| id.split_once('!'))
                    .map(|(f, _)| f.to_ascii_lowercase())
                    .or_else(|| extract_package_family(&exe_path));
                (exe_path, family, aumid)
            })
        } else {
            None
        };
        let was_visible = is_valid && IsWindowVisible(hwnd).as_bool();

        let restore_outcome = std::cell::Cell::new(AsyncRestoreOutcome::Failed);
        restore_hidden_window_with(
            is_valid,
            pid,
            own_pid,
            identity,
            was_visible,
            matches_expected,
            || is_hwnd_eligible_hidden_main_window(hwnd),
            |target_pid| {
                restore_outcome.set(restore_and_activate_window(hwnd, Some(target_pid), true));
            },
            || !should_fallback_to_launch_after_restore(restore_outcome.get()),
        )
    }
}

pub(crate) fn restore_hidden_window_for_exe(hwnd: HWND, expected_exe_path: &str) -> bool {
    let expected = expected_exe_path.trim();
    if expected.is_empty() {
        return false;
    }
    restore_hidden_window_validated(hwnd, |exe_path, _, _| {
        exe_path.eq_ignore_ascii_case(expected)
    })
}

fn restore_hidden_main_window(hwnd: HWND, item: &DockAppItem) -> bool {
    restore_hidden_window_validated(hwnd, |exe_path, family, aumid| {
        let lower_exe = exe_path.to_ascii_lowercase();
        let win_file = Path::new(&lower_exe)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let candidate = RunningWindow {
            hwnd,
            title: String::new(),
            exe_path: lower_exe,
            package_family: family.map(str::to_owned),
            aumid: aumid.map(str::to_owned),
            is_active: false,
        };
        matching_pin_index_strict_hidden(std::slice::from_ref(item), &candidate, &win_file)
            == Some(0)
    })
}

pub fn activate_or_launch(item: &DockAppItem) {
    let live_visible = item
        .hwnds
        .iter()
        .copied()
        .find(|&h| unsafe { IsWindow(h).as_bool() && IsWindowVisible(h).as_bool() });

    let mut candidate_hidden: Vec<HWND> = Vec::new();
    if live_visible.is_none() {
        for &h in &item.hidden_hwnds {
            if unsafe { IsWindow(h).as_bool() } && !candidate_hidden.contains(&h) {
                candidate_hidden.push(h);
            }
        }
        // Handle sub-second close-to-tray race before the periodic dock poll refreshes.
        for &h in &item.hwnds {
            if unsafe { IsWindow(h).as_bool() && !IsWindowVisible(h).as_bool() }
                && !candidate_hidden.contains(&h)
            {
                candidate_hidden.push(h);
            }
        }
    }

    let tray_target = if live_visible.is_none() {
        find_live_tray_target_for_dock_item(item)
    } else {
        None
    };

    match decide_dock_activation(
        live_visible.map(|h| h.0 as isize),
        tray_target,
        candidate_hidden.first().map(|h| h.0 as isize),
    ) {
        DockActivationPlan::FocusOrToggleVisible(raw) => {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            unsafe {
                let was_iconic = IsIconic(hwnd).as_bool();
                if item.is_active && !was_iconic {
                    if !IsHungAppWindow(hwnd).as_bool() {
                        let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
                    }
                    return;
                }
                let outcome = restore_and_activate_window(hwnd, None, false);

                // If UIPI blocked restoring or foregrounding an elevated single-instance window
                // (e.g. Task Manager), re-invoking its executable through Shell wakes it cleanly.
                // Pending async restores on slow non-hung apps must not spawn duplicate instances.
                let is_single_instance_tool = item.exe_path.ends_with("taskmgr.exe")
                    || item.exe_path.ends_with("perfmon.exe");
                let fg_matches = GetForegroundWindow() == hwnd;
                if should_relaunch_after_dock_activate(outcome, is_single_instance_tool, fg_matches)
                    && !item.launch_target.is_empty()
                {
                    let _ = launch_dock_item(item);
                }
            }
        }
        DockActivationPlan::WakeTrayThenFallbackHidden {
            tray_exe_path,
            target,
            ..
        } => {
            let mut pt = POINT::default();
            let _ = unsafe { GetCursorPos(&mut pt) };
            if invoke_native_tray_activate(&target, &tray_exe_path, pt.x, pt.y) {
                let candidate_raw: Vec<isize> =
                    candidate_hidden.iter().map(|h| h.0 as isize).collect();
                let item_id = item.id.clone();
                let item_name = item.name.clone();
                let item_launch = item.launch_target.clone();
                let item_exe = item.exe_path.clone();
                let item_pkg = item.package_family.clone();
                let dedup_key = if !tray_exe_path.is_empty() {
                    tray_exe_path.clone()
                } else {
                    item_id.clone()
                };
                spawn_post_tray_wake_check(&dedup_key, move || {
                    let shadow_item = DockAppItem {
                        id: item_id,
                        name: item_name,
                        launch_target: item_launch,
                        exe_path: item_exe,
                        package_family: item_pkg,
                        is_pinned: true,
                        is_running: true,
                        is_active: false,
                        hwnds: Vec::new(),
                        window_titles: Vec::new(),
                        hidden_hwnds: Vec::new(),
                        is_tray_resident: true,
                        icon: None,
                    };
                    let _ = resolve_post_tray_activate_fallback(
                        || has_visible_window_for_item_or_exe(&shadow_item, &tray_exe_path),
                        || foreground_window_matches_item_or_exe(&shadow_item, &tray_exe_path),
                        || {
                            candidate_raw.iter().copied().any(|raw| {
                                let h = HWND(raw as *mut std::ffi::c_void);
                                restore_hidden_main_window(h, &shadow_item)
                                    || restore_hidden_window_for_exe(h, &tray_exe_path)
                            })
                        },
                        || {
                            let _ = launch_dock_item(&shadow_item);
                        },
                    );
                });
                return;
            }
            for hwnd in candidate_hidden {
                if restore_hidden_main_window(hwnd, item) {
                    return;
                }
            }
            let _ = launch_dock_item(item);
        }
        DockActivationPlan::RestoreHiddenWindow(_) => {
            for hwnd in candidate_hidden {
                if restore_hidden_main_window(hwnd, item) {
                    return;
                }
            }
            let _ = launch_dock_item(item);
        }
        DockActivationPlan::LaunchNew => {
            let _ = launch_dock_item(item);
        }
    }
}

pub fn focus_window(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = restore_and_activate_window(hwnd, None, false);
    }
}

pub fn close_app_windows(item: &DockAppItem) {
    unsafe {
        for &hwnd in &item.hwnds {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn is_uri_or_shell_target(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    lower.starts_with("shell:")
        || lower.starts_with("ms-")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
}

fn working_dir_for_target(target: &str) -> Option<PathBuf> {
    if is_uri_or_shell_target(target) {
        return None;
    }
    let path = Path::new(target);
    if !path.is_absolute() || is_lnk_path(path) || !path.is_file() {
        return None;
    }
    path.parent()
        .filter(|dir| dir.is_dir())
        .map(Path::to_path_buf)
}

fn sanitize_windows_apps_alias_name(exe_name: &str) -> Option<&str> {
    let trimmed = exe_name.trim();
    if trimmed.is_empty()
        || trimmed.contains(['\\', '/', ':'])
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => Some(trimmed),
        _ => None,
    }
}

fn resolve_windows_apps_execution_alias_in(base_dir: &Path, exe_name: &str) -> Option<PathBuf> {
    let safe_name = sanitize_windows_apps_alias_name(exe_name)?;
    let candidate = base_dir.join(safe_name);
    if candidate.parent() != Some(base_dir) {
        return None;
    }
    // Execution aliases use IO_REPARSE_TAG_APPEXECLINK where symlink_metadata succeeds reliably.
    let exists = candidate.is_file()
        || std::fs::symlink_metadata(&candidate).is_ok_and(|meta| !meta.is_dir());
    exists.then_some(candidate)
}

fn resolve_windows_apps_execution_alias(exe_name: &str) -> Option<PathBuf> {
    let base_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join("Microsoft")
        .join("WindowsApps");
    resolve_windows_apps_execution_alias_in(&base_dir, exe_name)
}

fn activate_apps_folder_aumid(aumid: &str) -> bool {
    if !is_valid_apps_folder_aumid(aumid) {
        return false;
    }
    let _com = ComStaGuard::enter();
    let wide = wide_null(aumid);
    unsafe {
        let Ok(manager): windows::core::Result<IApplicationActivationManager> =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
        else {
            return false;
        };
        manager
            .ActivateApplication(PCWSTR(wide.as_ptr()), PCWSTR::null(), AO_NONE)
            .is_ok()
    }
}

fn shell_execute_open(target: &str, working_dir: Option<&Path>) -> bool {
    let _com = ComStaGuard::enter();
    let file_wide = wide_null(target);
    let dir_wide = working_dir
        .filter(|d| d.is_dir())
        .map(|d| wide_null(&d.to_string_lossy()));
    let lp_directory = dir_wide
        .as_ref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file_wide.as_ptr()),
        lpParameters: PCWSTR::null(),
        lpDirectory: lp_directory,
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let ok = unsafe { ShellExecuteExW(&mut info) }.is_ok() && (info.hInstApp.0 as isize) > 32;
    if ok {
        return true;
    }
    if let Some(aumid) = apps_folder_id(target) {
        return activate_apps_folder_aumid(aumid);
    }
    false
}

fn launch_target_with<F, A, E>(
    target: &str,
    mut resolve_family: F,
    resolve_alias: A,
    mut execute: E,
) -> bool
where
    F: FnMut(&str, Option<&str>) -> Option<String>,
    A: Fn(&str) -> Option<PathBuf>,
    E: FnMut(&str, Option<&Path>) -> bool,
{
    let trimmed = target.trim().trim_matches('"').trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }

    if let Some(aumid) = apps_folder_id(trimmed) {
        if !is_valid_apps_folder_aumid(aumid) {
            return false;
        }
        let normalized = format!("shell:AppsFolder\\{aumid}");
        return execute(&normalized, None);
    }

    let path = Path::new(trimmed);
    if is_windows_apps_path(path) {
        let stem = path.file_stem().and_then(|s| s.to_str());
        if let Some(family) = extract_package_family(trimmed) {
            if let Some(apps_target) = resolve_family(&family, stem) {
                if apps_folder_id(&apps_target).is_some_and(is_valid_apps_folder_aumid)
                    && execute(&apps_target, None)
                {
                    return true;
                }
            }
        }
        if let Some(exe_name) = path.file_name().and_then(|s| s.to_str()) {
            if let Some(alias) = resolve_alias(exe_name) {
                let alias_str = alias.to_string_lossy();
                if execute(&alias_str, alias.parent()) {
                    return true;
                }
                if alias_str.eq_ignore_ascii_case(trimmed) {
                    return false;
                }
            }
        }
        let wd = working_dir_for_target(trimmed);
        return execute(trimmed, wd.as_deref());
    }

    if is_lnk_path(path) && path.is_file() {
        let resolved = resolve_lnk_target_path(path);
        let points_to_win_apps = resolved
            .as_deref()
            .is_some_and(|p| is_windows_apps_path(Path::new(p)));
        if points_to_win_apps || resolved.is_none() {
            if let Some(aumid) = resolve_lnk_packaged_aumid(path) {
                let apps_target = format!("shell:AppsFolder\\{aumid}");
                if execute(&apps_target, None) {
                    return true;
                }
            }
            if points_to_win_apps {
                if let Some(ref resolved_path) = resolved {
                    if let Some(family) = extract_package_family(resolved_path) {
                        let stem = Path::new(resolved_path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .or_else(|| path.file_stem().and_then(|s| s.to_str()));
                        if let Some(apps_target) = resolve_family(&family, stem) {
                            if apps_folder_id(&apps_target)
                                .is_some_and(is_valid_apps_folder_aumid)
                                && execute(&apps_target, None)
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
    }

    let wd = working_dir_for_target(trimmed);
    execute(trimmed, wd.as_deref())
}

pub fn launch_target(target: &str) -> bool {
    launch_target_with(
        target,
        resolve_apps_folder_target_for_family,
        resolve_windows_apps_execution_alias,
        shell_execute_open,
    )
}

fn launch_dock_item_with<F, A, E>(
    item: &DockAppItem,
    mut resolve_family: F,
    resolve_alias: A,
    mut execute: E,
) -> bool
where
    F: FnMut(&str, Option<&str>) -> Option<String>,
    A: Fn(&str) -> Option<PathBuf>,
    E: FnMut(&str, Option<&Path>) -> bool,
{
    let primary = item.launch_target.trim();
    if !primary.is_empty()
        && launch_target_with(primary, &mut resolve_family, &resolve_alias, &mut execute)
    {
        return true;
    }

    let preferred = (!item.name.trim().is_empty())
        .then_some(item.name.trim())
        .or_else(|| {
            Path::new(&item.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
        })
        .or_else(|| Path::new(primary).file_stem().and_then(|s| s.to_str()));

    let explicit_family = item
        .package_family
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .or_else(|| extract_package_family(primary))
        .or_else(|| extract_package_family(&item.exe_path));

    if let Some(ref family) = explicit_family {
        if let Some(apps_target) = resolve_family(family, preferred) {
            if !apps_target.eq_ignore_ascii_case(primary)
                && launch_target_with(
                    &apps_target,
                    &mut resolve_family,
                    &resolve_alias,
                    &mut execute,
                )
            {
                return true;
            }
        }
    }

    if explicit_family.is_none() {
        let exe = item.exe_path.trim();
        if !exe.is_empty()
            && !is_application_frame_host(exe)
            && !is_windows_apps_path(Path::new(exe))
            && !exe.eq_ignore_ascii_case(primary)
            && Path::new(exe).exists()
            && launch_target_with(exe, &mut resolve_family, &resolve_alias, &mut execute)
        {
            return true;
        }
    }

    false
}

pub fn launch_dock_item(item: &DockAppItem) -> bool {
    launch_dock_item_with(
        item,
        resolve_apps_folder_target_for_family,
        resolve_windows_apps_execution_alias,
        shell_execute_open,
    )
}

/// Resolved elevation launch descriptor preserving shortcut arguments and working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElevationTarget {
    pub file: PathBuf,
    pub arguments: Option<String>,
    pub working_dir: Option<PathBuf>,
}

struct ComStaGuard(bool);

impl ComStaGuard {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LnkLaunchInfo {
    target_path: PathBuf,
    arguments: Option<String>,
    working_dir: Option<PathBuf>,
}

fn resolve_lnk_launch_info(path: &Path) -> Option<LnkLaunchInfo> {
    let _com = ComStaGuard::enter();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut path_buf = [0u16; 1024];
        link.GetPath(&mut path_buf, std::ptr::null_mut(), 0).ok()?;
        let path_len = path_buf.iter().position(|&c| c == 0).unwrap_or(0);
        if path_len == 0 {
            return None;
        }
        let target_str = String::from_utf16_lossy(&path_buf[..path_len]);
        let target_path = PathBuf::from(target_str.trim());
        if !target_path.is_absolute() {
            return None;
        }

        let mut args_buf = [0u16; 2048];
        let arguments = if link.GetArguments(&mut args_buf).is_ok() {
            let len = args_buf.iter().position(|&c| c == 0).unwrap_or(0);
            let s = String::from_utf16_lossy(&args_buf[..len]);
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        } else {
            None
        };

        let mut dir_buf = [0u16; 1024];
        let working_dir = if link.GetWorkingDirectory(&mut dir_buf).is_ok() {
            let len = dir_buf.iter().position(|&c| c == 0).unwrap_or(0);
            let s = String::from_utf16_lossy(&dir_buf[..len]);
            let trimmed = s.trim();
            let dir = PathBuf::from(trimmed);
            (!trimmed.is_empty() && dir.is_absolute() && dir.is_dir()).then_some(dir)
        } else {
            None
        };

        Some(LnkLaunchInfo {
            target_path,
            arguments,
            working_dir,
        })
    }
}

fn is_lnk_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

fn parse_absolute_existing_non_store_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("shell:")
        || lower.starts_with("ms-")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
    {
        return None;
    }
    let path = PathBuf::from(trimmed);
    if path.is_absolute() && !is_windows_apps_path(&path) && path.exists() {
        Some(path)
    } else {
        None
    }
}

/// Returns true when a path resides inside the ACL-protected WindowsApps Store directory.
pub fn is_windows_apps_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    lower.contains(r"\windowsapps\")
}

/// Resolves a real on-disk file path to reveal in Explorer (`/select`) for a Dock item.
/// Separate from elevation: reveals the on-disk executable or shortcut target while rejecting
/// Store/UWP/URI targets and `WindowsApps` paths.
pub fn resolve_reveal_file_path(item: &DockAppItem) -> Option<PathBuf> {
    if item.package_family.is_some() {
        return None;
    }
    if let Some(exe) = parse_absolute_existing_non_store_path(&item.exe_path) {
        if exe.is_file() {
            return Some(exe);
        }
    }
    if let Some(target) = parse_absolute_existing_non_store_path(&item.launch_target) {
        if is_lnk_path(&target) {
            if let Some(info) = resolve_lnk_launch_info(&target) {
                if is_windows_apps_path(&info.target_path) {
                    return None;
                }
                if info.target_path.exists() {
                    return Some(info.target_path);
                }
            }
            return target.is_file().then_some(target);
        }
        return Some(target);
    }
    None
}

/// Returns true when `path` is a direct on-disk executable file that can safely be elevated
/// with Windows `"runas"`. Shortcuts (`.lnk`) must first be resolved via [`resolve_elevation_target`]
/// so target validity, arguments, and working directory are verified and preserved.
pub fn can_elevate_path(path: &Path) -> bool {
    if is_windows_apps_path(path) || !path.is_file() {
        return false;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("exe" | "bat" | "cmd" | "msc" | "msi")
    )
}

/// Resolves a verified elevation target for "Run as Administrator".
/// Prefers `launch_target` over `exe_path` so `.lnk` shortcuts (e.g. Electron/Discord
/// `Update.exe --processStart Discord.exe`) keep their arguments and working directory.
/// Returns `None` for Store/UWP/URI items, shortcuts pointing to unsupported/Store targets,
/// or non-executable files.
pub fn resolve_elevation_target(item: &DockAppItem) -> Option<ElevationTarget> {
    if item.package_family.is_some() {
        return None;
    }

    let raw_launch = item.launch_target.trim();
    if !raw_launch.is_empty() {
        let path = parse_absolute_existing_non_store_path(raw_launch)?;
        if is_lnk_path(&path) {
            let info = resolve_lnk_launch_info(&path)?;
            if !can_elevate_path(&info.target_path) {
                return None;
            }
            return Some(ElevationTarget {
                file: info.target_path,
                arguments: info.arguments,
                working_dir: info.working_dir,
            });
        }
        if !can_elevate_path(&path) {
            return None;
        }
        return Some(ElevationTarget {
            file: path,
            arguments: None,
            working_dir: None,
        });
    }

    let exe = parse_absolute_existing_non_store_path(&item.exe_path)?;
    if !can_elevate_path(&exe) {
        return None;
    }
    Some(ElevationTarget {
        file: exe,
        arguments: None,
        working_dir: None,
    })
}

/// Opens Windows File Explorer with the given file highlighted (`/select`).
pub fn open_file_location(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    let s = path.to_string_lossy();
    if s.contains('"') || s.contains('\0') || s.contains('\n') || s.contains('\r') {
        return false;
    }
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{s}\""))
        .spawn()
        .is_ok()
}

/// Launches a verified desktop target with Windows native UAC elevation (`runas`),
/// preserving shortcut arguments and working directory with a single invocation (no retry).
pub fn run_as_administrator(target: &ElevationTarget) -> bool {
    if !can_elevate_path(&target.file) {
        return false;
    }
    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = target
        .file
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let params_buf: Option<Vec<u16>> = target.arguments.as_deref().map(|args| {
        args.encode_utf16().chain(std::iter::once(0)).collect()
    });
    let dir_buf: Option<Vec<u16>> = target
        .working_dir
        .as_deref()
        .filter(|d| d.is_dir())
        .map(|d| {
            d.as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect()
        });
    let params = params_buf
        .as_ref()
        .map_or(PCWSTR::null(), |b| PCWSTR(b.as_ptr()));
    let dir = dir_buf
        .as_ref()
        .map_or(PCWSTR::null(), |b| PCWSTR(b.as_ptr()));
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            params,
            dir,
            SW_SHOWNORMAL,
        )
    };
    (res.0 as isize) > 32
}

use std::os::windows::process::CommandExt;

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_lnk(
        lnk_path: &Path,
        target: &Path,
        args: Option<&str>,
        working_dir: Option<&Path>,
    ) {
        let _com = ComStaGuard::enter();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let target_w: Vec<u16> = target
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            link.SetPath(PCWSTR(target_w.as_ptr())).unwrap();
            if let Some(a) = args {
                let args_w: Vec<u16> = a.encode_utf16().chain(std::iter::once(0)).collect();
                link.SetArguments(PCWSTR(args_w.as_ptr())).unwrap();
            }
            if let Some(d) = working_dir {
                let dir_w: Vec<u16> = d
                    .to_string_lossy()
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr())).unwrap();
            }
            let pf: IPersistFile = link.cast().unwrap();
            let lnk_w: Vec<u16> = lnk_path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            pf.Save(PCWSTR(lnk_w.as_ptr()), true).unwrap();
        }
    }

    fn make_test_item(launch_target: String, exe_path: String, pkg: Option<String>) -> DockAppItem {
        DockAppItem {
            id: "test:app".into(),
            name: "Discord".into(),
            launch_target,
            exe_path,
            package_family: pkg,
            is_pinned: true,
            is_running: true,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        }
    }

    #[test]
    fn elevation_prefers_lnk_preserving_args_and_workdir_and_separates_reveal() {
        let root = std::env::temp_dir().join(format!(
            "chalzdock_elev_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let work_dir = root.join("app-1.0");
        std::fs::create_dir_all(&work_dir).unwrap();

        let update_exe = root.join("Update.exe");
        std::fs::write(&update_exe, b"MZ").unwrap();
        let discord_lnk = root.join("Discord.lnk");
        create_test_lnk(
            &discord_lnk,
            &update_exe,
            Some("--processStart Discord.exe"),
            Some(&work_dir),
        );

        let item = make_test_item(
            discord_lnk.to_string_lossy().to_string(),
            update_exe.to_string_lossy().to_string(),
            None,
        );

        let elev = resolve_elevation_target(&item).expect("valid .lnk should resolve elevation");
        assert_eq!(
            std::fs::canonicalize(&elev.file).unwrap(),
            std::fs::canonicalize(&update_exe).unwrap()
        );
        assert_eq!(elev.arguments.as_deref(), Some("--processStart Discord.exe"));
        assert_eq!(
            elev.working_dir
                .as_ref()
                .map(|d| std::fs::canonicalize(d).unwrap()),
            Some(std::fs::canonicalize(&work_dir).unwrap())
        );

        let reveal = resolve_reveal_file_path(&item).expect("reveal should resolve on-disk exe");
        assert_eq!(reveal, update_exe);

        // Unsupported shortcut target (.txt) disables elevation while reveal remains available
        let readme = root.join("readme.txt");
        std::fs::write(&readme, b"hello").unwrap();
        let bad_lnk = root.join("Readme.lnk");
        create_test_lnk(&bad_lnk, &readme, None, None);
        let bad_item = make_test_item(
            bad_lnk.to_string_lossy().to_string(),
            update_exe.to_string_lossy().to_string(),
            None,
        );
        assert_eq!(resolve_elevation_target(&bad_item), None);
        assert_eq!(resolve_reveal_file_path(&bad_item), Some(update_exe.clone()));

        // Store / UWP & shell:AppsFolder items disable both reveal and elevation
        let store_item = make_test_item(
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
            update_exe.to_string_lossy().to_string(),
            Some("spotifyab.spotifymusic_zpdnekdrzrea0".into()),
        );
        assert_eq!(resolve_elevation_target(&store_item), None);
        assert_eq!(resolve_reveal_file_path(&store_item), None);

        let uri_item = make_test_item(
            r"shell:AppsFolder\SomeApp!App".into(),
            update_exe.to_string_lossy().to_string(),
            None,
        );
        assert_eq!(resolve_elevation_target(&uri_item), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_store_package_family_for_spotify_and_chatgpt() {
        let p = r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.80.1_x64__zpdnekdrzrea0\Spotify.exe";
        assert_eq!(
            extract_package_family(p).as_deref(),
            Some("spotifyab.spotifymusic_zpdnekdrzrea0")
        );
        let c = r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
        assert_eq!(
            extract_package_family(c).as_deref(),
            Some("openai.codex_2p2nqsd0c76g0")
        );
    }

    fn dummy_pinned(id: &str) -> DockAppItem {
        DockAppItem {
            id: id.to_string(),
            name: id.to_string(),
            launch_target: String::new(),
            exe_path: String::new(),
            package_family: None,
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        }
    }

    fn test_window(exe: &str, family: Option<&str>, aumid: Option<&str>) -> RunningWindow {
        RunningWindow {
            hwnd: HWND::default(),
            title: "Test window".into(),
            exe_path: exe.into(),
            package_family: family.map(str::to_owned),
            aumid: aumid.map(str::to_owned),
            is_active: true,
        }
    }

    #[test]
    fn windows_with_a_shared_executable_get_a_separate_running_item() {
        let exe = r"C:\PowerShell\pwsh.exe";
        let mut first = dummy_pinned("pin:profile-a");
        first.exe_path = exe.into();
        let mut second = dummy_pinned("pin:profile-b");
        second.exe_path = exe.to_ascii_lowercase();
        let window = test_window(exe, None, None);
        let mut cache = HashMap::from([(exe.to_ascii_lowercase(), CachedIcon::failed_at(Instant::now()))]);

        let items = merge_dock_items(&[first, second], &[window], &mut cache);

        assert_eq!(items.len(), 3);
        assert!(items[..2].iter().all(|item| item.hwnds.is_empty()));
        assert!(!items[2].is_pinned);
        assert!(items[2].is_running);
    }

    #[test]
    fn exact_aumid_or_executable_disambiguates_pins_in_the_same_package() {
        let family = "Microsoft.Xbox_example";
        let exe = r"C:\Xbox\xbox.exe";
        let mut first = dummy_pinned("pin:xbox-home");
        first.launch_target = format!("shell:AppsFolder\\{family}!Home");
        first.package_family = Some(family.into());
        first.exe_path = exe.into();
        let mut second = dummy_pinned("pin:xbox-companion");
        second.launch_target = format!("shell:AppsFolder\\{family}!Companion");
        second.package_family = Some(family.into());
        let pins = [first, second];

        let identified = test_window(exe, Some(family), Some("microsoft.xbox_example!companion"));
        let exe_only = test_window(exe, Some(family), None);
        let family_only = test_window(r"C:\Xbox\host.exe", Some(family), None);
        let foreign = test_window(exe, Some(family), Some("microsoft.xbox_example!Different"));

        assert_eq!(matching_pin_index(&pins, &identified, "xbox.exe"), Some(1));
        assert_eq!(matching_pin_index(&pins, &exe_only, "xbox.exe"), Some(0));
        assert_eq!(matching_pin_index(&pins, &family_only, "host.exe"), None);
        assert_eq!(matching_pin_index(&pins, &foreign, "xbox.exe"), None);
    }

    #[test]
    fn reloading_empty_pins_keeps_the_dock_empty_and_imports_only_on_missing_store() {
        let store = std::env::temp_dir().join(format!(
            "chalzdock_empty_pins_test_{}.json", std::process::id()
        ));
        assert!(!store.exists());
        let imported = load_pinned_apps_from(&store, || vec![dummy_pinned("pin:default")]);
        assert_eq!(imported.len(), 1);

        save_pinned_records_atomic(&store, &[]).unwrap();
        let reloaded = load_pinned_apps_from(&store, || panic!("must keep the saved empty dock"));
        assert!(reloaded.is_empty());

        std::fs::write(&store, b"invalid-json").unwrap();
        let invalid = load_pinned_apps_from(&store, || panic!("must leave the saved store intact"));
        assert!(invalid.is_empty());
        assert_eq!(std::fs::read(&store).unwrap(), b"invalid-json");
        std::fs::remove_file(store).unwrap();
    }

    #[test]
    fn reorders_pinned_apps_left_right_noop_and_unknown() {
        let mut pinned = vec![
            dummy_pinned("pin:a"),
            dummy_pinned("pin:b"),
            dummy_pinned("pin:c"),
            dummy_pinned("pin:d"),
        ];

        // Move right (0 -> 2)
        assert!(reorder_pinned_app(&mut pinned, "pin:a", 2));
        let ids: Vec<&str> = pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["pin:b", "pin:c", "pin:a", "pin:d"]);

        // Move left (3 -> 0)
        assert!(reorder_pinned_app(&mut pinned, "pin:d", 0));
        let ids: Vec<&str> = pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["pin:d", "pin:b", "pin:c", "pin:a"]);

        // Clamp out-of-bounds target index to last slot
        assert!(reorder_pinned_app(&mut pinned, "pin:b", 99));
        let ids: Vec<&str> = pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["pin:d", "pin:c", "pin:a", "pin:b"]);

        // No-op when moving to current index
        assert!(!reorder_pinned_app(&mut pinned, "pin:c", 1));
        let ids: Vec<&str> = pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["pin:d", "pin:c", "pin:a", "pin:b"]);

        // Unknown id returns false without changing order
        assert!(!reorder_pinned_app(&mut pinned, "pin:missing", 0));
        let ids: Vec<&str> = pinned.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, vec!["pin:d", "pin:c", "pin:a", "pin:b"]);

        // Empty list returns false
        let mut empty: Vec<DockAppItem> = Vec::new();
        assert!(!reorder_pinned_app(&mut empty, "pin:a", 0));
    }

    #[test]
    fn save_pinned_records_atomic_overwrites_cleanly_and_preserves_target_on_rename_failure() {
        let base = std::env::temp_dir().join(format!(
            "chalzdock_atomic_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp test dir");

        let file_path = base.join("pinned.json");
        let tmp_path = file_path.with_extension("json.tmp");
        let rec1 = vec![PinnedRecord {
            id: "pin:one".into(),
            name: "One".into(),
            launch_target: "one.exe".into(),
            exe_path: "one.exe".into(),
            package_family: None,
        }];
        let rec2 = vec![PinnedRecord {
            id: "pin:two".into(),
            name: "Two".into(),
            launch_target: "two.exe".into(),
            exe_path: "two.exe".into(),
            package_family: None,
        }];

        // Normal atomic write & overwrite
        save_pinned_records_atomic(&file_path, &rec1).expect("initial write");
        assert!(!tmp_path.exists());
        save_pinned_records_atomic(&file_path, &rec2).expect("atomic overwrite");
        assert!(!tmp_path.exists());
        let saved: Vec<PinnedRecord> =
            serde_json::from_str(&std::fs::read_to_string(&file_path).expect("read saved"))
                .expect("parse saved");
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, "pin:two");

        // Failed rename (target is an existing directory): preserves target untouched & cleans up .tmp
        let dir_target = base.join("blocked.json");
        let dir_tmp = dir_target.with_extension("json.tmp");
        std::fs::create_dir_all(&dir_target).expect("create blocking dir");
        let sentinel = dir_target.join("keep.txt");
        std::fs::write(&sentinel, "precious").expect("write sentinel");

        assert!(save_pinned_records_atomic(&dir_target, &rec1).is_err());
        assert!(dir_target.is_dir(), "existing target must not be deleted");
        assert_eq!(
            std::fs::read_to_string(&sentinel).expect("sentinel preserved"),
            "precious"
        );
        assert!(!dir_tmp.exists(), ".tmp file must be cleaned up on failure");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn uwp_launch_target_and_cache_keys_prefer_apps_folder_and_stay_distinct() {
        let host_exe = r"c:\windows\system32\applicationframehost.exe";
        let settings_aumid = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
        let media_aumid = "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic";

        let settings = RunningWindow {
            hwnd: HWND(0x101 as *mut std::ffi::c_void),
            title: "Settings".into(),
            exe_path: host_exe.into(),
            package_family: Some("windows.immersivecontrolpanel_cw5n1h2txyewy".into()),
            aumid: Some(settings_aumid.into()),
            is_active: true,
        };
        let media = RunningWindow {
            hwnd: HWND(0x202 as *mut std::ffi::c_void),
            title: "Media Player".into(),
            exe_path: host_exe.into(),
            package_family: Some("microsoft.zunemusic_8wekyb3d8bbwe".into()),
            aumid: Some(media_aumid.into()),
            is_active: false,
        };

        assert_eq!(
            running_window_launch_target(&settings),
            format!("shell:AppsFolder\\{settings_aumid}")
        );
        assert_eq!(
            running_window_launch_target(&media),
            format!("shell:AppsFolder\\{media_aumid}")
        );

        let k_settings = running_window_icon_cache_key(&settings);
        let k_media = running_window_icon_cache_key(&media);
        assert_ne!(k_settings, k_media);
        assert!(k_settings.starts_with("shell:AppsFolder\\"));
        assert!(k_media.starts_with("shell:AppsFolder\\"));
        assert!(!k_settings.contains("applicationframehost"));
        assert!(!k_media.contains("applicationframehost"));

        // Pre-seed cache with distinct synthetic icons so merge_dock_items never hits Windows Shell
        let icon_settings = RawIcon {
            width: 1,
            height: 1,
            bgra: vec![10, 20, 30, 255],
        };
        let icon_media = RawIcon {
            width: 1,
            height: 1,
            bgra: vec![90, 80, 70, 255],
        };
        let mut cache = HashMap::from([
            (k_settings.clone(), CachedIcon::ready(icon_settings)),
            (k_media.clone(), CachedIcon::ready(icon_media)),
        ]);

        let merged = merge_dock_items(&[], &[settings, media], &mut cache);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "Settings");
        assert_eq!(merged[0].launch_target, format!("shell:AppsFolder\\{settings_aumid}"));
        assert_eq!(merged[0].icon.as_ref().unwrap().bgra, vec![10, 20, 30, 255]);
        assert_eq!(merged[1].name, "Media Player");
        assert_eq!(merged[1].launch_target, format!("shell:AppsFolder\\{media_aumid}"));
        assert_eq!(merged[1].icon.as_ref().unwrap().bgra, vec![90, 80, 70, 255]);

        // Even without AUMID/package_family, two ApplicationFrameHost windows stay distinct in cache & dock
        let raw_a = RunningWindow {
            hwnd: HWND(0x303 as *mut std::ffi::c_void),
            title: "Photos".into(),
            exe_path: host_exe.into(),
            package_family: None,
            aumid: None,
            is_active: false,
        };
        let raw_b = RunningWindow {
            hwnd: HWND(0x404 as *mut std::ffi::c_void),
            title: "Clock".into(),
            exe_path: host_exe.into(),
            package_family: None,
            aumid: None,
            is_active: false,
        };
        let ka = running_window_icon_cache_key(&raw_a);
        let kb = running_window_icon_cache_key(&raw_b);
        assert_ne!(ka, kb);
        assert!(!ka.contains("applicationframehost"));
        assert!(!kb.contains("applicationframehost"));
        let now = Instant::now();
        cache.insert(ka, CachedIcon::failed_at(now));
        cache.insert(kb, CachedIcon::failed_at(now));
        let merged_raw = merge_dock_items(&[], &[raw_a, raw_b], &mut cache);
        assert_eq!(merged_raw.len(), 2);
        assert_eq!(merged_raw[0].name, "Photos");
        assert_eq!(merged_raw[1].name, "Clock");
    }

    #[test]
    fn unresolved_application_frame_host_never_matches_pinned_app_by_exe_or_filename() {
        let host_exe = r"c:\windows\system32\applicationframehost.exe";
        let mut pinned_store_a = dummy_pinned("pin:settings");
        pinned_store_a.name = "Settings".into();
        pinned_store_a.launch_target =
            r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"
                .into();
        pinned_store_a.exe_path = host_exe.into();
        pinned_store_a.package_family = Some("windows.immersivecontrolpanel_cw5n1h2txyewy".into());

        let mut pinned_host = dummy_pinned("pin:legacy_uwp");
        pinned_host.name = "Legacy UWP".into();
        pinned_host.launch_target = host_exe.into();
        pinned_host.exe_path = host_exe.into();

        let unresolved = RunningWindow {
            hwnd: HWND(0x505 as *mut std::ffi::c_void),
            title: "Media Player".into(),
            exe_path: host_exe.into(),
            package_family: None,
            aumid: None,
            is_active: true,
        };

        let pins = [pinned_store_a, pinned_host];
        assert!(!matches_running_app_fallback(&pins[0], "applicationframehost.exe"));
        assert!(!matches_running_app_fallback(&pins[1], "applicationframehost.exe"));
        assert_eq!(matching_pin_index(&pins, &unresolved, "applicationframehost.exe"), None);

        let mut cache = HashMap::from([(
            running_window_icon_cache_key(&unresolved),
            CachedIcon::failed_at(Instant::now()),
        )]);
        let merged = merge_dock_items(&pins, &[unresolved], &mut cache);
        assert_eq!(merged.len(), 3);
        assert!(!merged[0].is_running);
        assert!(!merged[1].is_running);
        assert!(!merged[2].is_pinned);
        assert_eq!(merged[2].name, "Media Player");
    }

    #[test]
    fn failed_icon_cache_entries_retry_after_cooldown_while_ready_icons_stay_cached() {
        let mut cache: HashMap<String, CachedIcon> = HashMap::new();
        let key = "shell:AppsFolder\\microsoft.zunemusic_8wekyb3d8bbwe!microsoft.zunemusic".to_string();
        let t0 = Instant::now();
        let mut calls = 0usize;

        // First attempt fails -> cached with cooldown
        let r1 = get_or_extract_cached_icon(&mut cache, key.clone(), t0, || {
            calls += 1;
            None
        });
        assert!(r1.is_none());
        assert_eq!(calls, 1);

        // Within cooldown (< 2s) -> returns None without re-invoking extraction
        let r2 = get_or_extract_cached_icon(
            &mut cache,
            key.clone(),
            t0 + Duration::from_millis(500),
            || {
                calls += 1;
                Some(RawIcon {
                    width: 1,
                    height: 1,
                    bgra: vec![1, 2, 3, 255],
                })
            },
        );
        assert!(r2.is_none());
        assert_eq!(calls, 1);

        // After cooldown (>= 2s) -> retries and upgrades to permanent ready icon
        let r3 = get_or_extract_cached_icon(
            &mut cache,
            key.clone(),
            t0 + FAILED_ICON_RETRY_COOLDOWN,
            || {
                calls += 1;
                Some(RawIcon {
                    width: 1,
                    height: 1,
                    bgra: vec![42, 43, 44, 255],
                })
            },
        );
        assert_eq!(r3.as_ref().unwrap().bgra, vec![42, 43, 44, 255]);
        assert_eq!(calls, 2);

        // Well after cooldown -> ready icon stays cached permanently without re-extracting
        let r4 = get_or_extract_cached_icon(
            &mut cache,
            key,
            t0 + Duration::from_secs(3600),
            || {
                calls += 1;
                None
            },
        );
        assert_eq!(r4.as_ref().unwrap().bgra, vec![42, 43, 44, 255]);
        assert_eq!(calls, 2);
    }

    #[test]
    fn friendly_window_name_never_shows_application_frame_host() {
        assert_eq!(
            friendly_window_name("ApplicationFrameHost", "Settings"),
            "Settings"
        );
        assert_eq!(
            friendly_window_name("applicationframehost", "Media Player"),
            "Media Player"
        );
        assert_eq!(
            friendly_window_name("ApplicationFrameHost", "  Photos  "),
            "Photos"
        );
        assert_eq!(friendly_window_name("ApplicationFrameHost", "   "), "App");
        assert_eq!(friendly_window_name("SystemSettings", "Settings"), "Settings");
    }

    #[test]
    fn windows_apps_exe_routes_to_store_aumid_instead_of_direct_execution() {
        let win_apps_exe = r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.80.1_x64__zpdnekdrzrea0\Spotify.exe";
        let mut executed: Vec<(String, Option<PathBuf>)> = Vec::new();
        let mut resolved_queries: Vec<(String, Option<String>)> = Vec::new();

        let ok = launch_target_with(
            win_apps_exe,
            |family, pref| {
                resolved_queries.push((family.to_string(), pref.map(str::to_string)));
                Some(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into())
            },
            |_| panic!("execution alias should not be needed when AppsFolder resolves"),
            |target, dir| {
                executed.push((target.to_string(), dir.map(Path::to_path_buf)));
                true
            },
        );

        assert!(ok);
        assert_eq!(
            resolved_queries,
            vec![(
                "spotifyab.spotifymusic_zpdnekdrzrea0".to_string(),
                Some("Spotify".to_string())
            )]
        );
        assert_eq!(
            executed,
            vec![(
                r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string(),
                None
            )]
        );

        // Falls back to LocalAppData WindowsApps execution alias if AppsFolder lookup returns None
        let mut alias_executed: Vec<String> = Vec::new();
        let alias_path = PathBuf::from(r"C:\Users\Test\AppData\Local\Microsoft\WindowsApps\Spotify.exe");
        let ok_alias = launch_target_with(
            win_apps_exe,
            |_, _| None,
            |exe_name| {
                assert_eq!(exe_name, "Spotify.exe");
                Some(alias_path.clone())
            },
            |target, _| {
                alias_executed.push(target.to_string());
                true
            },
        );
        assert!(ok_alias);
        assert_eq!(alias_executed, vec![alias_path.to_string_lossy().to_string()]);
    }

    #[test]
    fn stale_store_lnk_and_windows_apps_pins_self_heal_on_load_and_fallback_on_launch() {
        let store = std::env::temp_dir().join(format!(
            "chalzdock_store_heal_test_{}.json",
            std::process::id()
        ));
        let missing_lnk = std::env::temp_dir()
            .join(format!("chalzdock_missing_tb_{}", std::process::id()))
            .join("User Pinned")
            .join("TaskBar")
            .join("Spotify.lnk");
        assert!(!missing_lnk.exists());
        let missing_lnk_str = missing_lnk.to_string_lossy().to_string();
        let win_apps_exe = r"C:\Program Files\WindowsApps\SpotifyAB.SpotifyMusic_1.2.80.1_x64__zpdnekdrzrea0\Spotify.exe";

        let records = vec![
            PinnedRecord {
                id: "pin:spotify_lnk".into(),
                name: "Spotify".into(),
                launch_target: missing_lnk_str.clone(),
                exe_path: String::new(),
                package_family: Some("spotifyab.spotifymusic_zpdnekdrzrea0".into()),
            },
            PinnedRecord {
                id: "pin:spotify_exe".into(),
                name: "Spotify".into(),
                launch_target: win_apps_exe.into(),
                exe_path: win_apps_exe.to_ascii_lowercase(),
                package_family: None,
            },
        ];
        save_pinned_records_atomic(&store, &records).unwrap();

        let (loaded, legacy_targets) = load_pinned_apps_from_with(
            &store,
            || panic!("should load saved records"),
            |_| None,
            |_| None,
            |family, pref| {
                assert_eq!(family, "spotifyab.spotifymusic_zpdnekdrzrea0");
                assert_eq!(pref, Some("Spotify"));
                Some(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into())
            },
        );
        let _ = std::fs::remove_file(&store);

        assert_eq!(loaded.len(), 2);
        assert_eq!(
            loaded[0].launch_target,
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
        );
        assert_eq!(
            legacy_targets.get("pin:spotify_lnk").map(String::as_str),
            Some(missing_lnk_str.as_str())
        );
        assert_eq!(
            loaded[1].launch_target,
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
        );
        assert_eq!(
            legacy_targets.get("pin:spotify_exe").map(String::as_str),
            Some(win_apps_exe)
        );
        assert_eq!(
            loaded[1].package_family.as_deref(),
            Some("spotifyab.spotifymusic_zpdnekdrzrea0")
        );

        // Even if an unhealed DockAppItem with a deleted TaskBar\Spotify.lnk is launched,
        // launch_dock_item_with falls back cleanly to shell:AppsFolder\<AUMID>
        let broken_item = DockAppItem {
            id: "pin:spotify".into(),
            name: "Spotify".into(),
            launch_target: missing_lnk_str.clone(),
            exe_path: String::new(),
            package_family: Some("spotifyab.spotifymusic_zpdnekdrzrea0".into()),
            is_pinned: true,
            is_running: false,
            is_active: false,
            hwnds: Vec::new(),
            window_titles: Vec::new(),
            hidden_hwnds: Vec::new(),
            is_tray_resident: false,
            icon: None,
        };
        let mut attempts = Vec::new();
        let launched = launch_dock_item_with(
            &broken_item,
            |family, _| {
                assert_eq!(family, "spotifyab.spotifymusic_zpdnekdrzrea0");
                Some(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into())
            },
            |_| None,
            |target, _| {
                attempts.push(target.to_string());
                target.starts_with("shell:AppsFolder\\")
            },
        );
        assert!(launched);
        assert_eq!(
            attempts,
            vec![
                missing_lnk_str,
                r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".to_string()
            ]
        );

        // Running Store window with aumid: None resolves WindowsApps exe to shell:AppsFolder\<AUMID>
        let win_no_aumid = test_window(
            win_apps_exe,
            Some("spotifyab.spotifymusic_zpdnekdrzrea0"),
            None,
        );
        let resolved_win_target = running_window_launch_target_with(&win_no_aumid, |fam, pref| {
            assert_eq!(fam, "spotifyab.spotifymusic_zpdnekdrzrea0");
            assert_eq!(pref, Some("Spotify"));
            Some(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into())
        });
        assert_eq!(
            resolved_win_target,
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
        );
    }

    #[test]
    fn multi_entry_package_family_selects_preferred_app_id_and_rejects_unsafe_aumids() {
        let entries = vec![
            AppsFolderEntry {
                aumid: "Contoso.Suite_12345abcde!App".into(),
                display_name: "Contoso Suite".into(),
            },
            AppsFolderEntry {
                aumid: "Contoso.Suite_12345abcde!Writer".into(),
                display_name: "Contoso Writer".into(),
            },
            AppsFolderEntry {
                aumid: "Contoso.Suite_12345abcde!Calc".into(),
                display_name: "Contoso Calculator".into(),
            },
            AppsFolderEntry {
                aumid: "Contoso.Suite_12345abcde!Bad&Inject".into(),
                display_name: "Bad".into(),
            },
        ];

        assert_eq!(
            select_apps_folder_target_for_family(&entries, "contoso.suite_12345abcde", Some("Calc.exe"))
                .as_deref(),
            Some(r"shell:AppsFolder\Contoso.Suite_12345abcde!Calc")
        );
        assert_eq!(
            select_apps_folder_target_for_family(
                &entries,
                "contoso.suite_12345abcde",
                Some("Contoso Writer")
            )
            .as_deref(),
            Some(r"shell:AppsFolder\Contoso.Suite_12345abcde!Writer")
        );
        assert_eq!(
            select_apps_folder_target_for_family(&entries, "contoso.suite_12345abcde", None)
                .as_deref(),
            Some(r"shell:AppsFolder\Contoso.Suite_12345abcde!App")
        );

        assert!(is_valid_apps_folder_aumid(
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"
        ));
        assert!(is_valid_apps_folder_aumid(
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\WSL\wslsettings\wslsettings.exe"
        ));
        for bad in [
            "",
            "   ",
            "App&calc",
            "App|dir",
            "App^1",
            "App%TEMP%",
            "App\"quote",
            "App\ncalc",
            "App\0null",
            "..\\escape",
        ] {
            assert!(!is_valid_apps_folder_aumid(bad), "should reject {bad:?}");
            let mut called = false;
            assert!(!launch_target_with(
                &format!("shell:AppsFolder\\{bad}"),
                |_, _| None,
                |_| None,
                |_, _| {
                    called = true;
                    true
                },
            ));
            assert!(!called, "unsafe AUMID must never reach execute: {bad:?}");
        }
    }

    #[test]
    fn execution_alias_resolver_rejects_drive_prefix_and_path_traversal() {
        let root = std::env::temp_dir().join(format!(
            "chalzdock_alias_guard_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let alias_dir = root.join("WindowsApps");
        std::fs::create_dir_all(&alias_dir).unwrap();
        let valid_alias = alias_dir.join("Spotify.exe");
        std::fs::write(&valid_alias, b"MZ").unwrap();
        let outside = root.join("foo.exe");
        std::fs::write(&outside, b"MZ").unwrap();

        assert_eq!(
            resolve_windows_apps_execution_alias_in(&alias_dir, "Spotify.exe"),
            Some(valid_alias)
        );
        for bad in [
            "",
            "   ",
            "C:foo.exe",
            r"C:\Windows\notepad.exe",
            r"..\foo.exe",
            "../foo.exe",
            r"\Spotify.exe",
            "/Spotify.exe",
            r"sub\Spotify.exe",
            ".",
            "..",
            "Spotify\0.exe",
        ] {
            assert_eq!(
                resolve_windows_apps_execution_alias_in(&alias_dir, bad),
                None,
                "must reject unsafe alias filename {bad:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn non_store_targets_with_special_chars_launch_cleanly_and_never_get_hijacked() {
        let root = std::env::temp_dir().join(format!(
            "chalzdock_special_launch_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Tools & Apps (x64)");
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Deterministic launch of a real .lnk containing '&', '(', spaces passes exact path to native executor
        let custom_exe = dir.join("Terminal.exe");
        std::fs::write(&custom_exe, b"MZ").unwrap();
        let lnk = dir.join("Run & Verify (Test).lnk");
        create_test_lnk(&lnk, &custom_exe, Some("--profile default"), Some(&dir));
        let lnk_str = lnk.to_string_lossy().to_string();
        let mut lnk_executed = Vec::new();
        assert!(launch_target_with(
            &lnk_str,
            |_, _| panic!("non-Store .lnk must never query Store AppsFolder"),
            |_| panic!("non-Store .lnk must never query execution alias"),
            |target, wd| {
                lnk_executed.push((target.to_string(), wd.map(Path::to_path_buf)));
                true
            },
        ));
        assert_eq!(lnk_executed, vec![(lnk_str, None)]);

        // 2. Working non-Store item named "Terminal" never triggers Store fallback
        let custom_item = DockAppItem {
            id: "pin:custom_terminal".into(),
            name: "Terminal".into(),
            launch_target: custom_exe.to_string_lossy().to_string(),
            exe_path: custom_exe.to_string_lossy().to_string(),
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
        let mut executed = Vec::new();
        let ok = launch_dock_item_with(
            &custom_item,
            |_, _| panic!("working non-Store app must never query Store AppsFolder"),
            |_| None,
            |target, wd| {
                executed.push((target.to_string(), wd.map(Path::to_path_buf)));
                true
            },
        );
        assert!(ok);
        assert_eq!(executed.len(), 1);
        assert_eq!(executed[0].0, custom_exe.to_string_lossy());
        assert_eq!(executed[0].1.as_deref(), Some(dir.as_path()));

        // 3. Broken non-Store .lnk with existing on-disk exe_path falls back to exe_path, NOT Store Terminal
        let broken_lnk_item = DockAppItem {
            launch_target: dir.join("Missing.lnk").to_string_lossy().to_string(),
            ..custom_item.clone()
        };
        let mut fallback_targets = Vec::new();
        let ok_fb = launch_dock_item_with(
            &broken_lnk_item,
            |_, _| panic!("existing non-Store exe_path must take priority over inferred Store family"),
            |_| None,
            |target, _| {
                fallback_targets.push(target.to_string());
                target.eq_ignore_ascii_case(&custom_exe.to_string_lossy())
            },
        );
        assert!(ok_fb);
        assert_eq!(
            fallback_targets,
            vec![
                dir.join("Missing.lnk").to_string_lossy().to_string(),
                custom_exe.to_string_lossy().to_string(),
            ]
        );

        // 4. Missing non-Store .exe named "Terminal" or "Spotify" must NEVER be hijacked to Store apps
        for (name, missing_exe) in [
            ("Terminal", r"C:\Custom\Terminal.exe"),
            ("Spotify", r"D:\Tools\SpotifyClone.exe"),
        ] {
            let missing_item = DockAppItem {
                id: format!("pin:missing_{name}"),
                name: name.into(),
                launch_target: missing_exe.into(),
                exe_path: missing_exe.into(),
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
            let mut attempted = Vec::new();
            let launched = launch_dock_item_with(
                &missing_item,
                |fam, _| panic!("non-Store .exe '{missing_exe}' must never infer Store family '{fam}'"),
                |_| None,
                |target, _| {
                    attempted.push(target.to_string());
                    false
                },
            );
            assert!(!launched);
            assert_eq!(attempted, vec![missing_exe.to_string()]);

            // Missing non-Store .lnk with an explicit non-Store exe_path OR empty exe_path
            // and package_family: None must never be inferred or hijacked to Store apps.
            for exe_path in [missing_exe, ""] {
                let missing_lnk_str = dir.join(format!("{name}.lnk")).to_string_lossy().to_string();
                let missing_lnk_record = PinnedRecord {
                    id: format!("pin:missing_lnk_{name}"),
                    name: name.into(),
                    launch_target: missing_lnk_str.clone(),
                    exe_path: exe_path.into(),
                    package_family: None,
                };
                let (healed_target, healed_family) = heal_pinned_store_target(
                    &missing_lnk_record,
                    |_| None,
                    |_| None,
                    |fam, _| panic!("non-Store .lnk must not heal via inferred Store family '{fam}'"),
                );
                assert_eq!(healed_target, missing_lnk_str);
                assert_eq!(healed_family, None);

                let missing_lnk_item = DockAppItem {
                    id: format!("pin:missing_lnk_{name}"),
                    name: name.into(),
                    launch_target: missing_lnk_str.clone(),
                    exe_path: exe_path.into(),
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
                let mut lnk_attempts = Vec::new();
                let lnk_launched = launch_dock_item_with(
                    &missing_lnk_item,
                    |fam, _| panic!("non-Store .lnk must never infer Store family '{fam}' on launch"),
                    |_| None,
                    |target, _| {
                        lnk_attempts.push(target.to_string());
                        false
                    },
                );
                assert!(!lnk_launched);
                assert_eq!(lnk_attempts, vec![missing_lnk_str]);
            }
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn live_windows_store_resolution_and_invalid_apps_folder_return_false() {
        // Invalid AppsFolder AUMID must return false cleanly without launching Explorer
        assert!(!launch_target(
            r"shell:AppsFolder\NonExistentChalzDockFakePkg_00000!App"
        ));

        let entries = enumerate_apps_folder_entries();
        assert!(!entries.is_empty(), "FOLDERID_AppsFolder should enumerate installed apps");

        // Verify Spotify resolution when Spotify Store app is installed on this machine
        if entries.iter().any(|e| {
            e.aumid
                .to_ascii_lowercase()
                .starts_with("spotifyab.spotifymusic_zpdnekdrzrea0!")
        }) {
            assert_eq!(
                resolve_apps_folder_target_for_family(
                    "spotifyab.spotifymusic_zpdnekdrzrea0",
                    Some("Spotify")
                )
                .as_deref(),
                Some(r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")
            );
        }

        // Verify Calculator resolution (read-only) when Windows Calculator is installed
        if entries.iter().any(|e| {
            e.aumid
                .to_ascii_lowercase()
                .starts_with("microsoft.windowscalculator_8wekyb3d8bbwe!")
        }) {
            assert_eq!(
                resolve_apps_folder_target_for_family(
                    "microsoft.windowscalculator_8wekyb3d8bbwe",
                    Some("Calculator")
                )
                .as_deref(),
                Some(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")
            );
        }
    }

    #[test]
    #[ignore = "launches real Windows Calculator GUI window"]
    fn live_launch_target_activates_windows_calculator_and_cleans_up() {
        let calc_target = resolve_apps_folder_target_for_family(
            "microsoft.windowscalculator_8wekyb3d8bbwe",
            Some("Calculator"),
        )
        .expect("Windows Calculator must be installed to run this ignored smoke test");
        assert!(
            launch_target(&calc_target),
            "launch_target should activate Microsoft Store Calculator cleanly"
        );
        let mut launched_hwnds = Vec::new();
        for _ in 0..40 {
            launched_hwnds = enumerate_running_windows()
                .into_iter()
                .filter(|w| {
                    Path::new(&w.exe_path)
                        .file_name()
                        .and_then(|f| f.to_str())
                        .is_some_and(|f| f.eq_ignore_ascii_case("calculatorapp.exe"))
                })
                .map(|w| w.hwnd)
                .collect();
            if !launched_hwnds.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            !launched_hwnds.is_empty(),
            "Calculator window should appear after launch_target"
        );
        for hwnd in launched_hwnds {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    #[test]
    fn hidden_main_window_filter_accepts_wechat_qq_and_rejects_helper_windows() {
        use windows::Win32::UI::WindowsAndMessaging::{WS_OVERLAPPEDWINDOW, WS_POPUP};

        // Real WeChat 4.x hidden main window (Issue #5)
        assert!(is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            920,
            680,
        ));
        // Frameless Qt / Electron (QQ NT) main window with standard frame/minimize styles
        assert!(is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_POPUP.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0,
            0,
            false,
            800,
            600,
        ));
        assert!(is_eligible_hidden_main_window(
            "Chrome_WidgetWin_1",
            "QQ",
            WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0,
            0,
            false,
            1024,
            720,
        ));

        // Exact garbage/helper windows from Issue #5 Weixin.exe dump must ALL be rejected
        let helper_classes = [
            "Qt51514WxTrayIconMessageWindowClass",
            "WxTrayIconMessageWindowClass",
            "DisplayICC_SystemMessageWindow",
            "Base_PowerMessageWindow",
            "Chrome_SystemMessageWindow",
            "MSCTFIME UI",
            "IME",
            "GDI+ Hook Window Class",
            "OleMainThreadWndClass",
            "CicMarshalWndClass",
            "TaskHostWindow",
            "Chrome_WidgetWin_0",
            "MS_WebcheckMonitor",
            "ConsoleWindowClass",
        ];
        for cls in helper_classes {
            assert!(
                !is_eligible_hidden_main_window(
                    cls,
                    "微信",
                    WS_OVERLAPPEDWINDOW.0,
                    0,
                    false,
                    920,
                    680,
                ),
                "helper class {cls:?} must never be unhidden"
            );
        }

        // Helper titles, untitled, tool windows, owned dialogs, plain WS_POPUP, and tiny/0x0 rects
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "Default IME",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "   ",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_OVERLAPPEDWINDOW.0,
            WS_EX_TOOLWINDOW.0,
            false,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_OVERLAPPEDWINDOW.0,
            0,
            true,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_POPUP.0,
            0,
            false,
            920,
            680,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            0,
            0,
        ));
        assert!(!is_eligible_hidden_main_window(
            "Qt51514QWindowIcon",
            "微信",
            WS_OVERLAPPEDWINDOW.0,
            0,
            false,
            32,
            32,
        ));
    }

    #[test]
    fn merge_dock_items_tracks_hidden_and_tray_resident_pinned_apps_without_cluttering_dock() {
        let weixin_exe = r"c:\program files\tencent\weixin\weixin.exe";
        let qq_exe = r"c:\program files\tencent\qqnt\qq.exe";
        let unpinned_bg_exe = r"c:\program files\background\helper.exe";

        let mut pinned_wechat = dummy_pinned("pin:wechat");
        pinned_wechat.name = "WeChat".into();
        pinned_wechat.launch_target = weixin_exe.into();
        pinned_wechat.exe_path = weixin_exe.into();

        let mut pinned_qq = dummy_pinned("pin:qq");
        pinned_qq.name = "QQ".into();
        pinned_qq.launch_target = qq_exe.into();
        pinned_qq.exe_path = qq_exe.into();

        let wechat_hidden_hwnd = HWND(0x5555 as *mut std::ffi::c_void);
        let hidden_windows = vec![
            RunningWindow {
                hwnd: wechat_hidden_hwnd,
                title: "微信".into(),
                exe_path: weixin_exe.into(),
                package_family: None,
                aumid: None,
                is_active: false,
            },
            RunningWindow {
                hwnd: HWND(0x7777 as *mut std::ffi::c_void),
                title: "Background Helper".into(),
                exe_path: unpinned_bg_exe.into(),
                package_family: None,
                aumid: None,
                is_active: false,
            },
        ];

        // QQ has destroyed its main HWND while tray-resident, leaving only its live tray icon.
        let tray_exes = HashSet::from([
            qq_exe.to_string(),
            unpinned_bg_exe.to_string(),
        ]);
        let mut cache = HashMap::new();

        let merged = merge_dock_items_with_tray_state(
            &[pinned_wechat, pinned_qq],
            &[],
            &hidden_windows,
            &tray_exes,
            &mut cache,
        );

        // Unpinned hidden/tray processes must NOT appear as new Dock tiles
        assert_eq!(merged.len(), 2);

        // Pinned WeChat keeps running indicator & hidden HWND while hwnds/window_titles stay empty (Exposé/preview safe)
        assert!(merged[0].is_running);
        assert!(!merged[0].is_active);
        assert!(merged[0].hwnds.is_empty());
        assert!(merged[0].window_titles.is_empty());
        assert_eq!(merged[0].hidden_hwnds, vec![wechat_hidden_hwnd]);
        assert!(merged[0].is_tray_resident);

        // Pinned QQ (tray-only, destroyed main HWND) keeps running indicator & tray-resident state
        assert!(merged[1].is_running);
        assert!(!merged[1].is_active);
        assert!(merged[1].hwnds.is_empty());
        assert!(merged[1].window_titles.is_empty());
        assert!(merged[1].hidden_hwnds.is_empty());
        assert!(merged[1].is_tray_resident);
    }

    #[test]
    fn decide_dock_activation_prioritizes_visible_then_tray_wake_then_hidden_restore_before_launch() {
        let tray_exe = r"C:\Program Files\Tencent\Weixin\Weixin.exe".to_string();
        let tray_target = NativeTrayTarget {
            hwnd: 0x3333,
            u_id: 1,
            callback_msg: 0x0401,
            version: 4,
        };

        // 1. Visible HWND takes top priority (focus/minimize toggle)
        assert_eq!(
            decide_dock_activation(
                Some(0x1111),
                Some((tray_exe.clone(), tray_target.clone())),
                Some(0x2222),
            ),
            DockActivationPlan::FocusOrToggleVisible(0x1111)
        );

        // 2. No visible HWND + live NativeTrayTarget -> wake tray icon FIRST (with hidden fallback, no duplicate launch)
        assert_eq!(
            decide_dock_activation(
                None,
                Some((tray_exe.clone(), tray_target.clone())),
                Some(0x2222),
            ),
            DockActivationPlan::WakeTrayThenFallbackHidden {
                tray_exe_path: tray_exe.clone(),
                target: tray_target.clone(),
                fallback_hidden_hwnd: Some(0x2222),
            }
        );
        assert_eq!(
            decide_dock_activation(None, Some((tray_exe.clone(), tray_target.clone())), None),
            DockActivationPlan::WakeTrayThenFallbackHidden {
                tray_exe_path: tray_exe,
                target: tray_target,
                fallback_hidden_hwnd: None,
            }
        );

        // 3. No visible HWND + no tray target + hidden main HWND -> unhide/restore (no duplicate launch)
        assert_eq!(
            decide_dock_activation(None, None, Some(0x2222)),
            DockActivationPlan::RestoreHiddenWindow(0x2222)
        );

        // 4. Not running at all -> launch new instance
        assert_eq!(
            decide_dock_activation(None, None, None),
            DockActivationPlan::LaunchNew
        );
    }

    #[test]
    fn hidden_window_attachment_rejects_explorer_and_package_or_prefix_siblings_like_spotify_launcher() {
        let explorer_exe = r"c:\windows\explorer.exe";
        let spotify_exe =
            r"c:\program files\windowsapps\spotifyab.spotifymusic_1.2.80.1_x64__zpdnekdrzrea0\spotify.exe";
        let spotify_launcher_exe =
            r"c:\program files\windowsapps\spotifyab.spotifymusic_1.2.80.1_x64__zpdnekdrzrea0\spotifylauncher.exe";
        let spotify_family = "spotifyab.spotifymusic_zpdnekdrzrea0";

        let mut pinned_explorer = dummy_pinned("pin:explorer");
        pinned_explorer.name = "File Explorer".into();
        pinned_explorer.launch_target = explorer_exe.into();
        pinned_explorer.exe_path = explorer_exe.into();

        let mut pinned_spotify = dummy_pinned("pin:spotify");
        pinned_spotify.name = "Spotify".into();
        pinned_spotify.launch_target =
            r"shell:AppsFolder\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into();
        pinned_spotify.exe_path = spotify_exe.into();
        pinned_spotify.package_family = Some(spotify_family.into());

        let hidden_windows = vec![
            RunningWindow {
                hwnd: HWND(0xA001 as *mut std::ffi::c_void),
                title: "MS_WebcheckMonitor".into(),
                exe_path: explorer_exe.into(),
                package_family: None,
                aumid: None,
                is_active: false,
            },
            RunningWindow {
                hwnd: HWND(0xA002 as *mut std::ffi::c_void),
                title: "Spotify Launcher".into(),
                exe_path: spotify_launcher_exe.into(),
                package_family: Some(spotify_family.into()),
                aumid: None,
                is_active: false,
            },
        ];
        let mut cache = HashMap::new();
        let merged = merge_dock_items_with_tray_state(
            &[pinned_explorer, pinned_spotify],
            &[],
            &hidden_windows,
            &HashSet::new(),
            &mut cache,
        );

        assert_eq!(merged.len(), 2);
        assert!(
            !merged[0].is_running && merged[0].hidden_hwnds.is_empty(),
            "explorer.exe hidden windows must never attach to pinned File Explorer"
        );
        assert!(
            !merged[1].is_running && merged[1].hidden_hwnds.is_empty(),
            "SpotifyLauncher.exe must never attach to pinned Spotify via package_family or name prefix"
        );
    }

    #[test]
    fn visible_tray_window_filter_rejects_untitled_owned_tool_tiny_and_helper_windows() {
        // Real visible main window passes
        assert!(is_eligible_visible_tray_window(
            "Qt51514QWindowIcon",
            "微信",
            0,
            false,
            920,
            680,
        ));
        // Owned window WITH WS_EX_APPWINDOW passes
        assert!(is_eligible_visible_tray_window(
            "Chrome_WidgetWin_1",
            "QQ",
            WS_EX_APPWINDOW.0,
            true,
            1000,
            700,
        ));
        // Untitled, owned (no APPWINDOW), tool window, tiny floating widget, and helper classes fail
        assert!(!is_eligible_visible_tray_window("Chrome_WidgetWin_1", "", 0, false, 900, 600));
        assert!(!is_eligible_visible_tray_window("Chrome_WidgetWin_1", "Popup", 0, true, 900, 600));
        assert!(!is_eligible_visible_tray_window(
            "Chrome_WidgetWin_1",
            "Mini Widget",
            WS_EX_TOOLWINDOW.0,
            false,
            300,
            200,
        ));
        assert!(!is_eligible_visible_tray_window("Chrome_WidgetWin_1", "Badge", 0, false, 48, 48));
        assert!(!is_eligible_visible_tray_window("Chrome_WidgetWin_0", "Helper", 0, false, 900, 600));
        assert!(!is_eligible_visible_tray_window("MS_WebcheckMonitor", "Monitor", 0, false, 900, 600));
    }

    #[test]
    fn restore_hidden_window_with_rejects_identity_mismatch_and_uipi_failed_restore() {
        let weixin = r"c:\program files\tencent\weixin\weixin.exe".to_string();
        let other = r"c:\windows\notepad.exe".to_string();

        // 1. Recycled HWND belonging to another executable must be rejected before ShowWindow
        let mut shown = false;
        let ok_mismatch = restore_hidden_window_with(
            true,
            42,
            1,
            Some((other, None, None)),
            false,
            |exe, _, _| exe.eq_ignore_ascii_case(&weixin),
            || true,
            |_| shown = true,
            || true,
        );
        assert!(!ok_mismatch);
        assert!(!shown, "mismatched recycled HWND must never call ShowWindow");

        // 2. UIPI-blocked elevated window (still not visible/iconic after ShowWindow) returns false
        let mut shown_uipi = false;
        let ok_uipi = restore_hidden_window_with(
            true,
            42,
            1,
            Some((weixin.clone(), None, None)),
            false,
            |exe, _, _| exe.eq_ignore_ascii_case(&weixin),
            || true,
            |_| shown_uipi = true,
            || false,
        );
        assert!(shown_uipi);
        assert!(
            !ok_uipi,
            "failed post-ShowWindow visibility verification must return false"
        );

        // 3. Valid matching eligible hidden window that becomes visible & non-iconic returns true
        let ok_good = restore_hidden_window_with(
            true,
            42,
            1,
            Some((weixin.clone(), None, None)),
            false,
            |exe, _, _| exe.eq_ignore_ascii_case(&weixin),
            || true,
            |_| {},
            || true,
        );
        assert!(ok_good);
    }

    #[test]
    fn post_tray_activate_fallback_handles_woken_foreground_hidden_restore_and_launch() {
        // (a) App woke a visible window -> no restore, no launch
        let mut restored = false;
        let mut launched = false;
        assert_eq!(
            resolve_post_tray_activate_fallback(
                || true,
                || false,
                || {
                    restored = true;
                    true
                },
                || launched = true,
            ),
            PostTrayWakeAction::AlreadyWoken
        );
        assert!(!restored && !launched);

        // (b) App opened a popup menu / took foreground -> no restore, no launch
        assert_eq!(
            resolve_post_tray_activate_fallback(
                || false,
                || true,
                || {
                    restored = true;
                    true
                },
                || launched = true,
            ),
            PostTrayWakeAction::AlreadyWoken
        );
        assert!(!restored && !launched);

        // (c) App ignored tray click -> restores hidden main window, no duplicate launch
        assert_eq!(
            resolve_post_tray_activate_fallback(
                || false,
                || false,
                || {
                    restored = true;
                    true
                },
                || launched = true,
            ),
            PostTrayWakeAction::RestoredHiddenWindow
        );
        assert!(restored && !launched);

        // (d) App ignored tray click & hidden restore fails -> falls back to launch
        restored = false;
        assert_eq!(
            resolve_post_tray_activate_fallback(
                || false,
                || false,
                || {
                    restored = true;
                    false
                },
                || launched = true,
            ),
            PostTrayWakeAction::LaunchedFallback
        );
        assert!(restored && launched);
    }

    #[test]
    fn restore_show_cmd_for_placement_preserves_maximized_state() {
        assert_eq!(
            restore_show_cmd_for_placement(true, WPF_RESTORETOMAXIMIZED.0, false),
            SW_SHOWMAXIMIZED
        );
        assert_eq!(
            restore_show_cmd_for_placement(true, 0, false),
            SW_RESTORE
        );
        assert_eq!(
            restore_show_cmd_for_placement(false, 0, true),
            SW_SHOWMAXIMIZED
        );
        assert_eq!(
            restore_show_cmd_for_placement(false, 0, false),
            SW_SHOW
        );
    }

    #[test]
    fn restore_activation_guards_skip_switch_on_iconic_and_restrict_fg_pid() {
        // Never invoke SwitchToThisWindow while the target is still iconic (avoids duplicate SC_RESTORE).
        // Once ShowWindowAsync has cleared IsIconic (`is_iconic_now == false`), SwitchToThisWindow
        // safely raises the restored (including maximized) window above foreground apps.
        assert!(!should_call_switch_to_this_window(true, true));
        assert!(should_call_switch_to_this_window(true, false));
        assert!(should_call_switch_to_this_window(false, false));
        assert!(!should_call_switch_to_this_window(false, true));

        // Pending hidden (non-minimized) restores must defer off-thread instead of switching while invisible.
        assert_eq!(
            decide_foreground_switch_action(AsyncRestoreOutcome::Pending, false, false),
            ForegroundSwitchAction::DeferOffThread
        );
        assert_eq!(
            decide_foreground_switch_action(AsyncRestoreOutcome::Pending, true, true),
            ForegroundSwitchAction::DeferOffThread
        );
        assert_eq!(
            decide_foreground_switch_action(AsyncRestoreOutcome::Restored, true, false),
            ForegroundSwitchAction::SwitchNow
        );
        assert_eq!(
            decide_foreground_switch_action(AsyncRestoreOutcome::Restored, false, false),
            ForegroundSwitchAction::SwitchNow
        );
        assert_eq!(
            decide_foreground_switch_action(AsyncRestoreOutcome::Failed, true, true),
            ForegroundSwitchAction::Skip
        );

        // Deferred off-thread SwitchToThisWindow fires only when generation, foreground, visibility,
        // and last-input tick all match (intervening click/keystroke inside the same window aborts).
        assert!(should_run_deferred_activate(7, 7, true, false, false, true, false, 100, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, false, false, true, false, 100, 100, 200, Some(501), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, false, false, false, true, 100, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(8, 7, true, false, false, true, false, 100, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, false, false, true, false, 300, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, false, false, true, false, 200, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, false, true, true, false, 100, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, false, false, false, true, false, 100, 100, 200, Some(500), Some(500)));
        assert!(!should_run_deferred_activate(7, 7, true, true, false, true, false, 100, 100, 200, Some(500), Some(500)));

        // Strict target PID resolution (never falls back to ASFW_ANY / u32::MAX).
        assert_eq!(resolve_allow_foreground_pid(4242, None), Some(4242));
        assert_eq!(resolve_allow_foreground_pid(4242, Some(9999)), Some(4242));
        assert_eq!(resolve_allow_foreground_pid(0, Some(9999)), Some(9999));
        assert_eq!(resolve_allow_foreground_pid(0, Some(0)), None);
        assert_eq!(resolve_allow_foreground_pid(0, None), None);

        // Bounded async verification waits until condition flips true, and aborts immediately when hung.
        let mut polls = 0u32;
        assert!(poll_until_bounded(
            Duration::from_millis(40),
            Duration::from_millis(2),
            || false,
            || {
                polls += 1;
                polls >= 3
            },
        ));
        assert_eq!(polls, 3);

        let mut hung_polls = 0u32;
        assert!(!poll_until_bounded(
            Duration::from_millis(40),
            Duration::from_millis(2),
            || true,
            || {
                hung_polls += 1;
                true
            },
        ));
        assert_eq!(hung_polls, 0);
    }

    #[test]
    fn async_restore_outcome_distinguishes_pending_slow_restore_from_confirmed_failures() {
        // Verified within poll -> Restored, never launch duplicate.
        let restored = classify_async_restore(true, true, true, false);
        assert_eq!(restored, AsyncRestoreOutcome::Restored);
        assert!(!should_fallback_to_launch_after_restore(restored));

        // Queued on live non-hung slow app (not yet visible/un-minimized within poll) -> Pending, never launch duplicate.
        let pending = classify_async_restore(false, true, true, false);
        assert_eq!(pending, AsyncRestoreOutcome::Pending);
        assert!(!should_fallback_to_launch_after_restore(pending));

        // Rejected by UIPI / invalid call (ShowWindowAsync returned false) -> Failed, fall back to launch.
        let rejected = classify_async_restore(false, false, true, false);
        assert_eq!(rejected, AsyncRestoreOutcome::Failed);
        assert!(should_fallback_to_launch_after_restore(rejected));

        // Window destroyed during poll -> Failed, fall back to launch.
        let destroyed = classify_async_restore(false, true, false, false);
        assert_eq!(destroyed, AsyncRestoreOutcome::Failed);
        assert!(should_fallback_to_launch_after_restore(destroyed));

        // Window hung during poll -> Failed, fall back to launch.
        let hung = classify_async_restore(false, true, true, true);
        assert_eq!(hung, AsyncRestoreOutcome::Failed);
        assert!(should_fallback_to_launch_after_restore(hung));

        // Elevated single-instance relaunch fallback must NEVER fire while restore is Pending.
        assert!(!should_relaunch_after_dock_activate(
            AsyncRestoreOutcome::Pending,
            true,
            false
        ));
        assert!(should_relaunch_after_dock_activate(
            AsyncRestoreOutcome::Restored,
            true,
            false
        ));
        assert!(!should_relaunch_after_dock_activate(
            AsyncRestoreOutcome::Restored,
            true,
            true
        ));
        assert!(!should_relaunch_after_dock_activate(
            AsyncRestoreOutcome::Restored,
            false,
            false
        ));
        assert!(should_relaunch_after_dock_activate(
            AsyncRestoreOutcome::Failed,
            false,
            true
        ));
    }
}
