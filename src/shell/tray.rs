use crate::shell::icons::{extract_icon, RawIcon};
use crate::shell::progress::live_progress_tracker;
use crate::shell::taskbar::{find_explorer_shell_tray_wnd, is_window_cloaked};
use crate::shell::windows::{
    foreground_window_matches_exe, is_hwnd_eligible_hidden_main_window,
    is_hwnd_eligible_visible_tray_window, launch_target, resolve_post_tray_activate_fallback,
    restore_and_activate_window, restore_hidden_window_for_exe, spawn_post_tray_wake_check,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::{s, w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, BOOL, ERROR_INVALID_PARAMETER,
    ERROR_INVALID_WINDOW_HANDLE, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, STILL_ACTIVE,
    WAIT_OBJECT_0, WIN32_ERROR, WPARAM, FILETIME,
};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLongPathNameW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_RELEASE,
    MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, GetThreadId, IsWow64Process,
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    PROCESS_VM_OPERATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Shell::{
    SHGetKnownFolderPath, KF_FLAG_DEFAULT, NIF_GUID, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIS_HIDDEN, NOTIFYICON_VERSION_4, NOTIFY_ICON_MESSAGE,
    THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetPropW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassW,
    RegisterWindowMessageW, RemovePropW, SendMessageTimeoutW, SetForegroundWindow, SetPropW,
    SetTimer, SetWindowPos, UnregisterClassW, HWND_BROADCAST, HWND_MESSAGE, HWND_TOPMOST, MSG,
    MSGFLT_ALLOW, SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE,
    WM_COMMAND, WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const NIN_SELECT: u32 = WM_USER;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTrayTarget {
    pub hwnd: isize,
    pub u_id: u32,
    pub callback_msg: u32,
    pub version: u32,
}

impl NativeTrayTarget {
    fn is_valid_for(&self, expected_exe_path: &str) -> bool {
        self.hwnd != 0
            && (WM_USER..=0xFFFF).contains(&self.callback_msg)
            && !expected_exe_path.trim().is_empty()
    }
}

fn callback_messages_for_context_menu(
    target: &NativeTrayTarget,
    screen_x: i32,
    screen_y: i32,
) -> impl Iterator<Item = (WPARAM, LPARAM)> {
    let coords = (screen_x as u16 as usize) | ((screen_y as u16 as usize) << 16);
    let id_word = target.u_id << 16;
    let v4 = |event: u32| (WPARAM(coords), LPARAM((id_word | event) as isize));
    let legacy = |event: u32| (WPARAM(target.u_id as usize), LPARAM(event as isize));
    let events = [WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU];
    let mut messages = if target.version >= NOTIFYICON_VERSION_4 {
        events.map(v4)
    } else {
        events.map(legacy)
    };

    let mut extra = None;
    if target.version == 0 {
        let v4_ctx = v4(WM_CONTEXTMENU);
        // Unknown protocol: whenever v4 packs the same lParam as legacy (i.e. low 16 bits
        // of u_id are zero, such as 0 or 65536), replace the legacy WM_CONTEXTMENU with
        // the positioned v4 one instead of emitting duplicate context-menu callbacks.
        if v4_ctx.1 == messages[2].1 {
            messages[2] = v4_ctx;
        } else {
            extra = Some(v4_ctx);
        }
    }
    messages.into_iter().chain(extra)
}

fn callback_messages_for_activate(
    target: &NativeTrayTarget,
    screen_x: i32,
    screen_y: i32,
) -> [(WPARAM, LPARAM); 3] {
    let coords = (screen_x as u16 as usize) | ((screen_y as u16 as usize) << 16);
    let id_word = target.u_id << 16;
    let v4 = |event: u32| (WPARAM(coords), LPARAM((id_word | event) as isize));
    let legacy = |event: u32| (WPARAM(target.u_id as usize), LPARAM(event as isize));
    if target.version >= NOTIFYICON_VERSION_4 {
        [v4(WM_LBUTTONDOWN), v4(WM_LBUTTONUP), v4(NIN_SELECT)]
    } else if target.version == 0 {
        // Unknown protocol: send legacy left-click plus strictly ONE v4 NIN_SELECT
        // (never both legacy and v4 NIN_SELECT, which can double-toggle Qt 5.15 apps).
        [legacy(WM_LBUTTONDOWN), legacy(WM_LBUTTONUP), v4(NIN_SELECT)]
    } else {
        [legacy(WM_LBUTTONDOWN), legacy(WM_LBUTTONUP), legacy(NIN_SELECT)]
    }
}

#[derive(Clone)]
pub struct TrayAppItem {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub icon_png: Option<Vec<u8>>,
    pub icon_raw: Option<RawIcon>,
    pub native_target: Option<NativeTrayTarget>,
    pub target_pid: Option<u32>,
}

// Shell_NotifyIcon uses a fixed 32-bit wire layout even for 64-bit senders.
const TRAY_SIGNATURE: u32 = 0x3475_3423;
const VERSION_OFFSET: usize = 800;
const GUID_OFFSET: usize = 936;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum IconKey {
    Window(isize, u32),
    Guid([u8; 16]),
}

struct IconUpdate {
    message: NOTIFY_ICON_MESSAGE,
    key: IconKey,
    hwnd: isize,
    u_id: u32,
    callback: Option<u32>,
    version: Option<u32>,
    tooltip: Option<String>,
    hidden: Option<bool>,
}

fn read_dword(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn parse_tray_update(packet: &[u8]) -> Option<IconUpdate> {
    if packet.len() < 8 + 24 || read_dword(packet, 0)? != TRAY_SIGNATURE {
        return None;
    }
    let message = NOTIFY_ICON_MESSAGE(read_dword(packet, 4)?);
    if !matches!(message, NIM_ADD | NIM_MODIFY | NIM_DELETE | NIM_SETVERSION) {
        return None;
    }
    let size = read_dword(packet, 8)? as usize;
    let data = packet.get(8..)?.get(..size)?;
    if data.len() < 24 {
        return None;
    }
    let hwnd = read_dword(data, 4)? as i32 as isize;
    let u_id = read_dword(data, 8)?;
    let flags = read_dword(data, 12)?;
    let key = if flags & NIF_GUID.0 != 0 {
        IconKey::Guid(data.get(GUID_OFFSET..GUID_OFFSET + 16)?.try_into().ok()?)
    } else {
        if hwnd == 0 {
            return None;
        }
        IconKey::Window(hwnd, u_id)
    };
    let mut update = IconUpdate {
        message,
        key,
        hwnd,
        u_id,
        callback: None,
        version: None,
        tooltip: None,
        hidden: None,
    };
    if message == NIM_SETVERSION {
        update.version = Some(read_dword(data, VERSION_OFFSET)?);
    } else if matches!(message, NIM_ADD | NIM_MODIFY) {
        if flags & NIF_MESSAGE.0 != 0 {
            update.callback = Some(read_dword(data, 16)?);
        }
        if flags & NIF_TIP.0 != 0 {
            // NOTIFYICONDATA_V1 contains 64 UTF-16 code units (offset 24..152);
            // V2+ contains 128 UTF-16 code units (offset 24..280).
            if size < 152 {
                return None;
            }
            let tip_end = if size >= 280 { 280 } else { 152 };
            let tip = data.get(24..tip_end)?;
            let units: Vec<_> = tip
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .take_while(|&unit| unit != 0)
                .collect();
            update.tooltip = Some(clean_tray_tooltip(&String::from_utf16_lossy(&units)));
        }
        if flags & NIF_STATE.0 != 0 && read_dword(data, 284)? & NIS_HIDDEN.0 != 0 {
            update.hidden = Some(read_dword(data, 280)? & NIS_HIDDEN.0 != 0);
        }
    }
    Some(update)
}

#[derive(Clone)]
struct CapturedIcon {
    target: NativeTrayTarget,
    pid: u32,
    exe_path: String,
    tooltip: String,
    hidden: bool,
}

type IconTable = HashMap<IconKey, CapturedIcon>;
static PROXY_ICONS: LazyLock<Mutex<IconTable>> = LazyLock::new(Mutex::default);
static PROXY_STOPPING: AtomicBool = AtomicBool::new(false);
static LAST_NATIVE_MENU: AtomicU64 = AtomicU64::new(0);

fn window_pid(hwnd: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut c_void), Some(&mut pid)) };
    pid
}

fn apply_tray_update(
    icons: &mut IconTable,
    update: IconUpdate,
    pid: u32,
    resolve_path: impl FnOnce(u32) -> Option<String>,
) {
    if update.message == NIM_DELETE {
        icons.remove(&update.key);
        return;
    }
    if update.message == NIM_SETVERSION {
        if let (Some(icon), Some(version)) = (icons.get_mut(&update.key), update.version) {
            icon.target.version = version;
        }
        return;
    }

    // A GUID-only modify may omit hWnd and uID. A fresh ADD resets negotiated version.
    let at_capacity = icons.len() >= 1024;
    let fresh = || {
        if pid == 0 {
            return None;
        }
        let exe_path = resolve_path(pid)?;
        Some(CapturedIcon {
            target: NativeTrayTarget {
                hwnd: update.hwnd,
                u_id: update.u_id,
                callback_msg: 0,
                version: 0,
            },
            pid,
            exe_path,
            tooltip: String::new(),
            hidden: false,
        })
    };
    use std::collections::hash_map::Entry;
    let icon = match icons.entry(update.key) {
        Entry::Occupied(mut entry) => {
            if update.message == NIM_ADD || (update.hwnd != 0 && entry.get().pid != pid) {
                let Some(icon) = fresh() else { return };
                entry.insert(icon);
            }
            entry.into_mut()
        }
        Entry::Vacant(entry) => {
            // WM_COPYDATA is public IPC. Bound memory even for a flood of fabricated IDs.
            if at_capacity {
                return;
            }
            let Some(icon) = fresh() else { return };
            entry.insert(icon)
        }
    };
    if update.hwnd != 0 && update.hwnd != icon.target.hwnd && pid == icon.pid {
        // A GUID can survive recreation of a process's callback window.
        icon.target.hwnd = update.hwnd;
        icon.target.u_id = update.u_id;
    }
    if let Some(callback) = update.callback {
        icon.target.callback_msg = callback;
    }
    if let Some(tooltip) = update.tooltip {
        icon.tooltip = tooltip;
    }
    if let Some(hidden) = update.hidden {
        icon.hidden = hidden;
    }
}

fn snapshot_live_proxy_icons() -> Vec<CapturedIcon> {
    let mut icons = PROXY_ICONS.lock().unwrap_or_else(|e| e.into_inner());
    icons.retain(|_, icon| {
        let hwnd = icon.target.hwnd;
        (unsafe { IsWindow(HWND(hwnd as *mut c_void)).as_bool() }) && window_pid(hwnd) == icon.pid
    });
    icons.values().cloned().collect()
}

fn best_proxy_icons_by_exe(snapshot: &[CapturedIcon]) -> HashMap<String, CapturedIcon> {
    let mut best = HashMap::<String, CapturedIcon>::new();
    for icon in snapshot {
        let id = normalize_exe_path_lexical(&icon.exe_path).to_ascii_lowercase();
        let Some(name) = Path::new(&id).file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_excluded_tray_exe(name) {
            continue;
        }
        let rank = |i: &CapturedIcon| {
            (
                i.target.is_valid_for(&id),
                !i.hidden,
                i.target.version,
                std::cmp::Reverse(i.target.u_id),
                std::cmp::Reverse(i.target.hwnd),
            )
        };
        if best.get(&id).is_none_or(|prev| rank(icon) > rank(prev)) {
            best.insert(id, icon.clone());
        }
    }
    best
}

fn collect_live_tray_targets(snapshot: &[CapturedIcon]) -> Vec<(String, NativeTrayTarget)> {
    let mut out: Vec<(String, NativeTrayTarget)> = best_proxy_icons_by_exe(snapshot)
        .into_values()
        .filter(|icon| !icon.hidden && icon.target.is_valid_for(&icon.exe_path))
        .map(|icon| (icon.exe_path, icon.target))
        .collect();
    out.sort_by(|a, b| {
        a.0.to_ascii_lowercase()
            .cmp(&b.0.to_ascii_lowercase())
    });
    out
}

fn collect_live_tray_exe_paths(snapshot: &[CapturedIcon]) -> HashSet<String> {
    best_proxy_icons_by_exe(snapshot)
        .into_iter()
        .filter_map(|(id, icon)| (!icon.hidden).then_some(id))
        .collect()
}

/// Returns lowercase executable paths for all currently live, visible tray icons
/// captured by the in-process tray proxy (fast in-memory query for Dock polling).
pub fn live_tray_exe_paths() -> HashSet<String> {
    let snapshot = snapshot_live_proxy_icons();
    collect_live_tray_exe_paths(&snapshot)
}

/// Returns live, visible `(exe_path, NativeTrayTarget)` pairs from the tray proxy.
pub fn live_tray_targets() -> Vec<(String, NativeTrayTarget)> {
    let snapshot = snapshot_live_proxy_icons();
    collect_live_tray_targets(&snapshot)
}

/// Finds a live `NativeTrayTarget` for `exe_path`, preferring the live tray proxy
/// and falling back to Windows 10 Explorer toolbar inspection on demand.
pub fn find_live_native_tray_target(exe_path: &str) -> Option<NativeTrayTarget> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((_, target)) = live_tray_targets()
        .into_iter()
        .find(|(path, _)| exe_paths_match(path, trimmed))
    {
        return Some(target);
    }
    let mut probe = vec![TrayAppItem {
        id: normalize_exe_path(trimmed).to_ascii_lowercase(),
        name: String::new(),
        exe_path: trimmed.to_string(),
        icon_png: None,
        icon_raw: None,
        native_target: None,
        target_pid: None,
    }];
    let (primary, overflow) =
        unsafe { (find_primary_tray_toolbar(), find_overflow_tray_toolbar()) };
    if let Some(toolbar) = primary {
        collect_toolbar_tray_apps(toolbar, true, true, &mut probe);
    }
    if probe[0].native_target.is_none() {
        if let Some(toolbar) = overflow {
            collect_toolbar_tray_apps(toolbar, false, true, &mut probe);
        }
    }
    probe.pop().and_then(|item| item.native_target)
}

fn attach_proxy_targets(apps: &mut Vec<TrayAppItem>) {
    let snapshot = snapshot_live_proxy_icons();
    merge_proxy_targets(apps, snapshot);
}

fn tray_icon_item_id(exe_key_lower: &str, target: &NativeTrayTarget) -> String {
    format!("{exe_key_lower}#{:x}:{}", target.hwnd as usize, target.u_id)
}

fn tray_item_from_captured_icon(
    id: String,
    icon: CapturedIcon,
) -> TrayAppItem {
    let name = if icon.tooltip.is_empty() {
        Path::new(&icon.exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("App")
            .to_owned()
    } else {
        icon.tooltip
    };
    TrayAppItem {
        id,
        name,
        icon_png: None,
        icon_raw: extract_tray_icon_if_local(&icon.exe_path),
        native_target: icon
            .target
            .is_valid_for(&icon.exe_path)
            .then_some(icon.target),
        target_pid: (icon.pid != 0).then_some(icon.pid),
        exe_path: icon.exe_path,
    }
}

fn merge_proxy_targets(apps: &mut Vec<TrayAppItem>, snapshot: Vec<CapturedIcon>) {
    merge_proxy_targets_with_canonicalizer(apps, snapshot, canonical_exe_key);
}

fn preserve_matching_native_target(
    existing: &mut Option<NativeTrayTarget>,
    target_pid: u32,
    pid_of_hwnd: impl Fn(isize) -> u32,
) {
    if target_pid == 0 {
        return;
    }
    if existing
        .as_ref()
        .is_some_and(|target| pid_of_hwnd(target.hwnd) != target_pid)
    {
        *existing = None;
    }
}

fn merge_hidden_proxy_icon(
    app: &mut TrayAppItem,
    hidden_only: &[CapturedIcon],
    pid_of_hwnd: impl Fn(isize) -> u32,
) {
    let existing_owner_pid = app.target_pid.or_else(|| {
        app.native_target
            .as_ref()
            .map(|t| pid_of_hwnd(t.hwnd))
            .filter(|&pid| pid != 0)
    });
    if let Some(owner_pid) = existing_owner_pid {
        app.target_pid = Some(owner_pid);
        preserve_matching_native_target(&mut app.native_target, owner_pid, &pid_of_hwnd);
        if app.native_target.is_none() {
            if let Some(matched) = hidden_only
                .iter()
                .find(|icon| icon.pid == owner_pid && icon.target.is_valid_for(&app.exe_path))
            {
                app.native_target = Some(matched.target.clone());
            }
        }
        return;
    }

    if let Some(first_hidden) = hidden_only.first() {
        if first_hidden.pid != 0 {
            app.target_pid = Some(first_hidden.pid);
        }
        if first_hidden.target.is_valid_for(&app.exe_path) {
            app.native_target = Some(first_hidden.target.clone());
        } else {
            preserve_matching_native_target(&mut app.native_target, first_hidden.pid, &pid_of_hwnd);
        }
    }
}

fn merge_proxy_targets_with_canonicalizer(
    apps: &mut Vec<TrayAppItem>,
    snapshot: Vec<CapturedIcon>,
    canonicalize_key: impl Fn(&str) -> Option<String>,
) {
    let rank = |i: &CapturedIcon, exe_key: &str| {
        (
            i.target.is_valid_for(exe_key),
            !i.hidden,
            i.target.version,
            std::cmp::Reverse(i.target.u_id),
            std::cmp::Reverse(i.target.hwnd),
        )
    };

    // Deduplicate identical (exe_key, hwnd, u_id) captures while keeping distinct
    // tray icons sharing an executable (e.g. multiple AutoHotkey scripts).
    let mut deduped = HashMap::<(String, isize, u32), CapturedIcon>::new();
    for icon in snapshot {
        let exe_key = normalize_exe_path(&icon.exe_path).to_ascii_lowercase();
        let Some(name) = Path::new(&exe_key).file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_excluded_tray_exe(name) {
            continue;
        }
        let slot = (exe_key.clone(), icon.target.hwnd, icon.target.u_id);
        if deduped
            .get(&slot)
            .is_none_or(|prev| rank(&icon, &exe_key) > rank(prev, &exe_key))
        {
            deduped.insert(slot, icon);
        }
    }

    let mut grouped = HashMap::<String, Vec<CapturedIcon>>::new();
    for ((exe_key, _, _), icon) in deduped {
        grouped.entry(exe_key).or_default().push(icon);
    }

    let mut canonical_to_group = HashMap::<String, String>::new();
    for (exe_key, icons) in &mut grouped {
        icons.sort_by_key(|a| std::cmp::Reverse(rank(a, exe_key)));
        if let Some(canon) = canonicalize_key(exe_key) {
            canonical_to_group
                .entry(canon)
                .or_insert_with(|| exe_key.clone());
        }
    }

    let mut extra_apps = Vec::new();
    for app in apps.iter_mut() {
        let app_key = normalize_exe_path(&app.exe_path).to_ascii_lowercase();
        let group_key = if grouped.contains_key(&app_key) {
            Some(app_key.clone())
        } else {
            canonicalize_key(&app_key).and_then(|c| canonical_to_group.get(&c).cloned())
        };
        let Some(group_key) = group_key else {
            continue;
        };
        let Some(icons) = grouped.remove(&group_key) else {
            continue;
        };

        let (mut visible, hidden_only): (Vec<_>, Vec<_>) =
            icons.into_iter().partition(|icon| !icon.hidden);

        if !visible.is_empty() {
            let multiple_visible = visible.len() > 1;
            let first = visible.remove(0);
            if first.pid != 0 {
                app.target_pid = Some(first.pid);
            }
            if first.target.is_valid_for(&app.exe_path) {
                app.native_target = Some(first.target.clone());
            } else {
                preserve_matching_native_target(&mut app.native_target, first.pid, window_pid);
            }
            if !first.tooltip.is_empty() {
                let stem = Path::new(&app.exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let name_is_fallback_stem = app.name.is_empty() || app.name.eq_ignore_ascii_case(stem);
                if multiple_visible || name_is_fallback_stem {
                    app.name = first.tooltip;
                }
            }
            for extra in visible {
                let id = tray_icon_item_id(&group_key, &extra.target);
                extra_apps.push(tray_item_from_captured_icon(id, extra));
            }
        } else if !hidden_only.is_empty() {
            merge_hidden_proxy_icon(app, &hidden_only, window_pid);
        }
    }

    let start = apps.len();
    apps.extend(extra_apps);
    for (exe_key, icons) in grouped {
        let mut visible_idx = 0usize;
        for icon in icons {
            if icon.hidden {
                continue;
            }
            let id = if visible_idx == 0 {
                exe_key.clone()
            } else {
                tray_icon_item_id(&exe_key, &icon.target)
            };
            visible_idx += 1;
            apps.push(tray_item_from_captured_icon(id, icon));
        }
    }
    apps[start..].sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn pack_icon_rect_reply(message: u32, cursor: POINT) -> Option<LRESULT> {
    // Shell_NotifyIconGetRect asks for the size (2) and origin (1), then adds
    // them. Returning absolute right/bottom here doubles the cursor offset.
    let (x, y) = match message {
        1 => (cursor.x, cursor.y),
        2 => (1, 1),
        _ => return None,
    };
    Some(LRESULT(
        (x as u16 as usize | ((y as u16 as usize) << 16)) as isize,
    ))
}

fn menu_recently_invoked(now: u64, last: u64) -> bool {
    last != 0 && now.wrapping_sub(last) < 2000
}

// The OS marshals WM_COPYDATA for the duration of the synchronous call. Only
// retain owned fields and release the map lock before forwarding to Explorer.
// Keep this path strictly free of filesystem I/O so proxy shutdown can never stall.
unsafe fn inspect_copy_data(lp: LPARAM) -> Option<LRESULT> {
    if lp.0 == 0 {
        return None;
    }
    let cds = (lp.0 as *const COPYDATASTRUCT).read_unaligned();
    let size = cds.cbData as usize;
    if cds.lpData.is_null() || size == 0 || size > isize::MAX as usize {
        return None;
    }
    let data = std::slice::from_raw_parts(cds.lpData.cast::<u8>(), size);
    match cds.dwData {
        1 => {
            let update = parse_tray_update(data)?;
            let pid = if update.hwnd != 0 {
                window_pid(update.hwnd)
            } else {
                0
            };
            let mut icons = PROXY_ICONS.lock().unwrap_or_else(|e| e.into_inner());
            // A worker still finishing a timed send must not repopulate a cleared table.
            if !PROXY_STOPPING.load(Ordering::Relaxed) {
                apply_tray_update(&mut icons, update, pid, query_exe_for_pid_lexical);
            }
            None
        }
        3 if size >= 40
            && read_dword(data, 0)? == TRAY_SIGNATURE
            && menu_recently_invoked(
                GetTickCount64(),
                LAST_NATIVE_MENU.load(Ordering::Relaxed),
            ) =>
        {
            // WINNOTIFYICONIDENTIFIER starts with dwMagic, dwMessage.
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor).ok()?;
            pack_icon_rect_reply(read_dword(data, 4)?, cursor)
        }
        _ => None,
    }
}

const TRAY_CLASS: PCWSTR = w!("Shell_TrayWnd");
const TASKBAND_PROXY_CLASS: PCWSTR = w!("ChalzDockTaskbandProxy");
const TASKBAND_PROP: PCWSTR = w!("TaskbandHWND");
const FORWARD_TIMEOUT_MS: u32 = 500;
const SHUTDOWN_TIMEOUT_MS: u32 = FORWARD_TIMEOUT_MS + 200;
const MAX_SHARED_SECTION_BYTES: usize = 1024 * 1024;
const MAX_DEFERRED_SHARED_FREES: usize = 64;
const SHALLOCSHARED_MAGIC: u32 = 0xBAFF_1AFF;

// Empirically verified Windows 11 ITaskbarList3/4 wire messages on TaskbandHWND.
const TBM_MSG_50: u32 = WM_USER + 50;
const TBM_MSG_60: u32 = WM_USER + 60;
const TBM_SET_PROGRESS_VALUE: u32 = WM_USER + 64;
const TBM_SET_PROGRESS_STATE: u32 = WM_USER + 65;
const TBM_MSG_67: u32 = WM_USER + 67;
const TBM_MSG_68: u32 = WM_USER + 68;
const TBM_MSG_71: u32 = WM_USER + 71;
const TBM_MSG_72: u32 = WM_USER + 72;
const TBM_THUMBBAR_ADD: u32 = WM_USER + 76;
const TBM_THUMBBAR_UPDATE: u32 = WM_USER + 77;
const TBM_THUMBBAR_SET_IMAGELIST: u32 = WM_USER + 78;
const TBM_MSG_79: u32 = WM_USER + 79;
const TBM_SET_THUMBNAIL_TOOLTIP: u32 = WM_USER + 80;
const TBM_SET_THUMBNAIL_CLIP: u32 = WM_USER + 81;
const TBM_MSG_85: u32 = WM_USER + 85;
const TBM_MSG_87: u32 = WM_USER + 87;

const TASKBAND_FILTERED_MESSAGES: [u32; 16] = [
    TBM_MSG_50,
    TBM_MSG_60,
    TBM_SET_PROGRESS_VALUE,
    TBM_SET_PROGRESS_STATE,
    TBM_MSG_67,
    TBM_MSG_68,
    TBM_MSG_71,
    TBM_MSG_72,
    TBM_THUMBBAR_ADD,
    TBM_THUMBBAR_UPDATE,
    TBM_THUMBBAR_SET_IMAGELIST,
    TBM_MSG_79,
    TBM_SET_THUMBNAIL_TOOLTIP,
    TBM_SET_THUMBNAIL_CLIP,
    TBM_MSG_85,
    TBM_MSG_87,
];

static TASKBAR_CREATED: LazyLock<u32> =
    LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
static TASKBAR_BUTTON_CREATED: LazyLock<u32> =
    LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
static SHELLHOOK_MSG: LazyLock<u32> =
    LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) });

static TASKBAND_PROXY_HWND: AtomicIsize = AtomicIsize::new(0);
static REAL_TASKBAND_HWND: AtomicIsize = AtomicIsize::new(0);
static EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
static EXPLORER_CREATION_TIME: AtomicU64 = AtomicU64::new(0);

type ShAllocSharedFn = unsafe extern "system" fn(*const c_void, u32, u32) -> HANDLE;
type ShLockSharedFn = unsafe extern "system" fn(HANDLE, u32) -> *mut c_void;
type ShUnlockSharedFn = unsafe extern "system" fn(*mut c_void) -> BOOL;
type ShFreeSharedFn = unsafe extern "system" fn(HANDLE, u32) -> BOOL;
type NtQuerySectionFn =
    unsafe extern "system" fn(HANDLE, u32, *mut c_void, usize, *mut usize) -> i32;

#[repr(C)]
struct SectionBasicInformation {
    base_address: *mut c_void,
    allocation_attributes: u32,
    _pad: u32,
    maximum_size: i64,
}

struct SharedMemFns {
    alloc: ShAllocSharedFn,
    lock: ShLockSharedFn,
    unlock: ShUnlockSharedFn,
    free: ShFreeSharedFn,
    nt_query_section: Option<NtQuerySectionFn>,
}

static SHARED_MEM_FNS: LazyLock<Option<SharedMemFns>> = LazyLock::new(|| unsafe {
    let shlwapi = LoadLibraryW(w!("shlwapi.dll")).ok()?;
    let alloc = GetProcAddress(shlwapi, s!("SHAllocShared"))?;
    let lock = GetProcAddress(shlwapi, s!("SHLockShared"))?;
    let unlock = GetProcAddress(shlwapi, s!("SHUnlockShared"))?;
    let free = GetProcAddress(shlwapi, s!("SHFreeShared"))?;
    let nt_query_section = GetModuleHandleW(w!("ntdll.dll"))
        .ok()
        .and_then(|ntdll| GetProcAddress(ntdll, s!("NtQuerySection")))
        .map(|p| std::mem::transmute::<_, NtQuerySectionFn>(p));
    Some(SharedMemFns {
        alloc: std::mem::transmute::<_, ShAllocSharedFn>(alloc),
        lock: std::mem::transmute::<_, ShLockSharedFn>(lock),
        unlock: std::mem::transmute::<_, ShUnlockSharedFn>(unlock),
        free: std::mem::transmute::<_, ShFreeSharedFn>(free),
        nt_query_section,
    })
});

struct SharedLockGuard {
    ptr: *mut c_void,
    unlock: ShUnlockSharedFn,
}

impl Drop for SharedLockGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                let _ = (self.unlock)(self.ptr);
            }
        }
    }
}

struct SharedAllocGuard {
    handle: HANDLE,
    target_pid: u32,
    free: ShFreeSharedFn,
    disarmed: bool,
}

impl SharedAllocGuard {
    fn disarm(&mut self) {
        self.disarmed = true;
    }
}

impl Drop for SharedAllocGuard {
    fn drop(&mut self) {
        if !self.disarmed && !self.handle.0.is_null() {
            unsafe {
                let _ = (self.free)(self.handle, self.target_pid);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SharedFreeAction {
    FreeNow,
    DeferUntilProcessExit,
}

fn decide_shared_free_action(send_succeeded: bool, last_error_code: u32) -> SharedFreeAction {
    if send_succeeded || last_error_code == ERROR_INVALID_WINDOW_HANDLE.0 {
        SharedFreeAction::FreeNow
    } else {
        // Timeout or any ambiguous failure (e.g. 0 / unknown error): Explorer may still be
        // reading `h_exp`, so disarm and defer until that Explorer process exits.
        SharedFreeAction::DeferUntilProcessExit
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// Queries a live process's creation timestamp (100ns FILETIME ticks).
fn query_process_creation_time(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let _guard = ProcessGuard(handle);
        let mut exit_code = 0u32;
        if GetExitCodeProcess(handle, &mut exit_code).is_err()
            || exit_code != STILL_ACTIVE.0 as u32
        {
            return None;
        }
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok()?;
        let ticks = filetime_to_u64(creation);
        (ticks != 0).then_some(ticks)
    }
}

/// Returns `true` only when the exact `(pid, expected_creation_time)` process instance is
/// confirmed terminated (never confuses a recycled PID or an access-denied live process).
fn is_process_instance_terminated(pid: u32, expected_creation_time: u64) -> bool {
    if pid == 0 {
        return true;
    }
    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) => h,
            // Only ERROR_INVALID_PARAMETER definitively proves the PID does not exist;
            // treat access-denied or any unrecognized OpenProcess error conservatively as alive.
            Err(err) if err.code() == ERROR_INVALID_PARAMETER.to_hresult() => return true,
            Err(_) => return false,
        };
        let _guard = ProcessGuard(handle);
        let mut exit_code = 0u32;
        if GetExitCodeProcess(handle, &mut exit_code).is_ok()
            && exit_code != STILL_ACTIVE.0 as u32
        {
            return true;
        }
        if expected_creation_time != 0 {
            let mut creation = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
                let live_creation = filetime_to_u64(creation);
                if live_creation != 0 && live_creation != expected_creation_time {
                    return true;
                }
            }
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DeferredSharedEntry {
    handle_raw: isize,
    explorer_pid: u32,
    explorer_creation_time: u64,
}

/// Tracks disarmed `SHAllocShared` handles after `SendMessageTimeoutW` returned `ERROR_TIMEOUT`.
///
/// Entries are held until the exact `(explorer_pid, explorer_creation_time)` process terminates,
/// at which point Windows has already torn down its handle table so the entry is simply reaped
/// without ever calling `SHFreeShared` on a live timed-out or recycled PID. Capacity is reserved
/// BEFORE calling `SHAllocShared`, so timed-out handles can never be silently dropped.
#[derive(Default)]
struct DeferredSharedFreeQueue {
    entries: VecDeque<DeferredSharedEntry>,
    reserved: usize,
}

impl DeferredSharedFreeQueue {
    fn reap_terminated(&mut self, mut is_terminated: impl FnMut(u32, u64) -> bool) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|e| !is_terminated(e.explorer_pid, e.explorer_creation_time));
        before - self.entries.len()
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn occupied(&self) -> usize {
        self.entries.len() + self.reserved
    }

    fn try_reserve_slot(&mut self, is_terminated: impl FnMut(u32, u64) -> bool) -> bool {
        self.reap_terminated(is_terminated);
        if self.occupied() >= MAX_DEFERRED_SHARED_FREES {
            return false;
        }
        self.reserved += 1;
        true
    }

    fn commit_reserved(
        &mut self,
        handle_raw: isize,
        explorer_pid: u32,
        explorer_creation_time: u64,
    ) {
        debug_assert!(self.reserved > 0);
        if self.reserved > 0 {
            self.reserved -= 1;
        }
        if handle_raw != 0 && explorer_pid != 0 {
            self.entries.push_back(DeferredSharedEntry {
                handle_raw,
                explorer_pid,
                explorer_creation_time,
            });
        }
    }

    fn release_reserved(&mut self) {
        debug_assert!(self.reserved > 0);
        if self.reserved > 0 {
            self.reserved -= 1;
        }
    }
}

static DEFERRED_SHARED_FREES: LazyLock<Mutex<DeferredSharedFreeQueue>> =
    LazyLock::new(Mutex::default);
static DEFERRED_SHARED_FREE_COUNT: AtomicUsize = AtomicUsize::new(0);

struct DeferredSlotReservation {
    active: bool,
}

impl DeferredSlotReservation {
    fn try_reserve() -> Option<Self> {
        let ok = {
            let mut q = DEFERRED_SHARED_FREES
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let ok = q.try_reserve_slot(is_process_instance_terminated);
            DEFERRED_SHARED_FREE_COUNT.store(q.len(), Ordering::Release);
            ok
        };
        ok.then(|| Self { active: true })
    }

    fn commit(mut self, handle: HANDLE, explorer_pid: u32, explorer_creation_time: u64) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut q = DEFERRED_SHARED_FREES
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        q.commit_reserved(handle.0 as isize, explorer_pid, explorer_creation_time);
        DEFERRED_SHARED_FREE_COUNT.store(q.len(), Ordering::Release);
    }
}

impl Drop for DeferredSlotReservation {
    fn drop(&mut self) {
        if self.active {
            self.active = false;
            let mut q = DEFERRED_SHARED_FREES
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            q.release_reserved();
            DEFERRED_SHARED_FREE_COUNT.store(q.len(), Ordering::Release);
        }
    }
}

fn reap_terminated_deferred_shared_entries() {
    if DEFERRED_SHARED_FREE_COUNT.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut q = DEFERRED_SHARED_FREES
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    q.reap_terminated(is_process_instance_terminated);
    DEFERRED_SHARED_FREE_COUNT.store(q.len(), Ordering::Release);
}

/// Safely reads exact bytes from this process's own address space via `ReadProcessMemory`
/// instead of constructing raw Rust slices over external `SHLockShared` memory.
unsafe fn read_own_memory_exact(src_ptr: *const c_void, dst: &mut [u8]) -> bool {
    if src_ptr.is_null() || dst.is_empty() {
        return false;
    }
    let mut bytes_read = 0usize;
    ReadProcessMemory(
        GetCurrentProcess(),
        src_ptr,
        dst.as_mut_ptr() as *mut c_void,
        dst.len(),
        Some(&mut bytes_read),
    )
    .is_ok()
        && bytes_read == dst.len()
}

thread_local! {
    static IN_TASKBAND_SYNC_FORWARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct SyncForwardGuard;

impl SyncForwardGuard {
    fn try_enter() -> Option<Self> {
        IN_TASKBAND_SYNC_FORWARD.with(|flag| {
            if flag.get() {
                None
            } else {
                flag.set(true);
                Some(Self)
            }
        })
    }
}

impl Drop for SyncForwardGuard {
    fn drop(&mut self) {
        IN_TASKBAND_SYNC_FORWARD.with(|flag| flag.set(false));
    }
}

fn is_readable_page_protect(protect: u32) -> bool {
    if protect == 0 || (protect & (PAGE_GUARD.0 | PAGE_NOACCESS.0)) != 0 {
        return false;
    }
    let base = protect & 0xFF;
    matches!(
        base,
        x if x == PAGE_READONLY.0
            || x == PAGE_READWRITE.0
            || x == PAGE_WRITECOPY.0
            || x == PAGE_EXECUTE_READ.0
            || x == PAGE_EXECUTE_READWRITE.0
            || x == PAGE_EXECUTE_WRITECOPY.0
    )
}

/// Validates exact per-message wire payloads strictly within an owned byte buffer
/// copied from `SHLockShared`. Rejects truncated, overflowing, or unknown payloads.
fn validate_shared_payload(msg: u32, owned: &[u8]) -> Option<&[u8]> {
    if owned.is_empty() || owned.len() > MAX_SHARED_SECTION_BYTES {
        return None;
    }
    match msg {
        TBM_SET_THUMBNAIL_CLIP => {
            // RECT = 4 * i32 = 16 bytes
            const RECT_BYTES: usize = 16;
            owned.get(..RECT_BYTES)
        }
        TBM_SET_THUMBNAIL_TOOLTIP | TBM_MSG_85 => {
            // Bounded NUL-terminated UTF-16 string strictly within `owned`
            if owned.len() < 2 {
                return None;
            }
            let nul_idx = owned
                .as_chunks::<2>()
                .0
                .iter()
                .position(|&pair| u16::from_le_bytes(pair) == 0)?;
            let str_bytes = (nul_idx + 1) * 2;
            owned.get(..str_bytes)
        }
        TBM_THUMBBAR_ADD | TBM_THUMBBAR_UPDATE => {
            // u32 button count followed by `count` THUMBBUTTON structs
            if owned.len() < 4 {
                return None;
            }
            let count = u32::from_le_bytes(owned[0..4].try_into().ok()?) as usize;
            if count == 0 {
                return None;
            }
            let exact_len =
                4usize.checked_add(count.checked_mul(std::mem::size_of::<THUMBBUTTON>())?)?;
            owned.get(..exact_len)
        }
        // WM_USER + 78 with lp != 0 carries an opaque serialized HIMAGELIST with no documented
        // wire length framing; reject rather than guessing its byte length.
        TBM_THUMBBAR_SET_IMAGELIST => None,
        _ => None,
    }
}

/// Resolves a strict, validated byte bound for an `SHLockShared` pointer without ever falling
/// back to raw `VirtualQuery` region size:
/// 1. Queries `NtQuerySection(lp, SectionBasicInformation)` when `lp` is a raw NT Section handle
///    (rejecting zero, overflow, or sizes exceeding `MAX_SHARED_SECTION_BYTES` or committed region).
/// 2. On Windows 10/11 where `SHAllocShared` returns a `GlobalAtom` (cross-process) or heap
///    pointer (in-process) rather than a kernel Section handle, verifies the `SHAllocShared`
///    16-byte header (`magic == 0xBAFF_1AFF`, `dest_pid == own_pid`) strictly inside the same
///    committed readable page and bounded by `MAX_SHARED_SECTION_BYTES` and `region_avail`.
unsafe fn resolve_shared_copy_bound(
    fns: &SharedMemFns,
    caller_handle: HANDLE,
    ptr: *mut c_void,
    own_pid: u32,
) -> Option<usize> {
    let mut mbi = MEMORY_BASIC_INFORMATION::default();
    let vq = VirtualQuery(
        Some(ptr as *const c_void),
        &mut mbi,
        std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
    );
    if vq == 0 || mbi.State != MEM_COMMIT || !is_readable_page_protect(mbi.Protect.0) {
        return None;
    }
    let region_end = (mbi.BaseAddress as usize).checked_add(mbi.RegionSize)?;
    let region_avail = region_end.checked_sub(ptr as usize)?;
    if region_avail == 0 {
        return None;
    }

    if let Some(nt_query) = fns.nt_query_section {
        let mut sbi = SectionBasicInformation {
            base_address: std::ptr::null_mut(),
            allocation_attributes: 0,
            _pad: 0,
            maximum_size: 0,
        };
        let mut ret_len = 0usize;
        let status = nt_query(
            caller_handle,
            0,
            &mut sbi as *mut SectionBasicInformation as *mut c_void,
            std::mem::size_of::<SectionBasicInformation>(),
            &mut ret_len,
        );
        if status >= 0 {
            let max_size = usize::try_from(sbi.maximum_size).ok()?;
            if max_size == 0 || max_size > MAX_SHARED_SECTION_BYTES || max_size > region_avail {
                return None;
            }
            return Some(max_size);
        }
    }

    // Windows 10/11 SHAllocShared encodes cross-process shared sections via a GlobalAtom
    // (0xC000..0xFFFF) and in-process blocks via heap pointers, so NtQuerySection returns
    // STATUS_INVALID_HANDLE. Read the 16-byte header safely via ReadProcessMemory only when
    // it lies inside the same committed readable region and matches both magic and own_pid.
    if (ptr as usize) >= (mbi.BaseAddress as usize).saturating_add(16) {
        let mut hdr_bytes = [0u8; 16];
        let hdr_ptr = (ptr as usize - 16) as *const c_void;
        if read_own_memory_exact(hdr_ptr, &mut hdr_bytes) {
            let hdr_size = u32::from_le_bytes(hdr_bytes[0..4].try_into().unwrap()) as usize;
            let hdr_magic = u32::from_le_bytes(hdr_bytes[4..8].try_into().unwrap());
            let hdr_dest_pid = u32::from_le_bytes(hdr_bytes[12..16].try_into().unwrap());
            if hdr_magic == SHALLOCSHARED_MAGIC
                && hdr_dest_pid == own_pid
                && hdr_size > 0
                && hdr_size <= MAX_SHARED_SECTION_BYTES
                && hdr_size <= region_avail
            {
                return Some(hdr_size);
            }
        }
    }

    None
}

unsafe fn remarshal_and_send_shared(
    target_hwnd: HWND,
    target_pid: u32,
    target_creation_time: u64,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    if lp.0 == 0 {
        let mut res = 0usize;
        if SendMessageTimeoutW(
            target_hwnd,
            msg,
            wp,
            lp,
            SMTO_ABORTIFHUNG,
            FORWARD_TIMEOUT_MS,
            Some(&mut res),
        ) == LRESULT(0)
        {
            return LRESULT(0);
        }
        return LRESULT(res as isize);
    }

    // Reject unknown non-zero payloads early before locking caller shared memory.
    if msg == TBM_THUMBBAR_SET_IMAGELIST {
        return LRESULT(0);
    }

    // Reserve a deferred-cleanup slot BEFORE allocating Explorer shared memory so a
    // timed-out handle can never be silently dropped if the bounded queue is full.
    let Some(slot_reservation) = DeferredSlotReservation::try_reserve() else {
        return LRESULT(0);
    };

    let Some(fns) = SHARED_MEM_FNS.as_ref() else {
        return LRESULT(0);
    };
    let own_pid = std::process::id();
    let caller_handle = HANDLE(lp.0 as *mut c_void);
    let ptr = (fns.lock)(caller_handle, own_pid);
    if ptr.is_null() {
        return LRESULT(0);
    }
    let lock_guard = SharedLockGuard {
        ptr,
        unlock: fns.unlock,
    };

    let Some(bound_len) = resolve_shared_copy_bound(fns, caller_handle, ptr, own_pid) else {
        return LRESULT(0);
    };
    // Safely copy locked payload via ReadProcessMemory into an owned Vec<u8> before unlocking `lp`.
    let mut owned = vec![0u8; bound_len];
    let copied = read_own_memory_exact(ptr as *const c_void, &mut owned);
    // Unlock caller's shared pointer immediately; NEVER call SHFreeShared on caller's handle.
    drop(lock_guard);
    if !copied {
        return LRESULT(0);
    }

    let Some(valid_payload) = validate_shared_payload(msg, &owned) else {
        return LRESULT(0);
    };
    let Ok(copy_len_u32) = u32::try_from(valid_payload.len()) else {
        return LRESULT(0);
    };

    let h_exp = (fns.alloc)(valid_payload.as_ptr() as *const c_void, copy_len_u32, target_pid);
    if h_exp.0.is_null() {
        return LRESULT(0);
    }
    let mut exp_guard = SharedAllocGuard {
        handle: h_exp,
        target_pid,
        free: fns.free,
        disarmed: false,
    };

    let mut res = 0usize;
    SetLastError(WIN32_ERROR(0));
    let send_ok = SendMessageTimeoutW(
        target_hwnd,
        msg,
        wp,
        LPARAM(h_exp.0 as isize),
        SMTO_ABORTIFHUNG,
        FORWARD_TIMEOUT_MS,
        Some(&mut res),
    ) != LRESULT(0);
    let last_err = if send_ok { 0 } else { GetLastError().0 };

    match decide_shared_free_action(send_ok, last_err) {
        SharedFreeAction::FreeNow => {
            drop(exp_guard);
            drop(slot_reservation);
            if send_ok {
                LRESULT(res as isize)
            } else {
                LRESULT(0)
            }
        }
        SharedFreeAction::DeferUntilProcessExit => {
            // Explorer timed out and may still read `h_exp`; hold in the pre-reserved slot
            // until this exact Explorer process terminates (never UAF, never free recycled PID).
            exp_guard.disarm();
            slot_reservation.commit(h_exp, target_pid, target_creation_time);
            LRESULT(0)
        }
    }
}

fn is_valid_taskband_target(
    tb_raw: isize,
    proxy_raw: isize,
    expected_explorer_pid: u32,
    actual_tb_pid: u32,
    own_pid: u32,
    is_window: bool,
) -> bool {
    tb_raw != 0
        && tb_raw != proxy_raw
        && is_window
        && expected_explorer_pid != 0
        && expected_explorer_pid != own_pid
        && actual_tb_pid == expected_explorer_pid
}

unsafe fn refresh_real_taskband() -> (HWND, u32, u64) {
    let tb_proxy = TASKBAND_PROXY_HWND.load(Ordering::Relaxed);
    let own_pid = std::process::id();
    let Some(explorer_tray) = find_explorer_shell_tray_wnd() else {
        REAL_TASKBAND_HWND.store(0, Ordering::Relaxed);
        EXPLORER_PID.store(0, Ordering::Relaxed);
        EXPLORER_CREATION_TIME.store(0, Ordering::Relaxed);
        return (HWND::default(), 0, 0);
    };
    let explorer_tray_pid = window_pid(explorer_tray.0 as isize);
    let prop = GetPropW(explorer_tray, TASKBAND_PROP);
    let real_tb = HWND(prop.0);
    let real_raw = real_tb.0 as isize;
    let is_win = real_raw != 0 && IsWindow(real_tb).as_bool();
    let actual_tb_pid = if is_win { window_pid(real_raw) } else { 0 };
    if !is_valid_taskband_target(
        real_raw,
        tb_proxy,
        explorer_tray_pid,
        actual_tb_pid,
        own_pid,
        is_win,
    ) {
        REAL_TASKBAND_HWND.store(0, Ordering::Relaxed);
        EXPLORER_PID.store(0, Ordering::Relaxed);
        EXPLORER_CREATION_TIME.store(0, Ordering::Relaxed);
        return (HWND::default(), 0, 0);
    }
    let creation_time = query_process_creation_time(explorer_tray_pid).unwrap_or(0);
    REAL_TASKBAND_HWND.store(real_raw, Ordering::Relaxed);
    EXPLORER_PID.store(explorer_tray_pid, Ordering::Relaxed);
    EXPLORER_CREATION_TIME.store(creation_time, Ordering::Relaxed);
    (real_tb, explorer_tray_pid, creation_time)
}

unsafe fn resolve_real_taskband_target(proxy_hwnd: HWND) -> Option<(HWND, u32, u64)> {
    let own_pid = std::process::id();
    let proxy_raw = proxy_hwnd.0 as isize;
    let cached_raw = REAL_TASKBAND_HWND.load(Ordering::Relaxed);
    let cached_pid = EXPLORER_PID.load(Ordering::Relaxed);
    let cached_creation = EXPLORER_CREATION_TIME.load(Ordering::Relaxed);
    let cached = HWND(cached_raw as *mut c_void);
    if cached_raw != 0 {
        let is_win = IsWindow(cached).as_bool();
        let actual_pid = if is_win { window_pid(cached_raw) } else { 0 };
        if is_valid_taskband_target(cached_raw, proxy_raw, cached_pid, actual_pid, own_pid, is_win)
        {
            return Some((cached, cached_pid, cached_creation));
        }
    }
    let (tb, tray_pid, creation_time) = refresh_real_taskband();
    let tb_raw = tb.0 as isize;
    let is_win = tb_raw != 0 && IsWindow(tb).as_bool();
    let actual_pid = if is_win { window_pid(tb_raw) } else { 0 };
    if is_valid_taskband_target(tb_raw, proxy_raw, tray_pid, actual_pid, own_pid, is_win) {
        Some((tb, tray_pid, creation_time))
    } else {
        None
    }
}

unsafe fn sync_taskband_prop(proxy_hwnd: HWND) {
    let (real_tb, _, _) = refresh_real_taskband();
    let tb_proxy = HWND(TASKBAND_PROXY_HWND.load(Ordering::Relaxed) as *mut c_void);
    if !tb_proxy.0.is_null() && IsWindow(tb_proxy).as_bool() {
        let _ = SetPropW(proxy_hwnd, TASKBAND_PROP, HANDLE(tb_proxy.0));
    } else if real_tb.0.is_null() {
        let _ = RemovePropW(proxy_hwnd, TASKBAND_PROP);
    } else {
        let _ = SetPropW(proxy_hwnd, TASKBAND_PROP, HANDLE(real_tb.0));
    }
}

unsafe fn destroy_taskband_proxy_if_alive() {
    let raw = TASKBAND_PROXY_HWND.swap(0, Ordering::Relaxed);
    if raw != 0 {
        let tb = HWND(raw as *mut c_void);
        if IsWindow(tb).as_bool() {
            let _ = DestroyWindow(tb);
        }
    }
    live_progress_tracker().clear();
}

unsafe fn create_taskband_proxy(instance: HINSTANCE) -> Option<HWND> {
    let class = WNDCLASSW {
        hInstance: instance,
        lpfnWndProc: Some(taskband_proxy_proc),
        lpszClassName: TASKBAND_PROXY_CLASS,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        // Class may already be registered in rare race conditions; still attempt creation.
    }
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        TASKBAND_PROXY_CLASS,
        None,
        WS_POPUP,
        -32000,
        -32000,
        0,
        0,
        None,
        None,
        instance,
        None,
    )
    .ok()?;
    for msg in TASKBAND_FILTERED_MESSAGES {
        let _ = ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, None);
    }
    let shellhook = *SHELLHOOK_MSG;
    if shellhook != 0 {
        let _ = ChangeWindowMessageFilterEx(hwnd, shellhook, MSGFLT_ALLOW, None);
    }
    TASKBAND_PROXY_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    Some(hwnd)
}

unsafe fn broadcast_taskbar_button_created(own_pid: u32) -> usize {
    let msg = *TASKBAR_BUTTON_CREATED;
    if msg == 0 {
        return 0;
    }
    let explorer_pid = {
        let cached = EXPLORER_PID.load(Ordering::Relaxed);
        if cached != 0 {
            cached
        } else {
            find_explorer_shell_tray_wnd()
                .map(|h| window_pid(h.0 as isize))
                .unwrap_or(0)
        }
    };

    struct BroadcastCtx {
        msg: u32,
        own_pid: u32,
        explorer_pid: u32,
        sent: usize,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ctx = &mut *(lparam.0 as *mut BroadcastCtx);
        let pid = window_pid(hwnd.0 as isize);
        if pid == 0 || pid == ctx.own_pid || (ctx.explorer_pid != 0 && pid == ctx.explorer_pid) {
            return BOOL(1);
        }
        if PostMessageW(hwnd, ctx.msg, WPARAM(0), LPARAM(0)).is_ok() {
            ctx.sent += 1;
        }
        BOOL(1)
    }

    let mut ctx = BroadcastCtx {
        msg,
        own_pid,
        explorer_pid,
        sent: 0,
    };
    let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut BroadcastCtx as isize));
    ctx.sent
}

unsafe extern "system" fn taskband_proxy_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        TBM_SET_PROGRESS_VALUE => {
            if !PROXY_STOPPING.load(Ordering::Relaxed) {
                live_progress_tracker().record_value(wp.0 as isize, lp.0 as usize);
            }
            if let Some((real_tb, _, _)) = resolve_real_taskband_target(hwnd) {
                let _ = PostMessageW(real_tb, msg, wp, lp);
            }
            LRESULT(0)
        }
        TBM_SET_PROGRESS_STATE => {
            if !PROXY_STOPPING.load(Ordering::Relaxed) {
                live_progress_tracker().record_state(wp.0 as isize, lp.0 as usize);
            }
            if let Some((real_tb, _, _)) = resolve_real_taskband_target(hwnd) {
                let _ = PostMessageW(real_tb, msg, wp, lp);
            }
            LRESULT(0)
        }
        TBM_MSG_67 | TBM_MSG_68 | TBM_MSG_71 | TBM_MSG_72 | TBM_MSG_87 => {
            if let Some((real_tb, _, _)) = resolve_real_taskband_target(hwnd) {
                let _ = PostMessageW(real_tb, msg, wp, lp);
            }
            LRESULT(0)
        }
        TBM_MSG_50 | TBM_MSG_60 | TBM_MSG_79 => {
            let Some(_reentrancy_guard) = SyncForwardGuard::try_enter() else {
                return LRESULT(0);
            };
            let Some((real_tb, _, _)) = resolve_real_taskband_target(hwnd) else {
                return LRESULT(0);
            };
            let mut res = 0usize;
            if SendMessageTimeoutW(
                real_tb,
                msg,
                wp,
                lp,
                SMTO_ABORTIFHUNG,
                FORWARD_TIMEOUT_MS,
                Some(&mut res),
            ) == LRESULT(0)
            {
                return LRESULT(0);
            }
            LRESULT(res as isize)
        }
        TBM_THUMBBAR_ADD
        | TBM_THUMBBAR_UPDATE
        | TBM_THUMBBAR_SET_IMAGELIST
        | TBM_SET_THUMBNAIL_TOOLTIP
        | TBM_SET_THUMBNAIL_CLIP
        | TBM_MSG_85 => {
            let Some(_reentrancy_guard) = SyncForwardGuard::try_enter() else {
                return LRESULT(0);
            };
            let Some((real_tb, explorer_pid, explorer_creation_time)) =
                resolve_real_taskband_target(hwnd)
            else {
                return LRESULT(0);
            };
            remarshal_and_send_shared(
                real_tb,
                explorer_pid,
                explorer_creation_time,
                msg,
                wp,
                lp,
            )
        }
        _ if *SHELLHOOK_MSG != 0 && msg == *SHELLHOOK_MSG => {
            let Some(_reentrancy_guard) = SyncForwardGuard::try_enter() else {
                return LRESULT(0);
            };
            let Some((real_tb, _, _)) = resolve_real_taskband_target(hwnd) else {
                return LRESULT(0);
            };
            let mut res = 0usize;
            if SendMessageTimeoutW(
                real_tb,
                msg,
                wp,
                lp,
                SMTO_ABORTIFHUNG,
                FORWARD_TIMEOUT_MS,
                Some(&mut res),
            ) == LRESULT(0)
            {
                return LRESULT(0);
            }
            LRESULT(res as isize)
        }
        WM_DESTROY => {
            let _ = TASKBAND_PROXY_HWND.compare_exchange(
                hwnd.0 as isize,
                0,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// WM_COPYDATA has a separate handler. Focus changes belong to this process,
// and Explorer already receives registered broadcasts directly.
fn should_forward_proxy_message(msg: u32) -> bool {
    matches!(msg, WM_COMMAND | WM_USER..0xC000)
}

unsafe fn raise_proxy(hwnd: HWND) -> windows::core::Result<()> {
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    )
}

unsafe fn forward_to_explorer(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(real) = find_explorer_shell_tray_wnd().filter(|&real| real != hwnd) else {
        return LRESULT(0);
    };
    if msg == WM_USER + 372 {
        return LRESULT(PostMessageW(real, msg, wp, lp).is_ok() as isize);
    }
    let Some(_reentrancy_guard) = SyncForwardGuard::try_enter() else {
        return LRESULT(0);
    };
    let mut result = 0;
    if SendMessageTimeoutW(
        real,
        msg,
        wp,
        lp,
        SMTO_ABORTIFHUNG,
        FORWARD_TIMEOUT_MS,
        Some(&mut result),
    ) == LRESULT(0)
    {
        return LRESULT(0);
    }
    LRESULT(result as isize)
}

unsafe fn post_taskbar_created_to_message_windows(
    msg: u32,
    only_pid: Option<u32>,
    skip_pids: &[u32],
) -> usize {
    let mut sent = 0usize;
    let mut prev = HWND::default();
    for _ in 0..4096 {
        let Ok(hwnd) = FindWindowExW(HWND_MESSAGE, prev, PCWSTR::null(), PCWSTR::null()) else {
            break;
        };
        if hwnd.0.is_null() {
            break;
        }
        prev = hwnd;
        let pid = window_pid(hwnd.0 as isize);
        if pid == 0 || skip_pids.contains(&pid) {
            continue;
        }
        if let Some(target) = only_pid {
            if pid != target {
                continue;
            }
        }
        if PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0)).is_ok() {
            sent += 1;
        }
    }
    sent
}

unsafe fn broadcast_taskbar_created(own_pid: u32) {
    let msg = *TASKBAR_CREATED;
    let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));

    // HWND_BROADCAST skips message-only windows (HWND_MESSAGE). Many modern tray apps
    // (Electron/Chromium, Qt, Rust tray-icon, Go systray, custom Win32/AHK helpers)
    // host their tray callback window under HWND_MESSAGE, so notify them directly.
    let explorer_pid = find_explorer_shell_tray_wnd()
        .map(|h| window_pid(h.0 as isize))
        .unwrap_or(0);
    let _ = post_taskbar_created_to_message_windows(msg, None, &[own_pid, explorer_pid]);
}

unsafe extern "system" fn tray_proxy_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            inspect_copy_data(lp).unwrap_or_else(|| forward_to_explorer(hwnd, msg, wp, lp))
        }
        WM_TIMER => {
            let cached_raw = REAL_TASKBAND_HWND.load(Ordering::Relaxed);
            let cached_pid = EXPLORER_PID.load(Ordering::Relaxed);
            let cached_tb = HWND(cached_raw as *mut c_void);
            let cached_valid = cached_raw != 0
                && IsWindow(cached_tb).as_bool()
                && window_pid(cached_raw) == cached_pid;
            if !cached_valid {
                sync_taskband_prop(hwnd);
            }
            reap_terminated_deferred_shared_entries();
            // Usually the first match is us. Avoid process queries and Z-order
            // changes on that fast path.
            if FindWindowExW(None, None, TRAY_CLASS, None).ok() != Some(hwnd) {
                if let Some(real) = find_explorer_shell_tray_wnd() {
                    let mut previous = HWND::default();
                    for _ in 0..32 {
                        let Ok(next) = FindWindowExW(None, previous, TRAY_CLASS, None) else {
                            break;
                        };
                        if next == hwnd {
                            break;
                        }
                        if next == real {
                            sync_taskband_prop(hwnd);
                            let _ = raise_proxy(hwnd);
                            break;
                        }
                        previous = next;
                    }
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = RemovePropW(hwnd, TASKBAND_PROP);
            destroy_taskband_proxy_if_alive();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ if msg == *TASKBAR_CREATED => {
            sync_taskband_prop(hwnd);
            let _ = raise_proxy(hwnd);
            LRESULT(0)
        }
        _ if should_forward_proxy_message(msg) => forward_to_explorer(hwnd, msg, wp, lp),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub struct TrayProxyService {
    hwnd: HWND,
    worker: Option<JoinHandle<()>>,
}

impl TrayProxyService {
    pub fn start() -> Option<Self> {
        Self::spawn(true)
    }

    fn spawn(discover: bool) -> Option<Self> {
        // A rendezvous lets a late worker notice a startup timeout and clean up.
        let (ready, rx) = mpsc::sync_channel(0);
        let worker = thread::Builder::new()
            .name("chalzdock-tray-proxy".into())
            .spawn(move || unsafe { run_tray_proxy(ready, discover) })
            .ok()?;
        let hwnd = HWND(rx.recv_timeout(Duration::from_secs(2)).ok()? as *mut c_void);
        Some(Self {
            hwnd,
            worker: Some(worker),
        })
    }
}

unsafe fn run_tray_proxy(ready: mpsc::SyncSender<isize>, discover: bool) {
    let Ok(module) = GetModuleHandleW(None) else {
        return;
    };
    let instance = HINSTANCE(module.0);
    let class = WNDCLASSW {
        hInstance: instance,
        lpfnWndProc: Some(tray_proxy_proc),
        lpszClassName: TRAY_CLASS,
        ..Default::default()
    };
    if *TASKBAR_CREATED == 0 || RegisterClassW(&class) == 0 {
        return;
    }
    PROXY_STOPPING.store(false, Ordering::Relaxed);
    let has_taskband_proxy = create_taskband_proxy(instance).is_some();
    if let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        TRAY_CLASS,
        None,
        WS_POPUP,
        -32000,
        -32000,
        0,
        0,
        None,
        None,
        instance,
        None,
    ) {
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, *TASKBAR_CREATED, MSGFLT_ALLOW, None);
        sync_taskband_prop(hwnd);
        if raise_proxy(hwnd).is_ok()
            && SetTimer(hwnd, 1, 500, None) != 0
            && ready.send(hwnd.0 as isize).is_ok()
        {
            if discover {
                let own_pid = std::process::id();
                broadcast_taskbar_created(own_pid);
                if has_taskband_proxy {
                    let _ = broadcast_taskbar_button_created(own_pid);
                }
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    destroy_taskband_proxy_if_alive();
    clear_proxy_state();
    let _ = UnregisterClassW(TASKBAND_PROXY_CLASS, instance);
    let _ = UnregisterClassW(TRAY_CLASS, instance);
}

fn clear_proxy_state() {
    PROXY_ICONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    LAST_NATIVE_MENU.store(0, Ordering::Relaxed);
    REAL_TASKBAND_HWND.store(0, Ordering::Relaxed);
    EXPLORER_PID.store(0, Ordering::Relaxed);
    EXPLORER_CREATION_TIME.store(0, Ordering::Relaxed);
    reap_terminated_deferred_shared_entries();
    live_progress_tracker().clear();
}

impl Drop for TrayProxyService {
    fn drop(&mut self) {
        PROXY_STOPPING.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            unsafe {
                let thread = HANDLE(worker.as_raw_handle());
                let id = GetThreadId(thread);
                if id != 0
                    && GetWindowThreadProcessId(self.hwnd, None) == id
                    && PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_err()
                {
                    let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                // Only join a signaled thread. Explorer may be stuck in a timed send.
                if WaitForSingleObject(thread, SHUTDOWN_TIMEOUT_MS) == WAIT_OBJECT_0 {
                    let _ = worker.join();
                }
            }
        }
        clear_proxy_state();
    }
}

struct RegCandidate {
    exe_path: String,
    file_name_lower: String,
    tooltip: String,
    snapshot_png: Option<Vec<u8>>,
    is_promoted: bool,
}

const TB_GETBUTTON: u32 = 0x0417;
const TB_BUTTONCOUNT: u32 = 0x0418;
const TBSTATE_HIDDEN: u8 = 0x08;
const MAX_TRAY_TOOLBAR_BUTTONS: usize = 128;
const ICON_STREAMS_HEADER_SIZE: usize = 20;
const ICON_STREAMS_ENTRY_SIZE: usize = 1640;
const ICON_STREAMS_PATH_BYTES: usize = 528;
const ICON_STREAMS_TOOLTIP_OFFSET: usize = 532;
const ICON_STREAMS_TOOLTIP_BYTES: usize = 512;

#[repr(C)]
#[derive(Clone, Copy)]
struct TbButton {
    i_bitmap: i32,
    id_command: i32,
    fs_state: u8,
    fs_style: u8,
    #[cfg(target_pointer_width = "64")]
    b_reserved: [u8; 6],
    #[cfg(target_pointer_width = "32")]
    b_reserved: [u8; 2],
    dw_data: usize,
    i_string: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayData {
    hwnd: usize,
    u_id: u32,
    u_callback_message: u32,
    reserved: [u32; 2],
    h_icon: usize,
}

impl TrayData {
    fn native_target(&self, exe_path: &str) -> Option<NativeTrayTarget> {
        let target = NativeTrayTarget {
            hwnd: self.hwnd as isize,
            u_id: self.u_id,
            callback_msg: self.u_callback_message,
            // Explorer's private TRAYDATA has no documented uVersion offset.
            // Leave both reserved words opaque. Zero selects compatibility dispatch.
            version: 0,
        };
        target.is_valid_for(exe_path).then_some(target)
    }
}

struct ProcessGuard(HANDLE);

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct RemoteAllocGuard<'a> {
    process: &'a ProcessGuard,
    ptr: *mut c_void,
    timed_out: bool,
}

impl RemoteAllocGuard<'_> {
    fn disarm(&mut self) {
        self.timed_out = true;
    }
}

impl Drop for RemoteAllocGuard<'_> {
    fn drop(&mut self) {
        if !self.timed_out && !self.ptr.is_null() {
            unsafe {
                let _ = VirtualFreeEx(self.process.0, self.ptr, 0, MEM_RELEASE);
            }
        }
    }
}

/// Enumerates real running notification-area tray apps.
/// Uses Windows 11 `HKCU\Control Panel\NotifyIconSettings` when present, falling back on
/// Windows 10 to live `ToolbarWindow32` enumeration and then `TrayNotify\IconStreams`.
pub fn enumerate_running_tray_apps() -> Vec<TrayAppItem> {
    let mut apps = enumerate_shell_tray_apps();
    attach_proxy_targets(&mut apps);
    apps
}

fn enumerate_shell_tray_apps() -> Vec<TrayAppItem> {
    let win11_candidates = read_notify_icon_settings();
    if !win11_candidates.is_empty() {
        let apps = candidates_to_tray_apps(win11_candidates);
        if apps.is_empty() {
            return apps;
        }
        return enumerate_win10_toolbar_tray_apps(Some(apps));
    }

    let live_win10 = enumerate_win10_toolbar_tray_apps(None);
    if !live_win10.is_empty() {
        return live_win10;
    }

    let win10_candidates = read_win10_icon_streams();
    if win10_candidates.is_empty() {
        return Vec::new();
    }
    candidates_to_tray_apps(win10_candidates)
}

fn candidates_to_tray_apps(candidates: Vec<RegCandidate>) -> Vec<TrayAppItem> {
    let wanted_names: HashSet<String> = candidates
        .iter()
        .map(|c| c.file_name_lower.clone())
        .collect();
    let running_paths = running_process_paths(&wanted_names);
    candidates_to_tray_apps_with_running(candidates, &running_paths)
}

fn candidates_to_tray_apps_with_running(
    candidates: Vec<RegCandidate>,
    running_paths: &HashSet<String>,
) -> Vec<TrayAppItem> {
    if running_paths.is_empty() {
        return Vec::new();
    }

    let mut seen_keys = HashSet::new();
    let mut apps = Vec::new();

    for cand in candidates {
        let normalized = normalize_exe_path(&cand.exe_path);
        let lower_path = normalized.to_ascii_lowercase();
        let canonical_key = canonical_exe_key(&normalized);
        let matched = running_paths.contains(&lower_path)
            || canonical_key
                .as_ref()
                .is_some_and(|canon| running_paths.contains(canon));
        if !matched {
            continue;
        }
        let dedup_key = canonical_key.unwrap_or_else(|| lower_path.clone());
        if !seen_keys.insert(dedup_key) {
            continue;
        }
        let name = if !cand.tooltip.is_empty() {
            cand.tooltip
        } else {
            Path::new(&normalized)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string()
        };
        let icon_png = cand
            .snapshot_png
            .filter(|b| has_supported_icon_image_header(b));
        let icon_raw = if icon_png.is_none() {
            extract_tray_icon_if_local(&normalized)
        } else {
            None
        };
        apps.push(TrayAppItem {
            id: lower_path,
            name,
            exe_path: normalized,
            icon_png,
            icon_raw,
            native_target: None,
            target_pid: None,
        });
    }

    apps.sort_by_key(|a| a.name.to_ascii_lowercase());
    apps
}

/// Returns true when all callbacks were queued. The app decides whether to show a menu.
pub fn invoke_native_tray_context_menu(
    target: &NativeTrayTarget,
    expected_exe_path: &str,
    screen_x: i32,
    screen_y: i32,
) -> bool {
    if !target.is_valid_for(expected_exe_path) {
        return false;
    }
    let hwnd = HWND(target.hwnd as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0;
        let thread_id = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if thread_id == 0 || pid == 0 {
            return false;
        }
        let Some(path) = query_exe_for_pid(pid) else {
            return false;
        };
        if !exe_paths_match(&path, expected_exe_path) {
            return false;
        }

        // Focus is best effort: many tray icons use hidden callback windows.
        let _ = AllowSetForegroundWindow(pid);
        let _ = SetForegroundWindow(hwnd);
        let invoked = GetTickCount64();
        LAST_NATIVE_MENU.store(invoked, Ordering::Relaxed);
        for (wp, lp) in callback_messages_for_context_menu(target, screen_x, screen_y) {
            // A previous callback may have destroyed or replaced the window.
            let mut current_pid = 0;
            if GetWindowThreadProcessId(hwnd, Some(&mut current_pid)) != thread_id
                || current_pid != pid
                || PostMessageW(hwnd, target.callback_msg, wp, lp).is_err()
            {
                LAST_NATIVE_MENU.store(0, Ordering::Relaxed);
                return false;
            }
        }
    }
    true
}

/// Wakes a tray-resident app by posting the standard Shell left-click callback sequence
/// to its notification icon window. Returns true when all callbacks were queued.
pub fn invoke_native_tray_activate(
    target: &NativeTrayTarget,
    expected_exe_path: &str,
    screen_x: i32,
    screen_y: i32,
) -> bool {
    if !target.is_valid_for(expected_exe_path) {
        return false;
    }
    let hwnd = HWND(target.hwnd as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0;
        let thread_id = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if thread_id == 0 || pid == 0 {
            return false;
        }
        let Some(path) = query_exe_for_pid(pid) else {
            return false;
        };
        if !exe_paths_match(&path, expected_exe_path) {
            return false;
        }

        let _ = AllowSetForegroundWindow(pid);
        for (wp, lp) in callback_messages_for_activate(target, screen_x, screen_y) {
            let mut current_pid = 0;
            if GetWindowThreadProcessId(hwnd, Some(&mut current_pid)) != thread_id
                || current_pid != pid
                || PostMessageW(hwnd, target.callback_msg, wp, lp).is_err()
            {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TrayOpenPlan {
    FocusVisibleWindow(isize),
    WakeNativeTray {
        target: NativeTrayTarget,
        fallback_hidden_hwnd: Option<isize>,
    },
    RestoreHiddenWindow(isize),
    LaunchExecutable,
}

pub(crate) fn decide_tray_open(
    visible_hwnd: Option<isize>,
    native_target: Option<NativeTrayTarget>,
    hidden_hwnd: Option<isize>,
) -> TrayOpenPlan {
    if let Some(hwnd) = visible_hwnd {
        return TrayOpenPlan::FocusVisibleWindow(hwnd);
    }
    if let Some(target) = native_target {
        return TrayOpenPlan::WakeNativeTray {
            target,
            fallback_hidden_hwnd: hidden_hwnd,
        };
    }
    if let Some(hwnd) = hidden_hwnd {
        return TrayOpenPlan::RestoreHiddenWindow(hwnd);
    }
    TrayOpenPlan::LaunchExecutable
}

fn verified_pid_for_exe(pid: u32, expected_exe_path: &str) -> Option<u32> {
    if pid <= 4 {
        return None;
    }
    let path = query_exe_for_pid_lexical(pid)?;
    exe_paths_match(&path, expected_exe_path).then_some(pid)
}

fn verified_pid_for_target(target: &NativeTrayTarget, expected_exe_path: &str) -> Option<u32> {
    if !target.is_valid_for(expected_exe_path) {
        return None;
    }
    let hwnd = HWND(target.hwnd as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let pid = window_pid(target.hwnd);
        verified_pid_for_exe(pid, expected_exe_path)
    }
}

fn resolve_verified_target_pid(
    exe_path: &str,
    native_target: Option<&NativeTrayTarget>,
    target_pid: Option<u32>,
) -> Option<u32> {
    if let Some(target) = native_target {
        let hwnd_pid = verified_pid_for_target(target, exe_path)?;
        if let Some(expected_pid) = target_pid {
            if hwnd_pid != expected_pid {
                return None;
            }
        }
        return Some(hwnd_pid);
    }
    target_pid.and_then(|pid| verified_pid_for_exe(pid, exe_path))
}

fn foreground_window_matches_pid_and_exe(expected_pid: u32, expected_exe_path: &str) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.0.is_null() {
        return false;
    }
    let pid = window_pid(fg.0 as isize);
    if pid != expected_pid {
        return false;
    }
    query_exe_for_pid_lexical(pid).is_some_and(|p| exe_paths_match(&p, expected_exe_path))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TrayOpenScope {
    PidScoped {
        pid: u32,
        target: Option<NativeTrayTarget>,
    },
    ExeWide {
        target: Option<NativeTrayTarget>,
    },
    AbortStaleTarget,
}

fn select_tray_open_scope(
    native_target: Option<&NativeTrayTarget>,
    target_pid: Option<u32>,
    verified_pid: Option<u32>,
    exe_wide_live_targets: &[(u32, NativeTrayTarget)],
) -> TrayOpenScope {
    if native_target.is_some() || target_pid.is_some() {
        return match verified_pid {
            Some(pid) => TrayOpenScope::PidScoped {
                pid,
                target: native_target.cloned(),
            },
            None => TrayOpenScope::AbortStaleTarget,
        };
    }
    TrayOpenScope::ExeWide {
        target: exe_wide_live_targets.first().map(|(_, t)| t.clone()),
    }
}

fn should_consider_window_for_scope(window_pid: u32, scoped_pid: Option<u32>) -> bool {
    match scoped_pid {
        Some(expected) => window_pid == expected,
        None => true,
    }
}

fn select_retry_target_for_scope(
    scoped_pid: Option<u32>,
    failed_target: &NativeTrayTarget,
    live_candidates: &[(u32, NativeTrayTarget)],
) -> Option<NativeTrayTarget> {
    live_candidates
        .iter()
        .find(|(pid, target)| {
            should_consider_window_for_scope(*pid, scoped_pid) && target != failed_target
        })
        .map(|(_, target)| target.clone())
}

fn live_proxy_targets_for_exe(exe_path: &str) -> Vec<(u32, NativeTrayTarget)> {
    let mut snapshot = snapshot_live_proxy_icons();
    snapshot.retain(|icon| {
        !icon.hidden
            && icon.target.is_valid_for(&icon.exe_path)
            && exe_paths_match(&icon.exe_path, exe_path)
    });
    snapshot.sort_by_key(|icon| {
        std::cmp::Reverse((
            icon.target.version,
            std::cmp::Reverse(icon.target.u_id),
            std::cmp::Reverse(icon.target.hwnd),
        ))
    });
    snapshot
        .into_iter()
        .map(|icon| (icon.pid, icon.target))
        .collect()
}

fn find_windows_for_tray_exe_scoped(
    exe_path: &str,
    scoped_pid: Option<u32>,
) -> (Option<HWND>, Option<HWND>) {
    let target_lower = exe_path.to_ascii_lowercase();

    struct SearchCtx {
        target_lower: String,
        scoped_pid: Option<u32>,
        visible_main: HWND,
        hidden_main: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut SearchCtx);
        if is_window_cloaked(hwnd) {
            return BOOL(1);
        }
        let is_visible = IsWindowVisible(hwnd).as_bool();
        if !is_visible && !ctx.hidden_main.0.is_null() {
            return BOOL(1);
        }
        if is_visible && !ctx.visible_main.0.is_null() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0
            || pid == std::process::id()
            || !should_consider_window_for_scope(pid, ctx.scoped_pid)
        {
            return BOOL(1);
        }
        if is_visible {
            if !is_hwnd_eligible_visible_tray_window(hwnd) {
                return BOOL(1);
            }
        } else if !is_hwnd_eligible_hidden_main_window(hwnd) {
            return BOOL(1);
        }
        let Some(path) = query_exe_for_pid_lexical(pid) else {
            return BOOL(1);
        };
        if !exe_paths_match(&path, &ctx.target_lower) {
            return BOOL(1);
        }
        if is_visible {
            ctx.visible_main = hwnd;
            return BOOL(0);
        } else if ctx.hidden_main.0.is_null() {
            ctx.hidden_main = hwnd;
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        target_lower,
        scoped_pid,
        visible_main: HWND::default(),
        hidden_main: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    let visible = (!ctx.visible_main.0.is_null()).then_some(ctx.visible_main);
    let hidden = (!ctx.hidden_main.0.is_null()).then_some(ctx.hidden_main);
    (visible, hidden)
}

fn restore_hidden_window_for_scope(
    raw: isize,
    exe_path: &str,
    scoped_pid: Option<u32>,
) -> bool {
    if let Some(expected_pid) = scoped_pid {
        if window_pid(raw) != expected_pid {
            return false;
        }
    }
    restore_hidden_window_for_exe(HWND(raw as *mut c_void), exe_path)
}

fn live_proxy_pids_for_exe_from_snapshot(snapshot: &[CapturedIcon], exe_path: &str) -> HashSet<u32> {
    snapshot
        .iter()
        .filter(|icon| icon.pid != 0 && exe_paths_match(&icon.exe_path, exe_path))
        .map(|icon| icon.pid)
        .collect()
}

fn live_proxy_pids_for_exe(exe_path: &str) -> HashSet<u32> {
    let snapshot = snapshot_live_proxy_icons();
    live_proxy_pids_for_exe_from_snapshot(&snapshot, exe_path)
}

fn allow_launch_fallback_for_pids(
    scoped_pid: Option<u32>,
    scoped_pid_alive: bool,
    live_matching_pids: &HashSet<u32>,
) -> bool {
    let Some(pid) = scoped_pid else {
        return true;
    };
    if !scoped_pid_alive {
        return false;
    }
    live_matching_pids.is_empty()
        || (live_matching_pids.len() == 1 && live_matching_pids.contains(&pid))
}

fn allow_launch_fallback_for_scope(exe_path: &str, scoped_pid: Option<u32>) -> bool {
    let Some(pid) = scoped_pid else {
        return true;
    };
    let alive = verified_pid_for_exe(pid, exe_path).is_some();
    if !alive {
        return false;
    }
    let distinct_pids = live_proxy_pids_for_exe(exe_path);
    allow_launch_fallback_for_pids(Some(pid), alive, &distinct_pids)
}

/// Focuses an existing window owned by the tray app's process, wakes it via its native
/// tray icon callback or eligible hidden main window, or launches its executable only if
/// no running instance can be woken.
pub fn open_tray_app(
    exe_path: &str,
    native_target: Option<&NativeTrayTarget>,
    target_pid: Option<u32>,
    screen_x: i32,
    screen_y: i32,
) {
    let valid_explicit = native_target.filter(|t| t.is_valid_for(exe_path));
    let has_explicit_identity = native_target.is_some() || target_pid.is_some();
    let verified_pid = if has_explicit_identity {
        resolve_verified_target_pid(exe_path, valid_explicit, target_pid)
    } else {
        None
    };
    let exe_wide_live = if has_explicit_identity {
        Vec::new()
    } else {
        live_proxy_targets_for_exe(exe_path)
    };

    let (scoped_pid, candidate_target) = match select_tray_open_scope(
        valid_explicit,
        target_pid,
        verified_pid,
        &exe_wide_live,
    ) {
        TrayOpenScope::PidScoped { pid, target } => (Some(pid), target),
        TrayOpenScope::ExeWide { target } => (
            None,
            target.or_else(|| find_live_native_tray_target(exe_path)),
        ),
        TrayOpenScope::AbortStaleTarget => return,
    };

    let (visible_hwnd, hidden_hwnd) = find_windows_for_tray_exe_scoped(exe_path, scoped_pid);
    let resolved_target = if visible_hwnd.is_some() {
        None
    } else {
        candidate_target
    };

    match decide_tray_open(
        visible_hwnd.map(|h| h.0 as isize),
        resolved_target,
        hidden_hwnd.map(|h| h.0 as isize),
    ) {
        TrayOpenPlan::FocusVisibleWindow(raw) => {
            let hwnd = HWND(raw as *mut c_void);
            unsafe {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let _ = restore_and_activate_window(hwnd, (pid != 0).then_some(pid), false);
            }
        }
        TrayOpenPlan::WakeNativeTray {
            target,
            fallback_hidden_hwnd,
        } => {
            let mut queued = invoke_native_tray_activate(&target, exe_path, screen_x, screen_y);
            if !queued {
                let retry_target = if scoped_pid.is_some() {
                    select_retry_target_for_scope(
                        scoped_pid,
                        &target,
                        &live_proxy_targets_for_exe(exe_path),
                    )
                } else {
                    find_live_native_tray_target(exe_path).filter(|fresh| fresh != &target)
                };
                if let Some(fresh_target) = retry_target {
                    queued = invoke_native_tray_activate(
                        &fresh_target,
                        exe_path,
                        screen_x,
                        screen_y,
                    );
                }
            }
            if queued {
                let exe_owned = exe_path.to_string();
                let dedup_key = match scoped_pid {
                    Some(pid) => format!(
                        "{}#pid:{pid}",
                        normalize_exe_path_lexical(&exe_owned).to_ascii_lowercase()
                    ),
                    None => exe_owned.clone(),
                };
                spawn_post_tray_wake_check(&dedup_key, move || {
                    let _ = resolve_post_tray_activate_fallback(
                        || find_windows_for_tray_exe_scoped(&exe_owned, scoped_pid).0.is_some(),
                        || match scoped_pid {
                            Some(pid) => foreground_window_matches_pid_and_exe(pid, &exe_owned),
                            None => foreground_window_matches_exe(&exe_owned),
                        },
                        || {
                            fallback_hidden_hwnd
                                .or_else(|| {
                                    find_windows_for_tray_exe_scoped(&exe_owned, scoped_pid)
                                        .1
                                        .map(|h| h.0 as isize)
                                })
                                .is_some_and(|raw| {
                                    restore_hidden_window_for_scope(raw, &exe_owned, scoped_pid)
                                })
                        },
                        || {
                            if allow_launch_fallback_for_scope(&exe_owned, scoped_pid) {
                                let _ = launch_target(&exe_owned);
                            }
                        },
                    );
                });
                return;
            }
            if let Some(raw) = fallback_hidden_hwnd {
                if restore_hidden_window_for_scope(raw, exe_path, scoped_pid) {
                    return;
                }
            }
            if allow_launch_fallback_for_scope(exe_path, scoped_pid) {
                let _ = launch_target(exe_path);
            }
        }
        TrayOpenPlan::RestoreHiddenWindow(raw) => {
            if restore_hidden_window_for_scope(raw, exe_path, scoped_pid) {
                return;
            }
            if allow_launch_fallback_for_scope(exe_path, scoped_pid) {
                let _ = launch_target(exe_path);
            }
        }
        TrayOpenPlan::LaunchExecutable => {
            if allow_launch_fallback_for_scope(exe_path, scoped_pid) {
                let _ = launch_target(exe_path);
            }
        }
    }
}

fn should_terminate_process_for_exe(
    pid: u32,
    own_pid: u32,
    exe_name_lower: &str,
    target_name_lower: &str,
    queried_full_path: Option<&str>,
    target_exe_path: &str,
) -> bool {
    if pid <= 4 || pid == own_pid || exe_name_lower != target_name_lower {
        return false;
    }
    queried_full_path.is_some_and(|p| exe_paths_match(p, target_exe_path))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ForceStopScope {
    SinglePid(u32),
    ExeWide,
    AbortStaleTarget,
}

fn decide_force_stop_scope(
    native_target: Option<&NativeTrayTarget>,
    target_pid: Option<u32>,
    verified_target_pid: Option<u32>,
    own_pid: u32,
) -> ForceStopScope {
    if native_target.is_some() || target_pid.is_some() {
        return match verified_target_pid {
            Some(pid) if pid > 4 && pid != own_pid => ForceStopScope::SinglePid(pid),
            _ => ForceStopScope::AbortStaleTarget,
        };
    }
    ForceStopScope::ExeWide
}

/// Force-stops the clicked tray app. When a specific `native_target` or `target_pid` is
/// present, terminates only its verified owning PID (so sibling scripts sharing an
/// interpreter like AutoHotkey64.exe are untouched). Without a specific target identity,
/// terminates all path-verified processes matching `exe_path`.
pub fn force_stop_tray_app(
    exe_path: &str,
    native_target: Option<&NativeTrayTarget>,
    target_pid: Option<u32>,
) -> usize {
    let own_pid = std::process::id();
    let verified_pid = resolve_verified_target_pid(exe_path, native_target, target_pid);
    match decide_force_stop_scope(native_target, target_pid, verified_pid, own_pid) {
        ForceStopScope::SinglePid(pid) => unsafe {
            let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
                return 0;
            };
            let stopped = usize::from(TerminateProcess(h, 1).is_ok());
            let _ = CloseHandle(h);
            return stopped;
        },
        ForceStopScope::AbortStaleTarget => return 0,
        ForceStopScope::ExeWide => {}
    }

    let target_lower = normalize_exe_path_lexical(exe_path).to_ascii_lowercase();
    let target_name = Path::new(&target_lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    if target_name.is_empty() {
        return 0;
    }

    let mut stopped = 0usize;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return 0;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name =
                    String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
                let queried = if entry.th32ProcessID > 4
                    && entry.th32ProcessID != own_pid
                    && exe_name == target_name
                {
                    query_exe_for_pid_lexical(entry.th32ProcessID)
                } else {
                    None
                };
                if should_terminate_process_for_exe(
                    entry.th32ProcessID,
                    own_pid,
                    &exe_name,
                    &target_name,
                    queried.as_deref(),
                    exe_path,
                ) {
                    if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                        if TerminateProcess(h, 1).is_ok() {
                            stopped += 1;
                        }
                        let _ = CloseHandle(h);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    stopped
}

fn read_notify_icon_settings() -> Vec<RegCandidate> {
    let mut out = Vec::new();
    let mut folder_cache: HashMap<String, Option<String>> = HashMap::new();

    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\NotifyIconSettings"),
            0,
            KEY_READ,
            &mut root,
        )
        .is_err()
        {
            return out;
        }

        let mut idx = 0u32;
        let mut name_buf = [0u16; 256];
        loop {
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                root,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            idx += 1;
            let sub_name = &name_buf[..name_len as usize];
            let mut sub_wide = Vec::with_capacity(sub_name.len() + 1);
            sub_wide.extend_from_slice(sub_name);
            sub_wide.push(0);

            let mut sub_key = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(sub_wide.as_ptr()), 0, KEY_READ, &mut sub_key).is_err() {
                continue;
            }

            if let Some(raw_path) = reg_read_string(sub_key, w!("ExecutablePath")) {
                if let Some(resolved) = resolve_known_folder_path(&raw_path, &mut folder_cache) {
                    let fname = Path::new(&resolved)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !fname.is_empty() && !is_excluded_tray_exe(&fname) {
                        let raw_tip = reg_read_string(sub_key, w!("InitialTooltip"))
                            .unwrap_or_default();
                        let clean_tip = clean_tray_tooltip(&raw_tip);
                        let is_promoted = reg_read_dword(sub_key, w!("IsPromoted")) == Some(1);
                        let snapshot_png = reg_read_binary(sub_key, w!("IconSnapshot"))
                            .filter(|b| has_supported_icon_image_header(b));

                        out.push(RegCandidate {
                            exe_path: resolved,
                            file_name_lower: fname,
                            tooltip: clean_tip,
                            snapshot_png,
                            is_promoted,
                        });
                    }
                }
            }

            let _ = RegCloseKey(sub_key);
        }

        let _ = RegCloseKey(root);
    }

    out.sort_by_key(|a| {
        (
            std::cmp::Reverse(a.is_promoted),
            std::cmp::Reverse(!a.tooltip.is_empty()),
            std::cmp::Reverse(a.snapshot_png.is_some()),
        )
    });
    out
}

fn has_supported_icon_image_header(bytes: &[u8]) -> bool {
    if bytes.len() <= 16 {
        return false;
    }
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"BM")
        || bytes.starts_with(&[0x00, 0x00, 0x01, 0x00])
        || bytes.starts_with(&[0x00, 0x00, 0x02, 0x00])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        if let Some(end) = after_start.find('%') {
            let var_name = &after_start[..end];
            if !var_name.is_empty() && !var_name.contains(['\\', '/']) {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                    rest = &after_start[end + 1..];
                    continue;
                }
                out.push('%');
                out.push_str(var_name);
                out.push('%');
                rest = &after_start[end + 1..];
            } else {
                // Stray '%' before a path separator or empty '%%': preserve this '%'
                // and keep scanning so any later valid %VAR% still expands.
                out.push('%');
                rest = after_start;
            }
        } else {
            out.push('%');
            rest = after_start;
            break;
        }
    }
    out.push_str(rest);
    out
}

unsafe fn reg_read_string(hkey: HKEY, name: PCWSTR) -> Option<String> {
    let mut ty = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    if RegQueryValueExW(hkey, name, None, Some(&mut ty), None, Some(&mut size)).is_err()
        || !matches!(ty, REG_SZ | REG_EXPAND_SZ)
        || size < 2
    {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    if RegQueryValueExW(
        hkey,
        name,
        None,
        Some(&mut ty),
        Some(buf.as_mut_ptr() as *mut u8),
        Some(&mut size),
    )
    .is_err()
    {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let value = String::from_utf16_lossy(&buf[..end]);
    if ty == REG_EXPAND_SZ {
        Some(expand_env_vars(&value))
    } else {
        Some(value)
    }
}

unsafe fn reg_read_dword(hkey: HKEY, name: PCWSTR) -> Option<u32> {
    let mut ty = REG_VALUE_TYPE(0);
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    if RegQueryValueExW(
        hkey,
        name,
        None,
        Some(&mut ty),
        Some(&mut val as *mut u32 as *mut u8),
        Some(&mut size),
    )
    .is_ok()
        && ty == REG_DWORD
    {
        Some(val)
    } else {
        None
    }
}

unsafe fn reg_read_binary(hkey: HKEY, name: PCWSTR) -> Option<Vec<u8>> {
    reg_read_binary_with_limit(hkey, name, 256 * 1024)
}

unsafe fn reg_read_binary_with_limit(
    hkey: HKEY,
    name: PCWSTR,
    max_bytes: u32,
) -> Option<Vec<u8>> {
    let mut ty = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    if RegQueryValueExW(hkey, name, None, Some(&mut ty), None, Some(&mut size)).is_err()
        || ty != REG_BINARY
        || size == 0
        || size > max_bytes
    {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    if RegQueryValueExW(
        hkey,
        name,
        None,
        Some(&mut ty),
        Some(buf.as_mut_ptr()),
        Some(&mut size),
    )
    .is_ok()
    {
        Some(buf)
    } else {
        None
    }
}

const DRIVE_FIXED: u32 = 3;

fn normalize_exe_path_lexical(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim();
    }
    let mut owned = if let Some(rest) = s
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| s.strip_prefix(r"\\?\unc\"))
    {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\??\")) {
        rest.to_string()
    } else {
        s.to_string()
    };

    if owned.contains('/') {
        owned = owned.replace('/', "\\");
    }

    let is_unc = owned.starts_with(r"\\");
    let mut collapsed = String::with_capacity(owned.len());
    if is_unc {
        collapsed.push_str(r"\\");
    }
    let body = if is_unc {
        owned.trim_start_matches('\\')
    } else {
        owned.as_str()
    };
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                collapsed.push('\\');
                prev_sep = true;
            }
        } else {
            collapsed.push(ch);
            prev_sep = false;
        }
    }

    while collapsed.len() > 3 && collapsed.ends_with('\\') {
        collapsed.pop();
    }
    collapsed
}

fn is_local_fixed_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return false;
    }
    let root = [bytes[0].to_ascii_uppercase() as u16, b':' as u16, b'\\' as u16, 0];
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_FIXED }
}

/// Extracts a 48px icon only for executables on local fixed drives, avoiding UI-thread
/// stalls on offline UNC shares, mapped network drives, or removable media.
pub fn extract_tray_icon_if_local(exe_path: &str) -> Option<RawIcon> {
    let normalized = normalize_exe_path_lexical(exe_path);
    if !is_local_fixed_drive_path(&normalized) {
        return None;
    }
    extract_icon(&normalized, 48)
}

fn expand_long_path(path: &str) -> String {
    if !path.contains('~') || !is_local_fixed_drive_path(path) {
        return path.to_string();
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let required = GetLongPathNameW(PCWSTR(wide.as_ptr()), None);
        if required == 0 {
            return path.to_string();
        }
        let mut out = vec![0u16; required as usize + 1];
        let written = GetLongPathNameW(PCWSTR(wide.as_ptr()), Some(&mut out));
        if written == 0 || written as usize >= out.len() {
            return path.to_string();
        }
        String::from_utf16_lossy(&out[..written as usize])
    }
}

fn normalize_exe_path(raw: &str) -> String {
    let cleaned = normalize_exe_path_lexical(raw);
    expand_long_path(&cleaned)
}

fn canonical_exe_key(normalized: &str) -> Option<String> {
    if normalized.is_empty() || !is_local_fixed_drive_path(normalized) {
        return None;
    }
    let canon = std::fs::canonicalize(normalized).ok()?;
    Some(normalize_exe_path_lexical(&canon.to_string_lossy()).to_ascii_lowercase())
}

fn exe_paths_match(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let na = normalize_exe_path(a);
    let nb = normalize_exe_path(b);
    if na.eq_ignore_ascii_case(&nb) {
        return true;
    }
    let fa = Path::new(&na).file_name().and_then(|s| s.to_str());
    let fb = Path::new(&nb).file_name().and_then(|s| s.to_str());
    if !fa
        .zip(fb)
        .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
    {
        return false;
    }
    let ca = canonical_exe_key(&na).unwrap_or_else(|| na.to_ascii_lowercase());
    let cb = canonical_exe_key(&nb).unwrap_or_else(|| nb.to_ascii_lowercase());
    ca == cb
}

fn resolve_known_folder_path(
    raw: &str,
    cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    let expanded = if raw.contains('%') {
        expand_env_vars(raw)
    } else {
        raw.to_string()
    };
    let trimmed = expanded.trim();
    if !trimmed.starts_with('{') {
        return Some(normalize_exe_path(trimmed));
    }
    let end = trimmed.find('}')?;
    let guid_str = &trimmed[1..end];
    let rel = trimmed[end + 1..].trim_start_matches(['\\', '/']);

    let base = cache
        .entry(guid_str.to_ascii_lowercase())
        .or_insert_with(|| {
            let guid = parse_guid(guid_str)?;
            unsafe {
                let pw = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
                let s = pw.to_string().ok();
                CoTaskMemFree(Some(pw.0 as *const c_void));
                s
            }
        })
        .clone()?;

    let joined = format!("{}\\{}", base.trim_end_matches(['\\', '/']), rel);
    Some(normalize_exe_path(&joined))
}

fn parse_guid(s: &str) -> Option<GUID> {
    let clean: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() != 32 {
        return None;
    }
    let u = u128::from_str_radix(&clean, 16).ok()?;
    Some(GUID::from_u128(u))
}

fn running_process_paths(wanted_names: &HashSet<String>) -> HashSet<String> {
    let mut paths = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return paths;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
                if entry.th32ProcessID != 0 && wanted_names.contains(&exe_name) {
                    if let Some(full) = query_exe_for_pid(entry.th32ProcessID) {
                        let normalized = normalize_exe_path(&full);
                        if let Some(canon) = canonical_exe_key(&normalized) {
                            paths.insert(canon);
                        }
                        paths.insert(normalized.to_ascii_lowercase());
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    paths
}

fn query_exe_for_pid_lexical(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        if ok && len > 0 {
            Some(normalize_exe_path_lexical(&String::from_utf16_lossy(
                &buf[..len as usize],
            )))
        } else {
            None
        }
    }
}

fn query_exe_for_pid(pid: u32) -> Option<String> {
    query_exe_for_pid_lexical(pid).map(|p| expand_long_path(&p))
}

fn is_excluded_tray_exe(file_name_lower: &str) -> bool {
    matches!(
        file_name_lower,
        "explorer.exe" | "chalzdock.exe" | "smoked-dock.exe" | "opentaskbar.exe"
    )
}

fn clean_tray_tooltip(raw: &str) -> String {
    let is_strip_char = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '\u{202a}' | '\u{202b}' | '\u{202c}' | '\u{202d}' | '\u{202e}' | '\u{200e}' | '\u{200f}'
            )
    };
    raw.trim_matches(is_strip_char)
        .lines()
        .next()
        .unwrap_or("")
        .trim_matches(is_strip_char)
        .to_string()
}

// On hybrid taskbars keep the registry's app list, order, names and icons intact.
fn enumerate_win10_toolbar_tray_apps(registry_apps: Option<Vec<TrayAppItem>>) -> Vec<TrayAppItem> {
    let targets_only = registry_apps.is_some();
    let mut apps = registry_apps.unwrap_or_default();
    let (primary, overflow) =
        unsafe { (find_primary_tray_toolbar(), find_overflow_tray_toolbar()) };
    if let Some(toolbar) = primary {
        collect_toolbar_tray_apps(toolbar, true, targets_only, &mut apps);
    }
    if let Some(toolbar) = overflow {
        collect_toolbar_tray_apps(toolbar, false, targets_only, &mut apps);
    }
    if !targets_only {
        apps.sort_by_key(|a| a.name.to_ascii_lowercase());
    }
    apps
}

unsafe fn find_primary_tray_toolbar() -> Option<HWND> {
    let shell = find_explorer_shell_tray_wnd()?;
    let tray_notify =
        FindWindowExW(shell, HWND::default(), w!("TrayNotifyWnd"), PCWSTR::null()).ok()?;
    let sys_pager =
        FindWindowExW(tray_notify, HWND::default(), w!("SysPager"), PCWSTR::null()).ok()?;
    FindWindowExW(
        sys_pager,
        HWND::default(),
        w!("ToolbarWindow32"),
        PCWSTR::null(),
    )
    .ok()
}

unsafe fn find_overflow_tray_toolbar() -> Option<HWND> {
    let overflow = FindWindowW(w!("NotifyIconOverflowWindow"), PCWSTR::null()).ok()?;
    FindWindowExW(
        overflow,
        HWND::default(),
        w!("ToolbarWindow32"),
        PCWSTR::null(),
    )
    .ok()
}

fn attach_toolbar_target(apps: &mut [TrayAppItem], exe_path: &str, data: &TrayData) -> bool {
    let Some(app) = apps
        .iter_mut()
        .find(|a| exe_paths_match(&a.exe_path, exe_path))
    else {
        return false;
    };
    // Multiple icons can share an executable. Prefer the first usable callback
    // whose window belongs to the tile's existing owner PID (when known).
    if app.native_target.is_none() {
        if let Some(target) = data.native_target(exe_path) {
            let pid = window_pid(target.hwnd);
            if app.target_pid.is_none_or(|owner| pid != 0 && owner == pid) {
                if app.target_pid.is_none() && pid != 0 {
                    app.target_pid = Some(pid);
                }
                app.native_target = Some(target);
            }
        }
    }
    true
}

fn collect_toolbar_tray_apps(
    toolbar_hwnd: HWND,
    skip_hidden: bool,
    targets_only: bool,
    apps: &mut Vec<TrayAppItem>,
) {
    unsafe {
        let mut explorer_pid = 0u32;
        GetWindowThreadProcessId(toolbar_hwnd, Some(&mut explorer_pid));
        if explorer_pid == 0 {
            return;
        }

        let mut count_raw = 0usize;
        let sent = SendMessageTimeoutW(
            toolbar_hwnd,
            TB_BUTTONCOUNT,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            150,
            Some(&mut count_raw),
        );
        if sent == LRESULT(0) || count_raw == 0 {
            return;
        }
        let count = count_raw.min(MAX_TRAY_TOOLBAR_BUTTONS);

        let Ok(proc_handle) = OpenProcess(
            PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            explorer_pid,
        ) else {
            return;
        };
        let proc_guard = ProcessGuard(proc_handle);

        // The remote TBBUTTON buffer and TRAYDATA must use our pointer width.
        let mut local_wow64 = BOOL::default();
        let mut remote_wow64 = BOOL::default();
        if IsWow64Process(GetCurrentProcess(), &mut local_wow64).is_err()
            || IsWow64Process(proc_guard.0, &mut remote_wow64).is_err()
            || local_wow64.as_bool() != remote_wow64.as_bool()
        {
            return;
        }

        let remote_ptr = VirtualAllocEx(
            proc_guard.0,
            None,
            std::mem::size_of::<TbButton>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote_ptr.is_null() {
            return;
        }
        let mut remote_guard = RemoteAllocGuard {
            process: &proc_guard,
            ptr: remote_ptr,
            timed_out: false,
        };

        for idx in 0..count {
            let mut get_res = 0usize;
            let ok = SendMessageTimeoutW(
                toolbar_hwnd,
                TB_GETBUTTON,
                WPARAM(idx),
                LPARAM(remote_guard.ptr as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                150,
                Some(&mut get_res),
            );
            if ok == LRESULT(0) || get_res == 0 {
                remote_guard.disarm();
                break;
            }

            let Some(btn) = read_remote_struct::<TbButton>(proc_guard.0, remote_guard.ptr) else {
                continue;
            };
            if skip_hidden && (btn.fs_state & TBSTATE_HIDDEN) != 0 {
                continue;
            }
            if btn.dw_data == 0 {
                continue;
            }

            let Some(tray_data) =
                read_remote_struct::<TrayData>(proc_guard.0, btn.dw_data as *const c_void)
            else {
                continue;
            };
            if tray_data.hwnd == 0 {
                continue;
            }

            let tray_hwnd = HWND(tray_data.hwnd as *mut c_void);
            if !IsWindow(tray_hwnd).as_bool() {
                continue;
            }

            let mut app_pid = 0u32;
            GetWindowThreadProcessId(tray_hwnd, Some(&mut app_pid));
            if app_pid == 0 {
                continue;
            }

            let Some(exe_path) = query_exe_for_pid(app_pid) else {
                continue;
            };
            if attach_toolbar_target(apps, &exe_path, &tray_data) || targets_only {
                continue;
            }
            let fname = Path::new(&exe_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if fname.is_empty() || is_excluded_tray_exe(&fname) {
                continue;
            }

            let tooltip = if btn.i_string > 0xFFFF {
                read_remote_utf16_string(proc_guard.0, btn.i_string as *const c_void, 256)
                    .map(|s| clean_tray_tooltip(&s))
                    .unwrap_or_default()
            } else {
                String::new()
            };

            let name = if !tooltip.is_empty() {
                tooltip
            } else {
                Path::new(&exe_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("App")
                    .to_string()
            };

            let icon_raw = extract_tray_icon_if_local(&exe_path);
            apps.push(TrayAppItem {
                id: exe_path.to_ascii_lowercase(),
                native_target: tray_data.native_target(&exe_path),
                target_pid: (app_pid != 0).then_some(app_pid),
                name,
                exe_path,
                icon_png: None,
                icon_raw,
            });
        }
    }
}

unsafe fn read_remote_struct<T: Copy>(process: HANDLE, remote_ptr: *const c_void) -> Option<T> {
    if remote_ptr.is_null() {
        return None;
    }
    let size = std::mem::size_of::<T>();
    let mut buf = vec![0u8; size];
    let mut bytes_read = 0usize;
    if ReadProcessMemory(
        process,
        remote_ptr,
        buf.as_mut_ptr() as *mut c_void,
        size,
        Some(&mut bytes_read),
    )
    .is_err()
        || bytes_read != size
    {
        return None;
    }
    Some(std::ptr::read_unaligned(buf.as_ptr() as *const T))
}

unsafe fn read_remote_utf16_string(
    process: HANDLE,
    remote_ptr: *const c_void,
    max_chars: usize,
) -> Option<String> {
    if remote_ptr.is_null() || max_chars == 0 {
        return None;
    }
    let max_bytes = max_chars.min(256) * 2;
    let mut buf = [0u8; 512];
    let mut bytes_read = 0usize;
    if ReadProcessMemory(
        process,
        remote_ptr,
        buf.as_mut_ptr() as *mut c_void,
        max_bytes,
        Some(&mut bytes_read),
    )
    .is_err()
    {
        bytes_read = 0;
        let fallback_len = max_bytes.min(128);
        if ReadProcessMemory(
            process,
            remote_ptr,
            buf.as_mut_ptr() as *mut c_void,
            fallback_len,
            Some(&mut bytes_read),
        )
        .is_err()
        {
            return None;
        }
    }

    let even_len = (bytes_read & !1).min(buf.len());
    if even_len < 2 {
        return None;
    }
    let mut units = Vec::with_capacity(even_len / 2);
    for chunk in buf[..even_len].as_chunks::<2>().0 {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    Some(String::from_utf16_lossy(&units))
}

fn read_win10_icon_streams() -> Vec<RegCandidate> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\TrayNotify"),
            0,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return Vec::new();
        }
        let data = reg_read_binary_with_limit(key, w!("IconStreams"), 2 * 1024 * 1024);
        let _ = RegCloseKey(key);
        match data {
            Some(bytes) => parse_win10_icon_streams(&bytes),
            None => Vec::new(),
        }
    }
}

fn parse_win10_icon_streams(data: &[u8]) -> Vec<RegCandidate> {
    if data.len() < ICON_STREAMS_HEADER_SIZE + ICON_STREAMS_ENTRY_SIZE {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut folder_cache: HashMap<String, Option<String>> = HashMap::new();

    for entry in data[ICON_STREAMS_HEADER_SIZE..]
        .as_chunks::<ICON_STREAMS_ENTRY_SIZE>()
        .0
    {
        let raw_path = decode_rot13_utf16_bytes(&entry[..ICON_STREAMS_PATH_BYTES]);
        if raw_path.is_empty() {
            continue;
        }
        let Some(resolved) = resolve_known_folder_path(&raw_path, &mut folder_cache) else {
            continue;
        };
        let fname = Path::new(&resolved)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if fname.is_empty() || is_excluded_tray_exe(&fname) {
            continue;
        }

        let raw_tooltip = decode_rot13_utf16_bytes(
            &entry[ICON_STREAMS_TOOLTIP_OFFSET
                ..ICON_STREAMS_TOOLTIP_OFFSET + ICON_STREAMS_TOOLTIP_BYTES],
        );
        let tooltip = clean_tray_tooltip(&raw_tooltip);

        out.push(RegCandidate {
            exe_path: resolved,
            file_name_lower: fname,
            tooltip,
            snapshot_png: None,
            is_promoted: false,
        });
    }

    out
}

fn decode_rot13_utf16_bytes(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let unit = u16::from_le_bytes([chunk[0], chunk[1]]);
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    rot13_decode_utf16(&units)
}

fn rot13_decode_utf16(units: &[u16]) -> String {
    let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
    let decoded: Vec<u16> = units[..end]
        .iter()
        .map(|&c| {
            if (0x0041..=0x005A).contains(&c) {
                0x0041 + ((c - 0x0041 + 13) % 26)
            } else if (0x0061..=0x007A).contains(&c) {
                0x0061 + ((c - 0x0061 + 13) % 26)
            } else {
                c
            }
        })
        .collect();
    String::from_utf16_lossy(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    static LIVE_PROXY_TEST_LOCK: Mutex<()> = Mutex::new(());

    const APP_PATH: &str = r"C:\Apps\Example.exe";
    const BUTTON: TrayData = TrayData {
        hwnd: 123,
        u_id: 0xF123_4567,
        u_callback_message: WM_USER,
        reserved: [4, 4],
        h_icon: 0,
    };

    fn tray_packet(message: NOTIFY_ICON_MESSAGE, flags: u32) -> [u8; 964] {
        let mut packet = [0; 964];
        for (i, word) in [
            TRAY_SIGNATURE,
            message.0,
            956,
            0xFFFF_0123,
            17,
            flags,
            WM_USER + 12,
        ]
        .into_iter()
        .enumerate()
        {
            packet[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        packet[808] = 4;
        packet[944..960].fill(9);
        packet
    }

    #[test]
    fn tray_add_version_modify_and_delete_preserve_partial_fields() {
        let mut icons = IconTable::new();
        let add = parse_tray_update(&tray_packet(NIM_ADD, NIF_MESSAGE.0)).unwrap();
        let key = IconKey::Window(-65245, 17);
        assert_eq!(add.key, key);
        apply_tray_update(&mut icons, add, 7, |_| Some(APP_PATH.into()));
        assert_eq!(icons[&key].target.version, 0);
        let version = parse_tray_update(&tray_packet(NIM_SETVERSION, 0)).unwrap();
        apply_tray_update(&mut icons, version, 7, |_| unreachable!());
        let mut tip = tray_packet(NIM_MODIFY, NIF_TIP.0);
        tip[24..28].fill(0);
        tip[32..36].copy_from_slice(&[65, 0, 66, 0]);
        let modify = parse_tray_update(&tip).unwrap();
        apply_tray_update(&mut icons, modify, 7, |_| unreachable!());
        let icon = &icons[&key];
        assert_eq!(icon.target.version, 4);
        assert_eq!(icon.target.callback_msg, WM_USER + 12);
        assert_eq!(icon.exe_path, APP_PATH);
        assert_eq!(icon.tooltip, "AB");
        let delete = parse_tray_update(&tray_packet(NIM_DELETE, 0)).unwrap();
        apply_tray_update(&mut icons, delete, 0, |_| unreachable!());
        assert!(icons.is_empty());
    }

    #[test]
    fn tray_guid_deletion_ignores_hwnd_and_id_and_respects_state_mask() {
        let mut icons = IconTable::new();
        let mut add = tray_packet(NIM_ADD, NIF_GUID.0 | NIF_STATE.0);
        add[288] = 1;
        add[292] = 1;
        let update = parse_tray_update(&add).unwrap();
        let key = IconKey::Guid([9; 16]);
        apply_tray_update(&mut icons, update, 7, |_| Some(APP_PATH.into()));
        assert!(icons[&key].hidden);
        let mut modify = tray_packet(NIM_MODIFY, NIF_GUID.0 | NIF_STATE.0);
        apply_tray_update(
            &mut icons,
            parse_tray_update(&modify).unwrap(),
            7,
            |_| unreachable!(),
        );
        assert!(icons[&key].hidden);
        modify[292] = 1;
        modify[12..16].copy_from_slice(&123_u32.to_le_bytes());
        apply_tray_update(
            &mut icons,
            parse_tray_update(&modify).unwrap(),
            7,
            |_| unreachable!(),
        );
        assert!(!icons[&key].hidden);
        assert_eq!(icons[&key].target.hwnd, 123);
        let mut delete = tray_packet(NIM_DELETE, NIF_GUID.0);
        delete[12..20].fill(0);
        apply_tray_update(
            &mut icons,
            parse_tray_update(&delete).unwrap(),
            0,
            |_| unreachable!(),
        );
        assert!(icons.is_empty());
    }

    #[test]
    fn tray_parser_checks_both_sizes_and_signature() {
        for message in [NIM_ADD, NIM_MODIFY, NIM_DELETE, NIM_SETVERSION] {
            let mut bytes = tray_packet(message, NIF_GUID.0);
            for size in 0..bytes.len() {
                assert!(parse_tray_update(&bytes[..size]).is_none());
            }
            bytes[0] ^= 1;
            assert!(parse_tray_update(&bytes).is_none());
        }
        for (msg, flags, short) in [
            (NIM_ADD, 0, 23_u32),
            (NIM_SETVERSION, 0, 803),
            (NIM_ADD, NIF_STATE.0, 287),
            (NIM_DELETE, NIF_GUID.0, 951),
        ] {
            let mut bytes = tray_packet(msg, flags);
            bytes[8..12].copy_from_slice(&short.to_le_bytes());
            assert!(parse_tray_update(&bytes).is_none());
        }
    }

    #[test]
    fn icon_rect_uses_signed_non_inverted_corners_only_during_menu_window() {
        let cursor = POINT { x: -1920, y: -201 };
        let unpack = |msg| {
            let bits = pack_icon_rect_reply(msg, cursor).unwrap().0;
            (bits as i16, (bits >> 16) as i16)
        };
        let (left, top) = unpack(1);
        let (width, height) = unpack(2);
        let (right, bottom) = (left + width, top + height);
        assert_eq!((left, top), (-1920, -201));
        assert_eq!((right, bottom), (-1919, -200));
        assert!(left < right && top < bottom);
        assert!(pack_icon_rect_reply(0, cursor).is_none());
        assert!(!menu_recently_invoked(1, 0));
        assert!(menu_recently_invoked(2099, 100));
        assert!(!menu_recently_invoked(2100, 100));
    }

    #[test]
    fn proxy_forwards_commands_and_private_messages_only() {
        use windows::Win32::UI::WindowsAndMessaging::WM_ACTIVATEAPP;

        assert!(should_forward_proxy_message(WM_COMMAND));
        assert!((WM_USER..0xC000).all(should_forward_proxy_message));
        assert!(!should_forward_proxy_message(WM_ACTIVATEAPP));
        assert!((0..WM_USER)
            .filter(|&msg| msg != WM_COMMAND)
            .all(|msg| !should_forward_proxy_message(msg)));
        assert!((0xC000..=0xFFFF).all(|msg| !should_forward_proxy_message(msg)));
    }

    #[test]
    fn live_proxy_excludes_itself_and_releases_window_and_class() {
        let _guard = LIVE_PROXY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Avoid requesting desktop-wide re-registration during routine tests.
        let explorer = find_explorer_shell_tray_wnd();
        for attempt in 0..2 {
            let discover =
                attempt == 0 && std::env::var_os("CHALZDOCK_TEST_TRAY_DISCOVERY").is_some();
            let proxy = if discover {
                TrayProxyService::start()
            } else {
                TrayProxyService::spawn(false)
            }
            .expect("start tray proxy");
            let hwnd = proxy.hwnd;
            assert_eq!(window_pid(hwnd.0 as isize), std::process::id());
            assert!(!unsafe { IsWindowVisible(hwnd).as_bool() });
            assert_eq!(find_explorer_shell_tray_wnd(), explorer);
            assert_ne!(explorer, Some(hwnd));
            unsafe {
                let expected_real = explorer
                    .map(|real| GetPropW(real, TASKBAND_PROP))
                    .unwrap_or_default();
                let expected_proxy =
                    HANDLE(TASKBAND_PROXY_HWND.load(Ordering::Relaxed) as *mut c_void);
                assert!(!expected_proxy.0.is_null());
                assert_eq!(GetPropW(hwnd, TASKBAND_PROP), expected_proxy);
                assert_eq!(
                    REAL_TASKBAND_HWND.load(Ordering::Relaxed),
                    expected_real.0 as isize
                );
                // Exercise restart handling on the proxy alone, without restarting Explorer.
                let _ = RemovePropW(hwnd, TASKBAND_PROP);
                assert_ne!(
                    SendMessageTimeoutW(
                        hwnd,
                        *TASKBAR_CREATED,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        1000,
                        None
                    ),
                    LRESULT(0)
                );
                assert_eq!(GetPropW(hwnd, TASKBAND_PROP), expected_proxy);
                assert_eq!(
                    REAL_TASKBAND_HWND.load(Ordering::Relaxed),
                    expected_real.0 as isize
                );
                eprintln!(
                    "Explorer taskband proxied (real present: {})",
                    !expected_real.0.is_null()
                );
            }
            if discover {
                thread::sleep(Duration::from_millis(1500));
                let apps = enumerate_running_tray_apps();
                let targets = apps
                    .iter()
                    .filter(|app| app.native_target.is_some())
                    .count();
                eprintln!(
                    "discovery {} native targets in {} apps",
                    targets,
                    apps.len()
                );
                let icons = PROXY_ICONS.lock().unwrap();
                let unmatched = apps
                    .iter()
                    .filter(|app| {
                        !icons
                            .values()
                            .any(|icon| icon.exe_path.eq_ignore_ascii_case(&app.exe_path))
                    })
                    .count();
                eprintln!("{unmatched} listed apps without a captured registration");
            }
            if std::env::var_os("CHALZDOCK_TEST_LIVE_TRAY").is_some() {
                unsafe { exercise_shell_icon(hwnd) };
            }
            LAST_NATIVE_MENU.store(1, Ordering::Relaxed);
            let start = std::time::Instant::now();
            drop(proxy);
            assert!(!unsafe { IsWindow(hwnd).as_bool() });
            assert!(start.elapsed() < Duration::from_millis(500));
            assert!(PROXY_ICONS.lock().unwrap().is_empty());
            assert_eq!(LAST_NATIVE_MENU.load(Ordering::Relaxed), 0);
            eprintln!("proxy shutdown {:?}", start.elapsed());
        }
    }

    unsafe fn exercise_shell_icon(proxy: HWND) {
        use windows::Win32::UI::Shell::{
            Shell_NotifyIconGetRect, Shell_NotifyIconW, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
        };
        assert_eq!(FindWindowW(TRAY_CLASS, None).unwrap(), proxy);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 79,
            uCallbackMessage: WM_USER + 17,
            uFlags: NIF_MESSAGE | NIF_STATE,
            dwState: NIS_HIDDEN,
            dwStateMask: NIS_HIDDEN,
            ..Default::default()
        };
        let key = IconKey::Window(hwnd.0 as isize, 79);
        let added = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
        data.Anonymous.uVersion = 4;
        let versioned = Shell_NotifyIconW(NIM_SETVERSION, &data).as_bool();
        let captured = PROXY_ICONS.lock().unwrap().get(&key).cloned();
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: 79,
            ..Default::default()
        };
        let dispatched = captured.as_ref().is_some_and(|icon| {
            invoke_native_tray_context_menu(&icon.target, &icon.exe_path, -150, 50)
        });
        use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, PM_REMOVE};
        let mut received = MSG::default();
        let mut events = Vec::new();
        while PeekMessageW(&mut received, hwnd, WM_USER + 17, WM_USER + 17, PM_REMOVE).as_bool() {
            events.push((received.wParam, received.lParam));
        }
        let rect = Shell_NotifyIconGetRect(&identifier);
        LAST_NATIVE_MENU.store(0, Ordering::Relaxed);
        let deleted = Shell_NotifyIconW(NIM_DELETE, &data).as_bool();
        let _ = DestroyWindow(hwnd);
        assert!(
            added && versioned && deleted,
            "Explorer results {added} {versioned} {deleted}"
        );
        let icon = captured.expect("Shell_NotifyIconW registration");
        assert!(icon.hidden);
        assert_eq!(icon.target.callback_msg, WM_USER + 17);
        assert_eq!(icon.target.version, 4);
        assert!(dispatched);
        assert!(callback_messages_for_context_menu(&icon.target, -150, 50).eq(events));
        assert!(!PROXY_ICONS.lock().unwrap().contains_key(&key));
        let rect = rect.unwrap();
        eprintln!("Shell_NotifyIconGetRect returned {rect:?}");
        assert_eq!((rect.right - rect.left, rect.bottom - rect.top), (1, 1));
    }

    #[test]
    fn proxy_targets_prefer_live_valid_callbacks_and_only_append_visible_apps() {
        let capture = |path: &str, msg: u32, version: u32, hidden: bool| CapturedIcon {
            target: NativeTrayTarget {
                hwnd: 123,
                u_id: 1,
                callback_msg: msg,
                version,
            },
            pid: 5,
            exe_path: path.into(),
            tooltip: "Captured".into(),
            hidden,
        };
        let mut apps = vec![TrayAppItem {
            id: APP_PATH.to_ascii_lowercase(),
            name: "Registry name".into(),
            exe_path: APP_PATH.into(),
            icon_png: None,
            icon_raw: None,
            native_target: BUTTON.native_target(APP_PATH),
            target_pid: None,
        }];
        let valid = capture(r"c:\APPS\EXAMPLE.exe", WM_USER + 1, 4, false);
        merge_proxy_targets(
            &mut apps,
            vec![
                capture(APP_PATH, WM_USER, 3, false),
                valid.clone(),
                capture(APP_PATH, WM_CLOSE, 5, false),
                capture(r"C:\Windows\explorer.exe", WM_USER, 4, false),
                capture(r"C:\Apps\Hidden.exe", WM_USER, 4, true),
                capture(r"C:\Apps\New.exe", WM_USER, 4, false),
            ],
        );
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].native_target, Some(valid.target));
        assert_eq!(apps[0].name, "Registry name");
        assert_eq!(apps[1].id, r"c:\apps\new.exe");
        assert_eq!(apps[1].name, "Captured");
    }

    #[test]
    fn native_target_rejects_invalid_handles_messages_and_paths() {
        let mut target = BUTTON.native_target(APP_PATH).unwrap();
        assert!(target.is_valid_for(APP_PATH));
        assert!(!target.is_valid_for(""));
        assert!(!target.is_valid_for("  "));
        for msg in [0, WM_CLOSE, WM_USER - 1, 0x10000, u32::MAX] {
            target.callback_msg = msg;
            assert!(!target.is_valid_for(APP_PATH));
        }
        target.callback_msg = 0xFFFF;
        assert!(target.is_valid_for(APP_PATH));
        target.version = NOTIFYICON_VERSION_4 + 1;
        assert!(target.is_valid_for(APP_PATH));
        target.hwnd = 0;
        assert!(!target.is_valid_for(APP_PATH));
    }

    #[test]
    fn unknown_version_posts_legacy_events_then_a_positioned_context_menu() {
        let target = BUTTON.native_target(APP_PATH).unwrap();
        assert_eq!(target.version, 0);
        let messages = callback_messages_for_context_menu(&target, -1920, 100);
        assert!(messages.eq([
            (WPARAM(0xF123_4567), LPARAM(WM_RBUTTONDOWN as isize)),
            (WPARAM(0xF123_4567), LPARAM(WM_RBUTTONUP as isize)),
            (WPARAM(0xF123_4567), LPARAM(WM_CONTEXTMENU as isize)),
            (WPARAM(0x0064_F880), LPARAM(0x4567_007B)),
        ]));
    }

    #[test]
    fn unknown_version_zero_id_posts_only_one_positioned_context_menu() {
        let mut target = BUTTON.native_target(APP_PATH).unwrap();
        target.u_id = 0;
        let messages = callback_messages_for_context_menu(&target, -1, -2);
        assert!(messages.eq([
            (WPARAM(0), LPARAM(WM_RBUTTONDOWN as isize)),
            (WPARAM(0), LPARAM(WM_RBUTTONUP as isize)),
            (WPARAM(0xFFFE_FFFF), LPARAM(WM_CONTEXTMENU as isize)),
        ]));
    }

    #[test]
    fn version_three_posts_only_legacy_events_with_the_full_id() {
        let mut target = BUTTON.native_target(APP_PATH).unwrap();
        target.version = 3;
        let messages = callback_messages_for_context_menu(&target, -1920, 100);
        assert!(messages.eq([
            (WPARAM(0xF123_4567), LPARAM(WM_RBUTTONDOWN as isize)),
            (WPARAM(0xF123_4567), LPARAM(WM_RBUTTONUP as isize)),
            (WPARAM(0xF123_4567), LPARAM(WM_CONTEXTMENU as isize)),
        ]));
    }

    #[test]
    fn version_four_and_later_pack_signed_coordinates_and_low_word_of_id() {
        let mut target = BUTTON.native_target(APP_PATH).unwrap();
        for version in [NOTIFYICON_VERSION_4, NOTIFYICON_VERSION_4 + 1] {
            target.version = version;
            let messages = callback_messages_for_context_menu(&target, -1, -2);
            assert!(messages.eq([
                (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_0204)),
                (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_0205)),
                (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_007B)),
            ]));
        }
    }

    #[test]
    fn registry_item_gets_only_the_first_valid_target_matching_its_full_path() {
        let mut apps = [TrayAppItem {
            id: APP_PATH.to_ascii_lowercase(),
            name: "Example".into(),
            exe_path: APP_PATH.into(),
            icon_png: None,
            icon_raw: None,
            native_target: None,
            target_pid: None,
        }];
        assert!(!attach_toolbar_target(
            &mut apps,
            r"D:\Apps\Example.exe",
            &BUTTON
        ));
        let invalid = TrayData {
            u_callback_message: WM_CLOSE,
            ..BUTTON
        };
        assert!(attach_toolbar_target(&mut apps, APP_PATH, &invalid));
        assert_eq!(apps[0].native_target, None);

        assert!(attach_toolbar_target(
            &mut apps,
            r"c:\APPS\example.EXE",
            &BUTTON
        ));
        let other = TrayData {
            hwnd: 456,
            ..BUTTON
        };
        assert!(attach_toolbar_target(&mut apps, APP_PATH, &other));
        assert_eq!(apps[0].native_target, BUTTON.native_target(APP_PATH));
    }

    fn rot13_encode_utf16(s: &str) -> Vec<u16> {
        s.encode_utf16()
            .map(|c| {
                if (0x0041..=0x005A).contains(&c) {
                    0x0041 + ((c - 0x0041 + 13) % 26)
                } else if (0x0061..=0x007A).contains(&c) {
                    0x0061 + ((c - 0x0061 + 13) % 26)
                } else {
                    c
                }
            })
            .collect()
    }

    #[test]
    fn rot13_decode_utf16_decodes_windows_paths_and_preserves_digits_and_symbols() {
        let plain = r"C:\Program Files (x86)\App123\My-App_v2.0.exe";
        let mut encoded = rot13_encode_utf16(plain);
        encoded.push(0);
        encoded.push(b'X' as u16);

        let decoded = rot13_decode_utf16(&encoded);
        assert_eq!(decoded, plain);
    }

    #[test]
    fn parse_win10_icon_streams_extracts_entries_and_handles_truncated_buffers() {
        assert!(parse_win10_icon_streams(&[]).is_empty());
        assert!(parse_win10_icon_streams(&[0u8; ICON_STREAMS_HEADER_SIZE + 100]).is_empty());

        let mut buf = vec![0u8; ICON_STREAMS_HEADER_SIZE + ICON_STREAMS_ENTRY_SIZE * 2 + 300];
        let app_path = r"C:\Apps\Discord\Discord.exe";
        let explorer_path = r"C:\Windows\explorer.exe";

        for (entry_idx, (path, tip)) in [
            (app_path, "\u{200e}Discord - 3 unread\nClick to open"),
            (explorer_path, "Windows Explorer"),
        ]
        .iter()
        .enumerate()
        {
            let offset = ICON_STREAMS_HEADER_SIZE + entry_idx * ICON_STREAMS_ENTRY_SIZE;
            let encoded = rot13_encode_utf16(path);
            for (i, unit) in encoded.iter().enumerate() {
                let bytes = unit.to_le_bytes();
                buf[offset + i * 2] = bytes[0];
                buf[offset + i * 2 + 1] = bytes[1];
            }
            let encoded_tip = rot13_encode_utf16(tip);
            for (i, unit) in encoded_tip.iter().enumerate() {
                let bytes = unit.to_le_bytes();
                let tip_off = offset + ICON_STREAMS_TOOLTIP_OFFSET + i * 2;
                buf[tip_off] = bytes[0];
                buf[tip_off + 1] = bytes[1];
            }
        }

        let parsed = parse_win10_icon_streams(&buf);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].exe_path, app_path);
        assert_eq!(parsed[0].file_name_lower, "discord.exe");
        assert_eq!(parsed[0].tooltip, "Discord - 3 unread");
    }

    #[test]
    fn clean_tray_tooltip_strips_bidi_markers_and_takes_first_line() {
        let raw = "  \u{202a}\u{200e}Discord - 3 unread\u{200f}\u{202c}\nClick to open\nMore details ";
        assert_eq!(clean_tray_tooltip(raw), "Discord - 3 unread");
        assert_eq!(clean_tray_tooltip("\u{200e}  \u{202c}"), "");
    }

    #[test]
    fn tbbutton_and_traydata_layouts_match_native_abi() {
        #[cfg(target_pointer_width = "32")]
        {
            assert_eq!(std::mem::size_of::<TbButton>(), 20);
            assert_eq!(std::mem::offset_of!(TbButton, dw_data), 12);
            assert_eq!(std::mem::offset_of!(TbButton, i_string), 16);
            assert_eq!(std::mem::size_of::<TrayData>(), 24);
            assert_eq!(std::mem::offset_of!(TrayData, hwnd), 0);
            assert_eq!(std::mem::offset_of!(TrayData, u_id), 4);
            assert_eq!(std::mem::offset_of!(TrayData, u_callback_message), 8);
        }
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<TbButton>(), 32);
            assert_eq!(std::mem::align_of::<TbButton>(), 8);
            assert_eq!(std::mem::offset_of!(TbButton, dw_data), 16);
            assert_eq!(std::mem::offset_of!(TbButton, i_string), 24);

            assert_eq!(std::mem::size_of::<TrayData>(), 32);
            assert_eq!(std::mem::align_of::<TrayData>(), 8);
            assert_eq!(std::mem::offset_of!(TrayData, hwnd), 0);
            assert_eq!(std::mem::offset_of!(TrayData, u_id), 8);
            assert_eq!(std::mem::offset_of!(TrayData, u_callback_message), 12);
        }
    }

    #[test]
    fn unknown_version_nonzero_id_with_zero_low16_deduplicates_context_menu() {
        let target = NativeTrayTarget {
            hwnd: 0x1234,
            u_id: 65536, // 0x1_0000: nonzero full ID, zero low-16 bits
            callback_msg: WM_USER + 7,
            version: 0,
        };
        let msgs: Vec<(WPARAM, LPARAM)> =
            callback_messages_for_context_menu(&target, 0, 1).collect();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[0], (WPARAM(65536), LPARAM(WM_RBUTTONDOWN as isize)));
        assert_eq!(msgs[1], (WPARAM(65536), LPARAM(WM_RBUTTONUP as isize)));
        assert_eq!(msgs[2], (WPARAM(1 << 16), LPARAM(WM_CONTEXTMENU as isize)));
    }

    #[test]
    fn activate_callbacks_encode_v4_nin_select_and_legacy_left_click_sequences() {
        let mut v4 = BUTTON.native_target(APP_PATH).unwrap();
        for version in [NOTIFYICON_VERSION_4, NOTIFYICON_VERSION_4 + 1] {
            v4.version = version;
            let msgs = callback_messages_for_activate(&v4, -1, -2);
            assert_eq!(
                msgs,
                [
                    (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_0201)),
                    (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_0202)),
                    (WPARAM(0xFFFE_FFFF), LPARAM(0x4567_0400)),
                ]
            );
        }

        // Legacy version 3 sends only legacy events with full u_id
        let mut v3 = BUTTON.native_target(APP_PATH).unwrap();
        v3.version = 3;
        let v3_msgs = callback_messages_for_activate(&v3, -1920, 100);
        assert_eq!(
            v3_msgs,
            [
                (WPARAM(0xF123_4567), LPARAM(WM_LBUTTONDOWN as isize)),
                (WPARAM(0xF123_4567), LPARAM(WM_LBUTTONUP as isize)),
                (WPARAM(0xF123_4567), LPARAM(NIN_SELECT as isize)),
            ]
        );

        // Unknown version 0 sends legacy left-click + strictly ONE v4 NIN_SELECT (never two)
        let v0 = BUTTON.native_target(APP_PATH).unwrap();
        assert_eq!(v0.version, 0);
        let v0_msgs = callback_messages_for_activate(&v0, -1920, 100);
        assert_eq!(
            v0_msgs,
            [
                (WPARAM(0xF123_4567), LPARAM(WM_LBUTTONDOWN as isize)),
                (WPARAM(0xF123_4567), LPARAM(WM_LBUTTONUP as isize)),
                (WPARAM(0x0064_F880), LPARAM(0x4567_0400)),
            ]
        );
        assert_eq!(
            v0_msgs
                .iter()
                .filter(|(_, lp)| ((lp.0 as u32) & 0xFFFF) == NIN_SELECT)
                .count(),
            1
        );

        // Unknown version 0 with zero low-16 bits of u_id also sends strictly ONE NIN_SELECT
        let v0_dedup = NativeTrayTarget {
            hwnd: 0x1234,
            u_id: 65536,
            callback_msg: WM_USER + 7,
            version: 0,
        };
        let dedup_msgs = callback_messages_for_activate(&v0_dedup, 0, 1);
        assert_eq!(
            dedup_msgs,
            [
                (WPARAM(65536), LPARAM(WM_LBUTTONDOWN as isize)),
                (WPARAM(65536), LPARAM(WM_LBUTTONUP as isize)),
                (WPARAM(1 << 16), LPARAM(NIN_SELECT as isize)),
            ]
        );
        assert_eq!(
            dedup_msgs
                .iter()
                .filter(|(_, lp)| ((lp.0 as u32) & 0xFFFF) == NIN_SELECT)
                .count(),
            1
        );
    }

    #[test]
    fn live_tray_target_collection_skips_hidden_invalid_and_excluded_icons() {
        let capture = |path: &str, msg: u32, version: u32, hidden: bool| CapturedIcon {
            target: NativeTrayTarget {
                hwnd: 0x222,
                u_id: 1,
                callback_msg: msg,
                version,
            },
            pid: 9,
            exe_path: path.into(),
            tooltip: "WeChat".into(),
            hidden,
        };
        let weixin = r"C:\Program Files\Tencent\Weixin\Weixin.exe";
        let snapshot = vec![
            capture(weixin, WM_USER + 1, 0, false),
            capture(weixin, WM_USER + 2, 4, false),
            capture(r"C:\Program Files\Tencent\QQNT\QQ.exe", WM_CLOSE, 4, false),
            capture(r"C:\Apps\HiddenTray.exe", WM_USER + 3, 4, true),
            capture(r"C:\Windows\explorer.exe", WM_USER + 4, 4, false),
        ];

        let targets = collect_live_tray_targets(&snapshot);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].0, weixin);
        assert_eq!(targets[0].1.version, 4);
        assert_eq!(targets[0].1.callback_msg, WM_USER + 2);

        let exes = collect_live_tray_exe_paths(&snapshot);
        assert!(exes.contains(&weixin.to_ascii_lowercase()));
        assert!(!exes.contains(r"c:\apps\hiddentray.exe"));
        assert!(!exes.contains(r"c:\windows\explorer.exe"));
    }

    #[test]
    fn decide_tray_open_prefers_visible_then_native_tray_then_hidden_main_before_launch() {
        let target = NativeTrayTarget {
            hwnd: 0x999,
            u_id: 1,
            callback_msg: WM_USER + 5,
            version: NOTIFYICON_VERSION_4,
        };

        assert_eq!(
            decide_tray_open(Some(0x100), Some(target.clone()), Some(0x200)),
            TrayOpenPlan::FocusVisibleWindow(0x100)
        );
        assert_eq!(
            decide_tray_open(None, Some(target.clone()), Some(0x200)),
            TrayOpenPlan::WakeNativeTray {
                target: target.clone(),
                fallback_hidden_hwnd: Some(0x200),
            }
        );
        assert_eq!(
            decide_tray_open(None, Some(target.clone()), None),
            TrayOpenPlan::WakeNativeTray {
                target,
                fallback_hidden_hwnd: None,
            }
        );
        assert_eq!(
            decide_tray_open(None, None, Some(0x200)),
            TrayOpenPlan::RestoreHiddenWindow(0x200)
        );
        assert_eq!(
            decide_tray_open(None, None, None),
            TrayOpenPlan::LaunchExecutable
        );
    }

    #[test]
    fn parse_tray_update_handles_v1_v2_v3_v4_and_win11_extended_packets() {
        // V1 (152 bytes) with NIF_TIP (64 UTF-16 code units)
        let mut v1 = vec![0u8; 8 + 152];
        v1[0..4].copy_from_slice(&TRAY_SIGNATURE.to_le_bytes());
        v1[4..8].copy_from_slice(&NIM_ADD.0.to_le_bytes());
        v1[8..12].copy_from_slice(&152u32.to_le_bytes());
        v1[12..16].copy_from_slice(&0x1234u32.to_le_bytes());
        v1[16..20].copy_from_slice(&0x404u32.to_le_bytes());
        v1[20..24].copy_from_slice(&(NIF_MESSAGE.0 | NIF_TIP.0).to_le_bytes());
        v1[24..28].copy_from_slice(&(WM_USER + 4).to_le_bytes());
        let ahk_tip: Vec<u16> = "script.ahk\0".encode_utf16().collect();
        for (i, u) in ahk_tip.iter().enumerate() {
            v1[32 + i * 2..32 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        let parsed_v1 = parse_tray_update(&v1).expect("V1 152B packet");
        assert_eq!(parsed_v1.key, IconKey::Window(0x1234, 0x404));
        assert_eq!(parsed_v1.callback, Some(WM_USER + 4));
        assert_eq!(parsed_v1.tooltip.as_deref(), Some("script.ahk"));

        // Intermediate padded V1 size (168 bytes) with NIF_TIP must not be dropped
        let mut v1_padded = vec![0u8; 8 + 168];
        v1_padded[..8 + 152].copy_from_slice(&v1);
        v1_padded[8..12].copy_from_slice(&168u32.to_le_bytes());
        let parsed_padded = parse_tray_update(&v1_padded).expect("V1 168B packet");
        assert_eq!(parsed_padded.tooltip.as_deref(), Some("script.ahk"));

        // V2 (936B), V3 (952B), V4 (956B), and Windows 11 1484B trailing-path packet
        for (nid_size, total_len, flags) in [
            (936usize, 8 + 936, NIF_MESSAGE.0 | NIF_TIP.0 | NIF_STATE.0),
            (
                952,
                8 + 952,
                NIF_MESSAGE.0 | NIF_TIP.0 | NIF_STATE.0 | NIF_GUID.0,
            ),
            (
                956,
                8 + 956,
                NIF_MESSAGE.0 | NIF_TIP.0 | NIF_STATE.0 | NIF_GUID.0,
            ),
            (
                956,
                1484,
                NIF_MESSAGE.0 | NIF_TIP.0 | NIF_STATE.0 | NIF_GUID.0,
            ),
        ] {
            let mut pkt = vec![0u8; total_len];
            pkt[0..4].copy_from_slice(&TRAY_SIGNATURE.to_le_bytes());
            pkt[4..8].copy_from_slice(&NIM_ADD.0.to_le_bytes());
            pkt[8..12].copy_from_slice(&(nid_size as u32).to_le_bytes());
            pkt[12..16].copy_from_slice(&0x5555u32.to_le_bytes());
            pkt[16..20].copy_from_slice(&9u32.to_le_bytes());
            pkt[20..24].copy_from_slice(&flags.to_le_bytes());
            pkt[24..28].copy_from_slice(&(WM_USER + 9).to_le_bytes());
            for (i, u) in ahk_tip.iter().enumerate() {
                pkt[32 + i * 2..32 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
            if flags & NIF_GUID.0 != 0 {
                pkt[8 + GUID_OFFSET..8 + GUID_OFFSET + 16].fill(0x5A);
            }
            let parsed = parse_tray_update(&pkt).expect("valid V2/V3/V4 packet");
            assert_eq!(parsed.callback, Some(WM_USER + 9));
            assert_eq!(parsed.tooltip.as_deref(), Some("script.ahk"));
        }

        // NIF_TIP with truncated struct (<152 bytes) is rejected safely
        let mut short_tip = vec![0u8; 8 + 100];
        short_tip[0..4].copy_from_slice(&TRAY_SIGNATURE.to_le_bytes());
        short_tip[4..8].copy_from_slice(&NIM_ADD.0.to_le_bytes());
        short_tip[8..12].copy_from_slice(&100u32.to_le_bytes());
        short_tip[20..24].copy_from_slice(&NIF_TIP.0.to_le_bytes());
        assert!(parse_tray_update(&short_tip).is_none());
    }

    #[test]
    fn multi_script_same_exe_icons_are_preserved_with_unique_ids_and_targets() {
        let ahk = r"C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe";
        let t1 = NativeTrayTarget {
            hwnd: 0x1001,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };
        let t2 = NativeTrayTarget {
            hwnd: 0x2002,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };
        let icon1 = CapturedIcon {
            target: t1.clone(),
            pid: 101,
            exe_path: ahk.into(),
            tooltip: "shortcuts.ahk".into(),
            hidden: false,
        };
        let icon2 = CapturedIcon {
            target: t2.clone(),
            pid: 202,
            exe_path: ahk.into(),
            tooltip: "remaps.ahk".into(),
            hidden: false,
        };

        // Case 1: Single registry entry (no InitialTooltip -> fallback stem) + 2 live scripts
        let mut apps = vec![TrayAppItem {
            id: ahk.to_ascii_lowercase(),
            name: "AutoHotkey64".into(),
            exe_path: ahk.into(),
            icon_png: None,
            icon_raw: None,
            native_target: None,
            target_pid: None,
        }];
        merge_proxy_targets(&mut apps, vec![icon1.clone(), icon2.clone()]);
        assert_eq!(apps.len(), 2);
        assert_ne!(apps[0].id, apps[1].id);
        let names: HashSet<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert!(names.contains("shortcuts.ahk"));
        assert!(names.contains("remaps.ahk"));
        let targets: HashSet<isize> = apps
            .iter()
            .filter_map(|a| a.native_target.as_ref().map(|t| t.hwnd))
            .collect();
        assert!(targets.contains(&0x1001));
        assert!(targets.contains(&0x2002));
        let pids: HashSet<u32> = apps.iter().filter_map(|a| a.target_pid).collect();
        assert!(pids.contains(&101));
        assert!(pids.contains(&202));

        // Case 2: No registry entry yet + 2 live scripts (including one with invalid callback_msg)
        // must still preserve target_pid independently of native_target.
        let mut invalid_cb_icon = icon2.clone();
        invalid_cb_icon.target.callback_msg = WM_CLOSE;
        let mut invalid_apps = Vec::new();
        merge_proxy_targets(&mut invalid_apps, vec![icon1.clone(), invalid_cb_icon]);
        assert_eq!(invalid_apps.len(), 2);
        let invalid_tile = invalid_apps
            .iter()
            .find(|a| a.name == "remaps.ahk")
            .expect("remaps.ahk tile");
        assert_eq!(invalid_tile.native_target, None);
        assert_eq!(invalid_tile.target_pid, Some(202));

        // Case 3: No registry entry yet + 2 valid live scripts -> both appear with distinct IDs
        let mut empty_apps = Vec::new();
        merge_proxy_targets(&mut empty_apps, vec![icon1, icon2]);
        assert_eq!(empty_apps.len(), 2);
        assert_ne!(empty_apps[0].id, empty_apps[1].id);
        assert_eq!(empty_apps[0].name, "remaps.ahk");
        assert_eq!(empty_apps[1].name, "shortcuts.ahk");
        assert_eq!(empty_apps[0].native_target, Some(t2));
        assert_eq!(empty_apps[0].target_pid, Some(202));
        assert_eq!(empty_apps[1].native_target, Some(t1));
        assert_eq!(empty_apps[1].target_pid, Some(101));
    }

    #[test]
    fn path_normalization_handles_env_verbatim_slashes_short_paths_and_icon_headers() {
        assert_eq!(
            normalize_exe_path(r#"  "\\?\C:/Program Files//AutoHotkey/v2/AutoHotkey64.exe"  "#),
            r"C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe"
        );
        assert_eq!(
            normalize_exe_path(r"\\?\UNC\server\share\Tools\app.exe"),
            r"\\server\share\Tools\app.exe"
        );

        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let expanded = expand_env_vars(r"%SystemRoot%\System32\notepad.exe");
        assert!(
            expanded.eq_ignore_ascii_case(&format!(r"{system_root}\System32\notepad.exe")),
            "expanded={expanded}"
        );
        assert_eq!(
            expand_env_vars(r"%CHALZDOCK_NONEXISTENT_ENV_999%\app.exe"),
            r"%CHALZDOCK_NONEXISTENT_ENV_999%\app.exe"
        );

        let mut folder_cache = HashMap::new();
        let resolved_env =
            resolve_known_folder_path(r"%SystemRoot%/System32/notepad.exe", &mut folder_cache)
                .expect("resolve %SystemRoot%");
        assert!(resolved_env.eq_ignore_ascii_case(&format!(r"{system_root}\System32\notepad.exe")));

        // Verify valid PNG / BMP headers accepted and corrupt blobs rejected
        let mut valid_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        valid_png.extend_from_slice(&[0u8; 24]);
        assert!(has_supported_icon_image_header(&valid_png));
        assert!(!has_supported_icon_image_header(&[0xDE; 32]));
        assert!(!has_supported_icon_image_header(&valid_png[..12]));

        // Verify live 8.3 short path expansion on Windows (if filesystem has 8.3 names enabled)
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        let pf_wide: Vec<u16> = pf.encode_utf16().chain(std::iter::once(0)).collect();
        let mut short_buf = [0u16; 260];
        let short_len = unsafe {
            windows::Win32::Storage::FileSystem::GetShortPathNameW(
                PCWSTR(pf_wide.as_ptr()),
                Some(&mut short_buf),
            )
        };
        if short_len > 0 && (short_len as usize) < short_buf.len() {
            let short_pf = String::from_utf16_lossy(&short_buf[..short_len as usize]);
            if short_pf.contains('~') {
                assert!(
                    normalize_exe_path(&short_pf).eq_ignore_ascii_case(&pf),
                    "8.3 short path {short_pf} must expand to {pf}"
                );
                assert!(exe_paths_match(&short_pf, &pf));
            }
        }

        // Verify candidates_to_tray_apps_with_running matches normalized paths and drops invalid snapshots
        let running: HashSet<String> = [r"c:\program files\autohotkey\v2\autohotkey64.exe".into()]
            .into_iter()
            .collect();
        let apps = candidates_to_tray_apps_with_running(
            vec![RegCandidate {
                exe_path: r"\\?\C:/Program Files/AutoHotkey/v2/AutoHotkey64.exe".into(),
                file_name_lower: "autohotkey64.exe".into(),
                tooltip: "MyScript.ahk".into(),
                snapshot_png: Some(vec![0x11; 32]), // corrupt non-image blob
                is_promoted: false,
            }],
            &running,
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "MyScript.ahk");
        assert_eq!(apps[0].exe_path, r"C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe");
        assert!(apps[0].icon_png.is_none());
    }

    #[test]
    fn live_message_only_window_receives_taskbar_created_discovery() {
        use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, PM_REMOVE};

        unsafe {
            let msg_hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .expect("create HWND_MESSAGE window");

            let own_pid = std::process::id();
            let sent = post_taskbar_created_to_message_windows(
                *TASKBAR_CREATED,
                Some(own_pid),
                &[],
            );
            assert!(sent >= 1, "expected at least 1 message-only window notified");

            let mut msg = MSG::default();
            let received = PeekMessageW(
                &mut msg,
                msg_hwnd,
                *TASKBAR_CREATED,
                *TASKBAR_CREATED,
                PM_REMOVE,
            )
            .as_bool();
            let _ = DestroyWindow(msg_hwnd);
            assert!(
                received,
                "HWND_MESSAGE window must receive targeted TaskbarCreated message"
            );
        }
    }

    #[test]
    fn live_proxy_captures_ansi_and_v1_wide_and_hwnd_message_shell_notify_icons() {
        use windows::Win32::UI::Shell::{
            Shell_NotifyIconA, Shell_NotifyIconW, NOTIFYICONDATAA, NOTIFYICONDATAW,
        };

        let _guard = LIVE_PROXY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Spawn an isolated proxy without desktop-wide broadcast; verify Shell_NotifyIconW (V1 & V4),
        // Shell_NotifyIconA (ANSI), and HWND_MESSAGE registrations all capture cleanly via WM_COPYDATA.
        let proxy = TrayProxyService::spawn(false).expect("start test tray proxy");
        unsafe {
            let msg_hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .expect("create HWND_MESSAGE tray window");

            // 1. Wide V4 on HWND_MESSAGE with NIM_ADD (tip only) then NIM_MODIFY (add callback)
            let mut wide = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: msg_hwnd,
                uID: 0x404,
                uFlags: NIF_TIP,
                ..Default::default()
            };
            let tip_w: Vec<u16> = "ahk-msg.ahk\0".encode_utf16().collect();
            wide.szTip[..tip_w.len()].copy_from_slice(&tip_w);
            let _ = Shell_NotifyIconW(NIM_ADD, &wide);

            wide.uFlags = NIF_MESSAGE;
            wide.uCallbackMessage = WM_USER + 4;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &wide);

            // 2. ANSI Shell_NotifyIconA on the same HWND_MESSAGE with a distinct uID
            let mut ansi = NOTIFYICONDATAA {
                cbSize: std::mem::size_of::<NOTIFYICONDATAA>() as u32,
                hWnd: msg_hwnd,
                uID: 0x405,
                uFlags: NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: WM_USER + 5,
                ..Default::default()
            };
            for (dst, &src) in ansi.szTip.iter_mut().zip(b"ansi-script.ahk\0") {
                *dst = src as i8;
            }
            let _ = Shell_NotifyIconA(NIM_ADD, &ansi);

            let key_w = IconKey::Window(msg_hwnd.0 as isize, 0x404);
            let key_a = IconKey::Window(msg_hwnd.0 as isize, 0x405);
            let (cap_w, cap_a) = {
                let icons = PROXY_ICONS.lock().unwrap();
                (icons.get(&key_w).cloned(), icons.get(&key_a).cloned())
            };

            let _ = Shell_NotifyIconW(NIM_DELETE, &wide);
            let _ = Shell_NotifyIconA(NIM_DELETE, &ansi);
            let _ = DestroyWindow(msg_hwnd);
            drop(proxy);

            let w_icon = cap_w.expect("captured HWND_MESSAGE Shell_NotifyIconW");
            assert_eq!(w_icon.tooltip, "ahk-msg.ahk");
            assert_eq!(w_icon.target.callback_msg, WM_USER + 4);

            let a_icon = cap_a.expect("captured Shell_NotifyIconA");
            assert_eq!(a_icon.tooltip, "ansi-script.ahk");
            assert_eq!(a_icon.target.callback_msg, WM_USER + 5);

            // Verify GUID NIM_ADD with data.hWnd == 0 is NOT accepted (no unauthenticated wParam trust),
            // whereas GUID NIM_MODIFY with data.hWnd == 0 updates an already-known GUID entry.
            let mut zero_guid_add = tray_packet(NIM_ADD, NIF_GUID.0 | NIF_MESSAGE.0);
            zero_guid_add[12..16].fill(0);
            let cds = COPYDATASTRUCT {
                dwData: 1,
                cbData: zero_guid_add.len() as u32,
                lpData: zero_guid_add.as_mut_ptr() as *mut c_void,
            };
            PROXY_STOPPING.store(false, Ordering::Relaxed);
            let _ = inspect_copy_data(LPARAM(&cds as *const COPYDATASTRUCT as isize));
            let guid_key = IconKey::Guid([9; 16]);
            assert!(
                PROXY_ICONS.lock().unwrap().remove(&guid_key).is_none(),
                "GUID NIM_ADD with data.hWnd == 0 must not insert an unauthenticated entry"
            );
        }
    }

    #[test]
    fn zero_hwnd_non_guid_packets_rejected_and_known_guid_modify_preserved() {
        for message in [NIM_ADD, NIM_MODIFY, NIM_DELETE, NIM_SETVERSION] {
            let mut non_guid = tray_packet(message, NIF_MESSAGE.0);
            non_guid[12..16].fill(0); // data.hWnd == 0 without NIF_GUID
            assert!(
                parse_tray_update(&non_guid).is_none(),
                "non-GUID packet {message:?} with hwnd==0 must be rejected"
            );
        }

        // Known GUID entry accepts hwnd==0 on NIM_MODIFY/NIM_SETVERSION/NIM_DELETE
        // while preserving its original real target.hwnd and pid.
        let mut icons = IconTable::new();
        let add = parse_tray_update(&tray_packet(NIM_ADD, NIF_GUID.0 | NIF_MESSAGE.0)).unwrap();
        let key = IconKey::Guid([9; 16]);
        let orig_hwnd = add.hwnd;
        apply_tray_update(&mut icons, add, 77, |_| Some(APP_PATH.into()));
        assert_eq!(icons[&key].target.hwnd, orig_hwnd);
        assert_eq!(icons[&key].pid, 77);

        let mut modify_zero = tray_packet(NIM_MODIFY, NIF_GUID.0 | NIF_TIP.0);
        modify_zero[12..16].fill(0);
        modify_zero[32..36].copy_from_slice(&[b'O', 0, b'K', 0]);
        apply_tray_update(
            &mut icons,
            parse_tray_update(&modify_zero).unwrap(),
            0,
            |_| unreachable!(),
        );
        assert_eq!(icons[&key].target.hwnd, orig_hwnd);
        assert_eq!(icons[&key].pid, 77);
        assert_eq!(icons[&key].tooltip, "OK");

        // Fresh GUID NIM_ADD with hwnd==0 and pid==0 must not clobber or create entries
        let mut bad_add = tray_packet(NIM_ADD, NIF_GUID.0 | NIF_MESSAGE.0);
        bad_add[12..16].fill(0);
        apply_tray_update(
            &mut icons,
            parse_tray_update(&bad_add).unwrap(),
            0,
            |_| unreachable!(),
        );
        assert_eq!(icons[&key].target.hwnd, orig_hwnd);
        assert_eq!(icons[&key].pid, 77);
    }

    #[test]
    fn multi_script_open_and_force_stop_scoping_prevents_sibling_crosstalk() {
        let t1 = NativeTrayTarget {
            hwnd: 0x1001,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };
        let t2 = NativeTrayTarget {
            hwnd: 0x2002,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };
        let t2_recreated = NativeTrayTarget {
            hwnd: 0x2009,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };

        // Explicit live target locks open scope strictly to its verified PID (202)
        let scope = select_tray_open_scope(Some(&t2), Some(202), Some(202), &[]);
        assert_eq!(
            scope,
            TrayOpenScope::PidScoped {
                pid: 202,
                target: Some(t2.clone()),
            }
        );
        // Proxy icon with target_pid but no valid native_target stays strictly PID-scoped
        assert_eq!(
            select_tray_open_scope(None, Some(202), Some(202), &[(101, t1.clone())]),
            TrayOpenScope::PidScoped {
                pid: 202,
                target: None,
            }
        );
        assert!(!should_consider_window_for_scope(101, Some(202)));
        assert!(should_consider_window_for_scope(202, Some(202)));
        assert!(should_consider_window_for_scope(101, None));

        // Stale-target retry under PID 202 NEVER picks sibling PID 101, only PID 202
        assert_eq!(
            select_retry_target_for_scope(Some(202), &t2, &[(101, t1.clone())]),
            None
        );
        assert_eq!(
            select_retry_target_for_scope(
                Some(202),
                &t2,
                &[(101, t1.clone()), (202, t2_recreated.clone())],
            ),
            Some(t2_recreated)
        );

        // Two callback-less scripts sharing one exe must still populate distinct proxy PIDs and
        // block launching a third interpreter instance.
        let ahk_path = r"C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe";
        let callbackless_snapshot = vec![
            CapturedIcon {
                target: NativeTrayTarget {
                    hwnd: 0x3001,
                    u_id: 1,
                    callback_msg: 0,
                    version: 0,
                },
                pid: 101,
                exe_path: ahk_path.into(),
                tooltip: "script_a.ahk".into(),
                hidden: false,
            },
            CapturedIcon {
                target: NativeTrayTarget {
                    hwnd: 0x3002,
                    u_id: 1,
                    callback_msg: 0,
                    version: 0,
                },
                pid: 202,
                exe_path: ahk_path.into(),
                tooltip: "script_b.ahk".into(),
                hidden: false,
            },
        ];
        let pids = live_proxy_pids_for_exe_from_snapshot(&callbackless_snapshot, ahk_path);
        assert_eq!(pids, HashSet::from([101, 202]));
        assert!(!allow_launch_fallback_for_pids(Some(101), true, &pids));
        assert!(allow_launch_fallback_for_pids(
            Some(101),
            true,
            &HashSet::from([101])
        ));

        // Callback-less proxy icon merging onto a toolbar item must clear any toolbar callback
        // belonging to a different PID, while keeping a callback owned by the same PID.
        let mut mismatched_target = Some(t1.clone());
        preserve_matching_native_target(&mut mismatched_target, 202, |hwnd| {
            if hwnd == t1.hwnd { 101 } else { 0 }
        });
        assert_eq!(mismatched_target, None);

        let mut matching_target = Some(t2.clone());
        preserve_matching_native_target(&mut matching_target, 202, |hwnd| {
            if hwnd == t2.hwnd { 202 } else { 0 }
        });
        assert_eq!(matching_target, Some(t2.clone()));

        // Hidden-only merge must NEVER attach a sibling PID's hidden callback onto a tile
        // already owned by PID 101 (both via direct helper and via full merge_proxy_targets).
        let hidden_sibling = CapturedIcon {
            target: t2.clone(),
            pid: 202,
            exe_path: ahk_path.into(),
            tooltip: "script_b.ahk".into(),
            hidden: true,
        };
        let hidden_owner = CapturedIcon {
            target: t1.clone(),
            pid: 101,
            exe_path: ahk_path.into(),
            tooltip: "script_a.ahk".into(),
            hidden: true,
        };
        let mut owned_app = TrayAppItem {
            id: ahk_path.to_ascii_lowercase(),
            name: "AutoHotkey64".into(),
            exe_path: ahk_path.into(),
            icon_png: None,
            icon_raw: None,
            native_target: None,
            target_pid: Some(101),
        };
        merge_hidden_proxy_icon(&mut owned_app, std::slice::from_ref(&hidden_sibling), |_| 0);
        assert_eq!(owned_app.target_pid, Some(101));
        assert_eq!(
            owned_app.native_target, None,
            "PID 202 hidden callback must never attach to PID 101 tile"
        );
        // Full merge_proxy_targets branch with only PID 202 hidden icon
        let mut apps = vec![owned_app.clone()];
        merge_proxy_targets_with_canonicalizer(
            &mut apps,
            vec![hidden_sibling.clone()],
            |_| None,
        );
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].target_pid, Some(101));
        assert_eq!(apps[0].native_target, None);
        // When PID 101's own hidden icon is present alongside PID 202's, only PID 101 attaches
        let mut apps_both = vec![owned_app];
        merge_proxy_targets_with_canonicalizer(
            &mut apps_both,
            vec![hidden_sibling, hidden_owner],
            |_| None,
        );
        assert_eq!(apps_both[0].target_pid, Some(101));
        assert_eq!(apps_both[0].native_target, Some(t1.clone()));

        // Selected script #2 exited leaving 1 surviving sibling (#1): MUST abort instead of
        // activating the surviving sibling (both with native_target and with target_pid-only).
        assert_eq!(
            select_tray_open_scope(Some(&t2), Some(202), None, &[(101, t1.clone())]),
            TrayOpenScope::AbortStaleTarget
        );
        assert_eq!(
            select_tray_open_scope(None, Some(202), None, &[(101, t1.clone())]),
            TrayOpenScope::AbortStaleTarget
        );
        assert_eq!(
            select_tray_open_scope(
                Some(&t2),
                Some(202),
                None,
                &[(101, t1.clone()), (303, t2.clone())],
            ),
            TrayOpenScope::AbortStaleTarget
        );

        // Registry-only tile (no native_target and no target_pid) uses EXE-wide wake (Issue #5)
        assert_eq!(
            select_tray_open_scope(None, None, None, &[(101, t1.clone())]),
            TrayOpenScope::ExeWide {
                target: Some(t1.clone()),
            }
        );

        // Force-stop with specific live target kills ONLY that verified PID
        assert_eq!(
            decide_force_stop_scope(Some(&t2), Some(202), Some(202), 999),
            ForceStopScope::SinglePid(202)
        );
        // Force-stop with target_pid only (native_target == None) kills ONLY that PID
        assert_eq!(
            decide_force_stop_scope(None, Some(202), Some(202), 999),
            ForceStopScope::SinglePid(202)
        );
        // Force-stop with stale specific target or exited target_pid aborts instead of killing siblings
        assert_eq!(
            decide_force_stop_scope(Some(&t2), Some(202), None, 999),
            ForceStopScope::AbortStaleTarget
        );
        assert_eq!(
            decide_force_stop_scope(None, Some(202), None, 999),
            ForceStopScope::AbortStaleTarget
        );
        // Force-stop without specific target identity uses EXE-wide path-verified sweep
        assert_eq!(
            decide_force_stop_scope(None, None, None, 999),
            ForceStopScope::ExeWide
        );

        // EXE-wide force-stop NEVER kills unverified processes when query_exe_for_pid fails
        let ahk = r"C:\Program Files\AutoHotkey\v2\AutoHotkey64.exe";
        assert!(!should_terminate_process_for_exe(
            202,
            999,
            "autohotkey64.exe",
            "autohotkey64.exe",
            None,
            ahk,
        ));
        assert!(!should_terminate_process_for_exe(
            202,
            999,
            "autohotkey64.exe",
            "autohotkey64.exe",
            Some(r"D:\Other\AutoHotkey64.exe"),
            ahk,
        ));
        assert!(should_terminate_process_for_exe(
            202,
            999,
            "autohotkey64.exe",
            "autohotkey64.exe",
            Some(ahk),
            ahk,
        ));
    }

    #[test]
    fn junction_alias_merges_without_duplication_and_drive_guard_skips_unc() {
        assert!(!is_local_fixed_drive_path(r"\\server\share\App\tool.exe"));
        assert!(!is_local_fixed_drive_path(r"relative\tool.exe"));
        assert!(
            extract_tray_icon_if_local(r"\\nonexistent-offline-host\share\app.exe").is_none(),
            "UNC paths must immediately return None without touching the network"
        );
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        assert!(is_local_fixed_drive_path(&format!(
            r"{system_root}\System32\notepad.exe"
        )));

        // Stray '%' before a valid %SystemRoot% still expands cleanly
        assert!(expand_env_vars(r"C:\100%\%SystemRoot%\notepad.exe")
            .eq_ignore_ascii_case(&format!(r"C:\100%\{system_root}\notepad.exe")));

        // Pure deterministic canonical-alias merge test (independent of filesystem state)
        let fake_alias = r"C:\Scoop\apps\ahk\current\AutoHotkey64.exe";
        let fake_real = r"C:\Scoop\apps\ahk\2.0.19\AutoHotkey64.exe";
        let pure_canon = |p: &str| {
            let lower = p.to_ascii_lowercase();
            if lower == fake_alias.to_ascii_lowercase() || lower == fake_real.to_ascii_lowercase() {
                Some(fake_real.to_ascii_lowercase())
            } else {
                None
            }
        };
        let pure_target = NativeTrayTarget {
            hwnd: 0x4040,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };
        for (reg_path, proxy_path) in [(fake_alias, fake_real), (fake_real, fake_alias)] {
            let mut pure_apps = vec![TrayAppItem {
                id: reg_path.to_ascii_lowercase(),
                name: "AutoHotkey64".into(),
                exe_path: reg_path.into(),
                icon_png: None,
                icon_raw: None,
                native_target: None,
                target_pid: None,
            }];
            merge_proxy_targets_with_canonicalizer(
                &mut pure_apps,
                vec![CapturedIcon {
                    target: pure_target.clone(),
                    pid: 88,
                    exe_path: proxy_path.into(),
                    tooltip: "pure.ahk".into(),
                    hidden: false,
                }],
                pure_canon,
            );
            assert_eq!(pure_apps.len(), 1);
            assert_eq!(pure_apps[0].native_target, Some(pure_target.clone()));
            assert_eq!(pure_apps[0].target_pid, Some(88));
        }

        // Real NTFS directory junction test (requires no elevation on Windows)
        struct TempJunctionGuard {
            junc: std::path::PathBuf,
            base: std::path::PathBuf,
        }
        impl Drop for TempJunctionGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir(&self.junc);
                let _ = std::fs::remove_dir_all(&self.base);
            }
        }

        let base = std::env::temp_dir().join(format!("chalzdock_junc_test_{}", std::process::id()));
        let real_dir = base.join("2.0.19");
        let junc_dir = base.join("current");
        let _ = std::fs::remove_dir(&junc_dir);
        let _ = std::fs::remove_dir_all(&base);
        let _cleanup = TempJunctionGuard {
            junc: junc_dir.clone(),
            base: base.clone(),
        };
        std::fs::create_dir_all(&real_dir).expect("create temp real dir");
        let real_exe = real_dir.join("AutoHotkey64.exe");
        std::fs::write(&real_exe, b"stub").expect("create stub exe");

        let mklink = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_dir.to_string_lossy(),
                &real_dir.to_string_lossy(),
            ])
            .output()
            .expect("run mklink /J");
        let junc_exe = junc_dir.join("AutoHotkey64.exe");
        assert!(
            mklink.status.success() && junc_exe.exists(),
            "mklink /J must succeed on local NTFS temp dir (stderr: {})",
            String::from_utf8_lossy(&mklink.stderr)
        );

        let real_str = normalize_exe_path(&real_exe.to_string_lossy());
        let junc_str = normalize_exe_path(&junc_exe.to_string_lossy());
        assert!(exe_paths_match(&real_str, &junc_str));

        let target = NativeTrayTarget {
            hwnd: 0x3030,
            u_id: 0x404,
            callback_msg: WM_USER + 4,
            version: 0,
        };

        // Direction 1: Registry has junction path, Proxy has canonical real path
        let mut apps_dir1 = vec![TrayAppItem {
            id: junc_str.to_ascii_lowercase(),
            name: "AutoHotkey64".into(),
            exe_path: junc_str.clone(),
            icon_png: None,
            icon_raw: None,
            native_target: None,
            target_pid: None,
        }];
        merge_proxy_targets(
            &mut apps_dir1,
            vec![CapturedIcon {
                target: target.clone(),
                pid: 55,
                exe_path: real_str.clone(),
                tooltip: "main.ahk".into(),
                hidden: false,
            }],
        );
        assert_eq!(
            apps_dir1.len(),
            1,
            "registry=junction + proxy=real must merge without duplication"
        );
        assert_eq!(apps_dir1[0].native_target, Some(target.clone()));
        assert_eq!(apps_dir1[0].target_pid, Some(55));
        assert_eq!(apps_dir1[0].name, "main.ahk");

        // Direction 2: Registry has canonical real path, Proxy has junction path
        let mut apps_dir2 = vec![TrayAppItem {
            id: real_str.to_ascii_lowercase(),
            name: "AutoHotkey64".into(),
            exe_path: real_str.clone(),
            icon_png: None,
            icon_raw: None,
            native_target: None,
            target_pid: None,
        }];
        merge_proxy_targets(
            &mut apps_dir2,
            vec![CapturedIcon {
                target: target.clone(),
                pid: 55,
                exe_path: junc_str.clone(),
                tooltip: "main.ahk".into(),
                hidden: false,
            }],
        );
        assert_eq!(
            apps_dir2.len(),
            1,
            "registry=real + proxy=junction must merge without duplication"
        );
        assert_eq!(apps_dir2[0].native_target, Some(target));
        assert_eq!(apps_dir2[0].target_pid, Some(55));

        // candidates_to_tray_apps_with_running matches junction candidate against real running path
        let mut running = HashSet::new();
        running.insert(real_str.to_ascii_lowercase());
        if let Some(canon) = canonical_exe_key(&real_str) {
            running.insert(canon);
        }
        let matched = candidates_to_tray_apps_with_running(
            vec![RegCandidate {
                exe_path: junc_str,
                file_name_lower: "autohotkey64.exe".into(),
                tooltip: "main.ahk".into(),
                snapshot_png: None,
                is_promoted: false,
            }],
            &running,
        );
        assert_eq!(matched.len(), 1);
    }

    #[test]
    fn reg_read_string_reads_both_reg_sz_and_reg_expand_sz() {
        use windows::Win32::System::Registry::{
            RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        };

        let subkey = format!(
            "Software\\ChalzDockTestTray_{}",
            std::process::id()
        );
        let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut hkey = HKEY::default();
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_wide.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
            .ok()
            .expect("create test reg key");

            let raw_sz: Vec<u16> = r"C:\Apps\Plain.exe\0"
                .trim_end_matches(r"\0")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let raw_expand: Vec<u16> = r"%SystemRoot%\System32\notepad.exe"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let sz_bytes =
                std::slice::from_raw_parts(raw_sz.as_ptr() as *const u8, raw_sz.len() * 2);
            let exp_bytes =
                std::slice::from_raw_parts(raw_expand.as_ptr() as *const u8, raw_expand.len() * 2);

            let _ = RegSetValueExW(hkey, w!("PlainPath"), 0, REG_SZ, Some(sz_bytes));
            let _ = RegSetValueExW(hkey, w!("ExpandPath"), 0, REG_EXPAND_SZ, Some(exp_bytes));

            let got_sz = reg_read_string(hkey, w!("PlainPath"));
            let got_exp = reg_read_string(hkey, w!("ExpandPath"));

            let _ = RegCloseKey(hkey);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(subkey_wide.as_ptr()));

            assert_eq!(got_sz.as_deref(), Some(r"C:\Apps\Plain.exe"));
            let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            assert!(
                got_exp
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&format!(r"{system_root}\System32\notepad.exe"))),
                "got_exp={got_exp:?}"
            );
        }
    }

    #[test]
    fn shared_payload_validation_enforces_exact_bounds_and_rejects_unknown_or_overflow() {
        // WM_USER + 81 (RECT = 16 bytes)
        assert_eq!(validate_shared_payload(TBM_SET_THUMBNAIL_CLIP, &[0u8; 15]), None);
        assert_eq!(
            validate_shared_payload(TBM_SET_THUMBNAIL_CLIP, &[7u8; 16]).map(|s| s.len()),
            Some(16)
        );
        assert_eq!(
            validate_shared_payload(TBM_SET_THUMBNAIL_CLIP, &[7u8; 64]).map(|s| s.len()),
            Some(16)
        );

        // WM_USER + 80 / 85 (bounded NUL-terminated UTF-16, copies strictly up to and including NUL)
        let mut utf16_padded: Vec<u8> = "Hi\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        utf16_padded.extend_from_slice(&[0xAA; 16]);
        assert_eq!(
            validate_shared_payload(TBM_SET_THUMBNAIL_TOOLTIP, &utf16_padded).map(|s| s.len()),
            Some(6)
        );
        assert_eq!(
            validate_shared_payload(TBM_MSG_85, &utf16_padded).map(|s| s.len()),
            Some(6)
        );
        // Unterminated UTF-16 rejected
        let unterminated: Vec<u8> = "Hi".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(validate_shared_payload(TBM_SET_THUMBNAIL_TOOLTIP, &unterminated), None);

        // WM_USER + 76 / 77 (4 + count * size_of::<THUMBBUTTON>() strictly <= owned.len())
        let btn_size = std::mem::size_of::<THUMBBUTTON>();
        let mut two_btns = vec![0u8; 4 + 2 * btn_size + 32];
        two_btns[0..4].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(
            validate_shared_payload(TBM_THUMBBAR_ADD, &two_btns).map(|s| s.len()),
            Some(4 + 2 * btn_size)
        );
        // Truncated THUMBBUTTON array rejected
        assert_eq!(
            validate_shared_payload(TBM_THUMBBAR_UPDATE, &two_btns[..4 + btn_size]),
            None
        );
        // Zero count rejected
        let mut zero_btns = vec![0u8; 4 + btn_size];
        zero_btns[0..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(validate_shared_payload(TBM_THUMBBAR_ADD, &zero_btns), None);
        // Arithmetic overflow count rejected
        let mut overflow_btns = vec![0u8; 64];
        overflow_btns[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(validate_shared_payload(TBM_THUMBBAR_ADD, &overflow_btns), None);

        // WM_USER + 78 non-zero payload rejected (unknown wire length framing)
        assert_eq!(validate_shared_payload(TBM_THUMBBAR_SET_IMAGELIST, &[0u8; 256]), None);
        // Empty or oversized buffers rejected
        assert_eq!(validate_shared_payload(TBM_SET_THUMBNAIL_CLIP, &[]), None);
    }

    #[test]
    fn timeout_free_decision_and_deferred_queue_prevent_explorer_uaf() {
        use windows::Win32::Foundation::ERROR_TIMEOUT;

        assert_eq!(decide_shared_free_action(true, 0), SharedFreeAction::FreeNow);
        // Only definitive non-delivery (invalid window handle) frees immediately on failure
        assert_eq!(
            decide_shared_free_action(false, ERROR_INVALID_WINDOW_HANDLE.0),
            SharedFreeAction::FreeNow
        );
        // Timeout AND ambiguous failures (0 or unknown error) must defer to prevent UAF
        assert_eq!(
            decide_shared_free_action(false, ERROR_TIMEOUT.0),
            SharedFreeAction::DeferUntilProcessExit
        );
        assert_eq!(
            decide_shared_free_action(false, 0),
            SharedFreeAction::DeferUntilProcessExit
        );
        assert_eq!(
            decide_shared_free_action(false, 5),
            SharedFreeAction::DeferUntilProcessExit
        );

        // Pre-allocation reservation tracks capacity accurately and refuses when full
        let mut q = DeferredSharedFreeQueue::default();
        for i in 0..MAX_DEFERRED_SHARED_FREES {
            assert!(
                q.try_reserve_slot(|_, _| false),
                "slot {i} should reserve while below capacity"
            );
            q.commit_reserved(0xC000 + i as isize, 4242, 100_000);
        }
        assert_eq!(q.len(), MAX_DEFERRED_SHARED_FREES);
        // At capacity with live Explorer (4242, 100_000): refuse new reservation/allocation
        assert!(
            !q.try_reserve_slot(|_, _| false),
            "full deferred queue must refuse new allocations rather than silently dropping handles"
        );

        // Reaping a terminated exact (pid, creation_time) frees capacity without calling SHFreeShared,
        // while keeping entries for a newer Explorer instance even if it recycled PID 4242!
        let reaped = q.reap_terminated(|pid, created| pid == 4242 && created == 100_000);
        assert_eq!(reaped, MAX_DEFERRED_SHARED_FREES);
        assert_eq!(q.len(), 0);

        // Normal completion releases its reserved slot cleanly without enqueuing
        assert!(q.try_reserve_slot(|_, _| false));
        assert_eq!(q.occupied(), 1);
        q.release_reserved();
        assert_eq!(q.occupied(), 0);
        assert_eq!(q.len(), 0);

        // Distinguish same PID with different creation_time (recycled PID)
        assert!(q.try_reserve_slot(|_, _| false));
        q.commit_reserved(0xC101, 4242, 100_000); // old exited instance
        assert!(q.try_reserve_slot(|_, _| false));
        q.commit_reserved(0xC102, 4242, 200_000); // new live instance that recycled PID 4242
        let reaped_old = q.reap_terminated(|pid, created| pid == 4242 && created == 100_000);
        assert_eq!(reaped_old, 1);
        assert_eq!(q.len(), 1);

        // Regression test: global DeferredSlotReservation::try_reserve() until full returns None
        // on overflow without deadlocking and preserves exact reserved count.
        let _guard = LIVE_PROXY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut held = Vec::with_capacity(MAX_DEFERRED_SHARED_FREES);
        while let Some(slot) = DeferredSlotReservation::try_reserve() {
            held.push(slot);
            if held.len() > MAX_DEFERRED_SHARED_FREES {
                panic!("exceeded MAX_DEFERRED_SHARED_FREES");
            }
        }
        assert!(
            DeferredSlotReservation::try_reserve().is_none(),
            "overflow reservation must return None without deadlocking"
        );
        let reserved_while_full = DEFERRED_SHARED_FREES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reserved;
        assert_eq!(reserved_while_full, held.len());
        drop(held);
        let reserved_after_drop = DEFERRED_SHARED_FREES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reserved;
        assert_eq!(reserved_after_drop, 0);
    }

    #[test]
    fn taskband_target_validation_and_sync_reentrancy_guard_block_unsafe_forwards() {
        // Valid Explorer target
        assert!(is_valid_taskband_target(0x10100, 0x20200, 5000, 5000, 1234, true));
        // Recycled HWND now owned by a different PID -> reject
        assert!(!is_valid_taskband_target(0x10100, 0x20200, 5000, 6000, 1234, true));
        // Owned by our own PID -> reject
        assert!(!is_valid_taskband_target(0x10100, 0x20200, 1234, 1234, 1234, true));
        // Self-forwarding loop -> reject
        assert!(!is_valid_taskband_target(0x20200, 0x20200, 5000, 5000, 1234, true));
        // Dead HWND -> reject
        assert!(!is_valid_taskband_target(0x10100, 0x20200, 5000, 5000, 1234, false));

        // Reentrancy guard allows first entry, blocks nested entry, and restores on drop
        let outer = SyncForwardGuard::try_enter().expect("first entry must succeed");
        assert!(
            SyncForwardGuard::try_enter().is_none(),
            "nested synchronous forward on proxy thread must be blocked"
        );
        drop(outer);
        assert!(
            SyncForwardGuard::try_enter().is_some(),
            "reentrancy guard must clear on drop"
        );
    }

    #[test]
    fn live_taskband_proxy_intercepts_progress_and_cleans_up_on_drop() {
        use crate::shell::progress::ProgressState;

        let _guard = LIVE_PROXY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        live_progress_tracker().clear();
        let proxy = TrayProxyService::spawn(false).expect("start test tray proxy");
        unsafe {
            let prop = GetPropW(proxy.hwnd, TASKBAND_PROP);
            let tb_proxy = HWND(prop.0);
            assert!(!tb_proxy.0.is_null(), "TaskbandHWND prop must point to taskband_proxy");
            assert_eq!(
                tb_proxy.0 as isize,
                TASKBAND_PROXY_HWND.load(Ordering::Relaxed),
                "shell_tray_proxy must advertise taskband_proxy"
            );
            assert!(IsWindow(tb_proxy).as_bool());

            let dummy_hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            )
            .expect("create dummy progress window");

            let _ = PostMessageW(
                tb_proxy,
                TBM_SET_PROGRESS_VALUE,
                WPARAM(dummy_hwnd.0 as usize),
                LPARAM(32767),
            );
            let _ = PostMessageW(
                tb_proxy,
                TBM_SET_PROGRESS_STATE,
                WPARAM(dummy_hwnd.0 as usize),
                LPARAM(2),
            );

            // Wait briefly for the proxy thread to drain posted messages
            let mut found = None;
            for _ in 0..40 {
                let snap = live_progress_tracker().snapshot_and_prune();
                if let Some(item) = snap.items.iter().find(|i| i.hwnd == dummy_hwnd.0 as isize) {
                    found = Some(item.clone());
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = DestroyWindow(dummy_hwnd);
            drop(proxy);

            let item = found.expect("taskband_proxy must record WM_USER+64/65 in LiveProgressTracker");
            assert_eq!(item.state, ProgressState::Normal);
            assert!((item.progress - 0.5).abs() < 0.01);
            assert!(
                live_progress_tracker().is_empty(),
                "live_progress_tracker must be cleared automatically on proxy teardown"
            );
            assert!(
                !IsWindow(tb_proxy).as_bool(),
                "taskband_proxy must be destroyed cleanly on TrayProxyService drop"
            );
        }
    }

    #[test]
    fn remarshal_shared_roundtrips_rect_without_freeing_caller_handle() {
        let fns = SHARED_MEM_FNS.as_ref().expect("shlwapi shared mem exports");
        let own_pid = std::process::id();

        static RECEIVED_RECT: Mutex<Option<[i32; 4]>> = Mutex::new(None);
        unsafe extern "system" fn mock_tb_proc(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
        ) -> LRESULT {
            if msg == TBM_SET_THUMBNAIL_CLIP && lp.0 != 0 {
                if let Some(fns) = SHARED_MEM_FNS.as_ref() {
                    let pid = std::process::id();
                    let ptr = (fns.lock)(HANDLE(lp.0 as *mut c_void), pid);
                    if !ptr.is_null() {
                        let rect = std::ptr::read_unaligned(ptr as *const [i32; 4]);
                        *RECEIVED_RECT.lock().unwrap() = Some(rect);
                        let _ = (fns.unlock)(ptr);
                        return LRESULT(1);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }

        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let instance = HINSTANCE(module.0);
            let cls_name = w!("ChalzDockMockTaskbandRectTest");
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(mock_tb_proc),
                lpszClassName: cls_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            let target = CreateWindowExW(
                Default::default(),
                cls_name,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                instance,
                None,
            )
            .expect("create mock target");

            let expected = [10i32, 20, 310, 220];
            let caller_h = (fns.alloc)(
                expected.as_ptr() as *const c_void,
                std::mem::size_of_val(&expected) as u32,
                own_pid,
            );
            assert!(!caller_h.0.is_null());

            *RECEIVED_RECT.lock().unwrap() = None;
            let res = remarshal_and_send_shared(
                target,
                own_pid,
                query_process_creation_time(own_pid).unwrap_or(0),
                TBM_SET_THUMBNAIL_CLIP,
                WPARAM(0),
                LPARAM(caller_h.0 as isize),
            );
            assert_eq!(res, LRESULT(1));
            assert_eq!(*RECEIVED_RECT.lock().unwrap(), Some(expected));

            // Caller's handle must STILL be lockable & intact (proxy must never free caller's lp)
            let verify_ptr = (fns.lock)(caller_h, own_pid);
            assert!(!verify_ptr.is_null());
            let still_there = std::ptr::read_unaligned(verify_ptr as *const [i32; 4]);
            assert_eq!(still_there, expected);
            let _ = (fns.unlock)(verify_ptr);
            let _ = (fns.free)(caller_h, own_pid);

            let _ = DestroyWindow(target);
            let _ = UnregisterClassW(cls_name, instance);
        }
    }
}
