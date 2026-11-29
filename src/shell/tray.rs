use crate::shell::icons::{extract_icon, RawIcon};
use crate::shell::windows::launch_target;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindow, SW_RESTORE,
};

#[derive(Clone)]
pub struct TrayAppItem {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub icon_png: Option<Vec<u8>>,
    pub icon_raw: Option<RawIcon>,
}

struct RegCandidate {
    exe_path: String,
    file_name_lower: String,
    tooltip: String,
    snapshot_png: Option<Vec<u8>>,
    is_promoted: bool,
}

/// Enumerates real running Windows 11 notification-area tray apps by reading
/// `HKCU\Control Panel\NotifyIconSettings` and intersecting with live running processes.
pub fn enumerate_running_tray_apps() -> Vec<TrayAppItem> {
    let candidates = read_notify_icon_settings();
    if candidates.is_empty() {
        return Vec::new();
    }

    let wanted_names: HashSet<String> = candidates
        .iter()
        .map(|c| c.file_name_lower.clone())
        .collect();
    let running_paths = running_process_paths(&wanted_names);
    if running_paths.is_empty() {
        return Vec::new();
    }

    let mut seen_paths = HashSet::new();
    let mut apps = Vec::new();

    for cand in candidates {
        let lower_path = cand.exe_path.to_ascii_lowercase();
        if !running_paths.contains(&lower_path) {
            continue;
        }
        if !seen_paths.insert(lower_path.clone()) {
            continue;
        }
        let name = if !cand.tooltip.is_empty() {
            cand.tooltip
        } else {
            Path::new(&cand.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("App")
                .to_string()
        };
        let icon_raw = if cand.snapshot_png.is_none() {
            extract_icon(&cand.exe_path, 48)
        } else {
            None
        };
        apps.push(TrayAppItem {
            id: lower_path,
            name,
            exe_path: cand.exe_path,
            icon_png: cand.snapshot_png,
            icon_raw,
        });
    }

    apps.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    apps
}

/// Focuses an existing window owned by the tray app's process, or launches its executable.
pub fn open_tray_app(exe_path: &str) {
    let target_lower = exe_path.to_ascii_lowercase();

    struct SearchCtx {
        target_lower: String,
        found: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut SearchCtx);
        if !ctx.found.0.is_null() {
            return BOOL(0);
        }
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        if let Some(path) = query_exe_for_pid(pid) {
            if path.eq_ignore_ascii_case(&ctx.target_lower) {
                ctx.found = hwnd;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        target_lower,
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
        let found_hwnd = ctx.found;
        if !found_hwnd.0.is_null() {
            if IsIconic(found_hwnd).as_bool() {
                let _ = ShowWindow(found_hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(found_hwnd);
            return;
        }
    }

    launch_target(exe_path);
}

/// Force-stops every running process matching `exe_path` (handles multi-process apps like Discord/Spotify).
pub fn force_stop_tray_app(exe_path: &str) -> usize {
    let target_lower = exe_path.to_ascii_lowercase();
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
                if entry.th32ProcessID > 4 && entry.th32ProcessID != std::process::id() {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe_name =
                        String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
                    let matches = if exe_name == target_name {
                        query_exe_for_pid(entry.th32ProcessID)
                            .map(|p| p.eq_ignore_ascii_case(&target_lower))
                            .unwrap_or(true)
                    } else {
                        false
                    };
                    if matches {
                        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                            if TerminateProcess(h, 1).is_ok() {
                                stopped += 1;
                            }
                            let _ = CloseHandle(h);
                        }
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
                    if !fname.is_empty()
                        && fname != "explorer.exe"
                        && fname != "chalzdock.exe"
                        && fname != "smoked-dock.exe"
                        && fname != "opentaskbar.exe"
                    {
                        let raw_tip = reg_read_string(sub_key, w!("InitialTooltip"))
                            .unwrap_or_default();
                        let clean_tip = raw_tip
                            .trim_matches(|c: char| {
                                c.is_whitespace()
                                    || matches!(c, '\u{202a}' | '\u{202c}' | '\u{200e}' | '\u{200f}')
                            })
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let is_promoted = reg_read_dword(sub_key, w!("IsPromoted")) == Some(1);
                        let snapshot_png = reg_read_binary(sub_key, w!("IconSnapshot"))
                            .filter(|b| b.len() > 16);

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

    out.sort_by(|a, b| b.is_promoted.cmp(&a.is_promoted));
    out
}

unsafe fn reg_read_string(hkey: HKEY, name: PCWSTR) -> Option<String> {
    let mut ty = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    if RegQueryValueExW(hkey, name, None, Some(&mut ty), None, Some(&mut size)).is_err()
        || ty != REG_SZ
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
    Some(String::from_utf16_lossy(&buf[..end]))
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
    let mut ty = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    if RegQueryValueExW(hkey, name, None, Some(&mut ty), None, Some(&mut size)).is_err()
        || ty != REG_BINARY
        || size == 0
        || size > 256 * 1024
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

fn resolve_known_folder_path(
    raw: &str,
    cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    if !raw.starts_with('{') {
        return Some(raw.to_string());
    }
    let end = raw.find('}')?;
    let guid_str = &raw[1..end];
    let rel = raw[end + 1..].trim_start_matches(['\\', '/']);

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

    Some(format!("{}\\{}", base.trim_end_matches('\\'), rel))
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
                        paths.insert(full.to_ascii_lowercase());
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

fn query_exe_for_pid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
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
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}
