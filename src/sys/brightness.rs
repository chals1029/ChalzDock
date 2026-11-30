use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_NOT_ALL_ASSIGNED, HANDLE};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_LWIN,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APPLY_DEBOUNCE: Duration = Duration::from_millis(150);
const POWERSHELL_TIMEOUT: Duration = Duration::from_secs(4);
const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(25);
const BRIGHTNESS_EXIT_OFFSET: i32 = 100;
const PERCENT_MASK: i32 = 0x7f;
const SUPPORTED: i32 = 1 << 7;
const PENDING: i32 = 1 << 8;
const REVISION_STEP: i32 = 1 << 9;

#[derive(Default)]
struct State {
    // The upper bits distinguish writes even if a slider returns to the same percentage.
    brightness: AtomicI32,
    refresh: AtomicBool,
}

impl State {
    fn set_percent(&self, pct: u8) {
        let _ = self
            .brightness
            .try_update(Ordering::AcqRel, Ordering::Acquire, |previous| {
                let revision = (previous & !(REVISION_STEP - 1)).wrapping_add(REVISION_STEP);
                Some(revision | (previous & SUPPORTED) | PENDING | i32::from(pct.min(100)))
            });
    }

    fn percent(&self) -> Option<u8> {
        let value = self.brightness.load(Ordering::Acquire);
        (value & SUPPORTED != 0).then_some(percent_from(value))
    }

    fn publish(&self, snapshot: i32, result: Option<u8>) {
        let revision = snapshot & !(REVISION_STEP - 1);
        let value = result.map_or(revision, |pct| revision | SUPPORTED | i32::from(pct));
        // An in-flight PowerShell result must never replace a newer slider target.
        let _ =
            self.brightness
                .compare_exchange(snapshot, value, Ordering::AcqRel, Ordering::Acquire);
    }
}

fn percent_from(value: i32) -> u8 {
    (value & PERCENT_MASK) as u8
}

pub struct BrightnessController {
    state: Arc<State>,
    wake: SyncSender<()>,
}

impl Default for BrightnessController {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessController {
    pub fn new() -> Self {
        let (wake, requests) = mpsc::sync_channel(1);
        let state = Arc::new(State::default());
        let worker_state = Arc::clone(&state);
        // The worker stays idle until a user requests a refresh or sets brightness.
        let _ = thread::Builder::new()
            .name("display-brightness".into())
            .spawn(move || run_worker(&requests, &worker_state));
        Self { state, wake }
    }

    pub fn request_refresh(&self) {
        self.state.refresh.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
    }

    pub fn set_percent(&self, pct: u8) {
        self.state.set_percent(pct);
        let _ = self.wake.try_send(());
    }

    pub fn percent(&self) -> Option<u8> {
        self.state.percent()
    }

    pub fn supported(&self) -> bool {
        self.percent().is_some()
    }
}

fn run_worker(requests: &Receiver<()>, state: &State) {
    while requests.recv().is_ok() {
        let Ok(target) = wait_for_target(requests, state, APPLY_DEBOUNCE) else {
            return;
        };
        if let Some(target) = target {
            let pct = percent_from(target);
            let snapshot = target & !PENDING;
            if state
                .brightness
                .compare_exchange(target, snapshot, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                state.publish(snapshot, apply_brightness(pct).then_some(pct));
            }
        }

        let snapshot = state.brightness.load(Ordering::Acquire);
        if snapshot & PENDING == 0 && state.refresh.swap(false, Ordering::AcqRel) {
            state.publish(snapshot, read_brightness());
        }
    }
}

fn wait_for_target(
    requests: &Receiver<()>,
    state: &State,
    debounce: Duration,
) -> Result<Option<i32>, RecvTimeoutError> {
    let mut target = state.brightness.load(Ordering::Acquire);
    if target & PENDING == 0 {
        return Ok(None);
    }
    let mut deadline = Instant::now() + debounce;
    loop {
        match requests.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(err) => return Err(err),
        }

        let latest = state.brightness.load(Ordering::Acquire);
        if latest != target {
            target = latest;
            deadline = Instant::now() + debounce;
        } else if Instant::now() >= deadline {
            return Ok(Some(target));
        }
    }
}

fn run_powershell(script: &str, timeout: Duration) -> Option<ExitStatus> {
    let mut system_directory = [0; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut system_directory)) } as usize;
    if len == 0 || len >= system_directory.len() {
        return None;
    }
    let executable = PathBuf::from(OsString::from_wide(&system_directory[..len]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(executable)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(
                    PROCESS_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            _ => {
                if child.kill().is_ok() {
                    let _ = child.wait();
                }
                return None;
            }
        }
    }
}

fn read_brightness() -> Option<u8> {
    // Return the percentage through the exit code so there is no output pipe to drain.
    let code = run_powershell(
        &format!(
            "$ErrorActionPreference = 'Stop'; \
             $pct = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -Filter 'Active = TRUE' \
             -OperationTimeoutSec 3 | Select-Object -First 1 -ExpandProperty CurrentBrightness; \
             if ($null -eq $pct -or $pct -gt 100) {{ exit 1 }}; \
             exit ({BRIGHTNESS_EXIT_OFFSET} + [int]$pct)"
        ),
        POWERSHELL_TIMEOUT,
    )?.code()?;
    (BRIGHTNESS_EXIT_OFFSET..=BRIGHTNESS_EXIT_OFFSET + 100)
        .contains(&code)
        .then(|| (code - BRIGHTNESS_EXIT_OFFSET) as u8)
}

fn apply_brightness(pct: u8) -> bool {
    // Get-CimInstance objects expose WMI methods through Invoke-CimMethod.
    run_powershell(
        &format!(
            "$ErrorActionPreference = 'Stop'; \
         $panel = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods \
         -Filter 'Active = TRUE' -OperationTimeoutSec 3 | Select-Object -First 1; \
         if ($null -eq $panel) {{ exit 1 }}; \
         $result = Invoke-CimMethod -InputObject $panel -MethodName WmiSetBrightness \
         -OperationTimeoutSec 3 -Arguments @{{Timeout = [uint32]1; Brightness = [byte]{pct}}}; \
         if ($result.ReturnValue -ne 0) {{ exit 1 }}"
        ),
        POWERSHELL_TIMEOUT,
    )
    .is_some_and(|status| status.success())
}

pub fn open_quick_settings() {
    trigger_windows_quick_settings();
}

pub fn trigger_windows_quick_settings() {
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_LWIN, KEYEVENTF_EXTENDEDKEY),
        key(VK_A, KEYBD_EVENT_FLAGS(0)),
        key(VK_A, KEYEVENTF_KEYUP),
        key(VK_LWIN, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn open_wifi_settings() {
    open_settings(w!("ms-settings:network-wifi"));
}

pub fn open_bluetooth_settings() {
    open_settings(w!("ms-settings:bluetooth"));
}

fn open_settings(uri: PCWSTR) {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            uri,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[link(name = "powrprof")]
extern "system" {
    fn SetSuspendState(hibernate: u8, force: u8, disable_wake_events: u8) -> u8;
}

/// Call from a background thread. The result is available when Windows returns.
pub fn sleep_pc() -> bool {
    static SUSPENDING: AtomicBool = AtomicBool::new(false);

    if SUSPENDING.swap(true, Ordering::AcqRel) {
        return false;
    }
    let suspended = suspend_with_shutdown_privilege();
    SUSPENDING.store(false, Ordering::Release);
    suspended
}

fn suspend_with_shutdown_privilege() -> bool {
    unsafe {
        let mut luid = Default::default();
        if LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid).is_err() {
            return false;
        }

        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return false;
        }

        let enable = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let mut previous = TOKEN_PRIVILEGES::default();
        let mut previous_size = 0;
        let adjusted = AdjustTokenPrivileges(
            token,
            false,
            Some(&enable),
            std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
            Some(&mut previous),
            Some(&mut previous_size),
        );
        let suspended = if adjusted.is_ok() && GetLastError() != ERROR_NOT_ALL_ASSIGNED {
            let suspended = SetSuspendState(0, 0, 0) != 0;
            let _ = AdjustTokenPrivileges(token, false, Some(&previous), 0, None, None);
            suspended
        } else {
            false
        };

        let _ = CloseHandle(token);
        suspended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_out_a_stuck_powershell_and_accepts_subsequent_commands() {
        assert!(run_powershell("Start-Sleep -Seconds 30", Duration::from_millis(100)).is_none());
        let status = run_powershell("exit 154", POWERSHELL_TIMEOUT).unwrap();
        assert_eq!(status.code(), Some(154));
    }

    #[test]
    fn clamps_targets_and_updates_a_supported_cache_immediately() {
        let state = State::default();
        assert_eq!(state.percent(), None);
        state.publish(0, Some(40));

        state.set_percent(u8::MAX);
        assert_eq!(state.percent(), Some(100));
        state.set_percent(0);
        assert_eq!(state.percent(), Some(0));
    }

    #[test]
    fn coalesces_a_slider_burst_to_the_latest_target() {
        let (wake, requests) = mpsc::sync_channel(1);
        let state = State::default();

        for pct in 1..=60 {
            state.set_percent(pct);
            let _ = wake.try_send(());
        }

        let target = wait_for_target(&requests, &state, Duration::ZERO)
            .unwrap()
            .unwrap();
        assert_eq!(percent_from(target), 60);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn in_flight_refresh_cannot_overwrite_a_newer_slider_target() {
        let state = State::default();
        state.publish(0, Some(40));
        let snapshot = state.brightness.load(Ordering::Acquire);

        state.set_percent(70);
        state.set_percent(40);
        state.publish(snapshot, Some(10));

        assert_eq!(state.percent(), Some(40));
    }
}
