use crate::shell::icons::{extract_icon, RawIcon};
use std::collections::HashSet;
use std::ffi::c_void;
use windows::core::{GUID, HRESULT, Interface, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, BOOL};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateInactive, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct AudioState {
    pub volume: f32,
    pub muted: bool,
    pub mic_volume: f32,
    pub mic_muted: bool,
    pub has_mic: bool,
    #[allow(dead_code)]
    pub available: bool,
}

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    #[allow(dead_code)]
    pub is_input: bool,
}

pub struct AppAudioSession {
    pub id: String,
    pub pid: u32,
    pub name: String,
    #[allow(dead_code)]
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub icon: Option<RawIcon>,
    handle: ISimpleAudioVolume,
}

impl AppAudioSession {
    pub fn set_volume(&mut self, level: f32) {
        let clamped = level.clamp(0.0, 1.0);
        unsafe {
            if self.handle.SetMasterVolume(clamped, std::ptr::null()).is_ok() {
                self.volume = clamped;
                if self.muted && clamped > 0.005 {
                    let _ = self.handle.SetMute(false, std::ptr::null());
                    self.muted = false;
                }
            }
        }
    }

    pub fn toggle_mute(&mut self) {
        let next = !self.muted;
        unsafe {
            if self.handle.SetMute(BOOL(next as i32), std::ptr::null()).is_ok() {
                self.muted = next;
            }
        }
    }
}

pub struct AudioController {
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: Option<IAudioEndpointVolume>,
    mic_endpoint: Option<IAudioEndpointVolume>,
    last_vol_pct: i32,
    last_muted: bool,
}

impl AudioController {
    pub fn new() -> Self {
        let mut ctrl = Self {
            enumerator: None,
            endpoint: None,
            mic_endpoint: None,
            last_vol_pct: -1,
            last_muted: false,
        };
        ctrl.reconnect();
        if let Some(st) = ctrl.read_raw() {
            ctrl.last_vol_pct = (st.volume * 100.0).round() as i32;
            ctrl.last_muted = st.muted;
        }
        ctrl
    }

    pub fn reconnect(&mut self) {
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
                    Ok(e) => e,
                    Err(_) => return,
                };
            self.endpoint = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
                .ok()
                .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok());
            self.mic_endpoint = enumerator
                .GetDefaultAudioEndpoint(eCapture, eMultimedia)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole))
                .ok()
                .and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok());
            self.enumerator = Some(enumerator);
        }
    }

    fn read_raw(&self) -> Option<AudioState> {
        let ep = self.endpoint.as_ref()?;
        unsafe {
            let vol = ep.GetMasterVolumeLevelScalar().ok()?.clamp(0.0, 1.0);
            let muted = ep.GetMute().ok()?.as_bool();
            let (mic_volume, mic_muted, has_mic) = if let Some(mic) = &self.mic_endpoint {
                let mv = mic.GetMasterVolumeLevelScalar().unwrap_or(0.0).clamp(0.0, 1.0);
                let mm = mic.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                (mv, mm, true)
            } else {
                (0.0, false, false)
            };
            Some(AudioState {
                volume: vol,
                muted,
                mic_volume,
                mic_muted,
                has_mic,
                available: true,
            })
        }
    }

    /// Polls current audio state; returns `(state, output_changed_since_last_poll)`.
    pub fn poll(&mut self) -> (AudioState, bool) {
        if self.endpoint.is_none() {
            self.reconnect();
        }
        let Some(state) = self.read_raw() else {
            self.endpoint = None;
            return (AudioState::default(), false);
        };
        let pct = (state.volume * 100.0).round() as i32;
        let changed =
            self.last_vol_pct >= 0 && (pct != self.last_vol_pct || state.muted != self.last_muted);
        self.last_vol_pct = pct;
        self.last_muted = state.muted;
        (state, changed)
    }

    pub fn set_volume(&mut self, level: f32) {
        if self.endpoint.is_none() {
            self.reconnect();
        }
        if let Some(ep) = &self.endpoint {
            let c = level.clamp(0.0, 1.0);
            unsafe {
                let _ = ep.SetMasterVolumeLevelScalar(c, std::ptr::null());
                if c > 0.005 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_mute(&mut self) {
        if self.endpoint.is_none() {
            self.reconnect();
        }
        if let Some(ep) = &self.endpoint {
            unsafe {
                if let Ok(muted) = ep.GetMute() {
                    let _ = ep.SetMute(!muted.as_bool(), std::ptr::null());
                }
            }
        }
    }

    pub fn set_mic_volume(&mut self, level: f32) {
        if self.mic_endpoint.is_none() {
            self.reconnect();
        }
        if let Some(mic) = &self.mic_endpoint {
            let c = level.clamp(0.0, 1.0);
            unsafe {
                let _ = mic.SetMasterVolumeLevelScalar(c, std::ptr::null());
                if c > 0.005 {
                    let _ = mic.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_mic_mute(&mut self) {
        if self.mic_endpoint.is_none() {
            self.reconnect();
        }
        if let Some(mic) = &self.mic_endpoint {
            unsafe {
                if let Ok(muted) = mic.GetMute() {
                    let _ = mic.SetMute(!muted.as_bool(), std::ptr::null());
                }
            }
        }
    }

    pub fn list_devices(&mut self, is_input: bool) -> Vec<AudioDeviceInfo> {
        if self.enumerator.is_none() {
            self.reconnect();
        }
        let Some(en) = &self.enumerator else {
            return Vec::new();
        };
        let flow = if is_input { eCapture } else { eRender };
        unsafe {
            let def_id = en
                .GetDefaultAudioEndpoint(flow, eMultimedia)
                .or_else(|_| en.GetDefaultAudioEndpoint(flow, eConsole))
                .ok()
                .and_then(|d| read_device_id(&d))
                .unwrap_or_default();

            let Ok(coll) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
                return Vec::new();
            };
            let count = coll.GetCount().unwrap_or(0);
            let mut out = Vec::new();
            for i in 0..count {
                let Ok(dev) = coll.Item(i) else { continue };
                let Some(id) = read_device_id(&dev) else {
                    continue;
                };
                let name = read_device_name(&dev).unwrap_or_else(|| {
                    if is_input {
                        "Microphone".to_string()
                    } else {
                        "Speakers".to_string()
                    }
                });
                let is_default = id.eq_ignore_ascii_case(&def_id);
                out.push(AudioDeviceInfo {
                    id,
                    name,
                    is_default,
                    is_input,
                });
            }
            out.sort_by(|a, b| {
                b.is_default
                    .cmp(&a.is_default)
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
            });
            out
        }
    }

    pub fn set_default_device(&mut self, device_id: &str) -> bool {
        let ok = set_default_endpoint_com(device_id);
        self.reconnect();
        ok
    }

    /// Enumerates live per-application audio sessions (Spotify, Brave, Discord, System Sounds, etc.).
    pub fn list_app_sessions(&mut self) -> Vec<AppAudioSession> {
        if self.enumerator.is_none() {
            self.reconnect();
        }
        let Some(en) = &self.enumerator else {
            return Vec::new();
        };

        let mut sessions = Vec::new();
        let mut seen_ids = HashSet::new();
        let own_pid = std::process::id();

        unsafe {
            let Ok(def_dev) = en
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .or_else(|_| en.GetDefaultAudioEndpoint(eRender, eConsole))
            else {
                return sessions;
            };
            collect_device_sessions(&def_dev, own_pid, &mut seen_ids, &mut sessions);
        }

        sessions.sort_by(|a, b| {
            let a_sys = a.pid == 0;
            let b_sys = b.pid == 0;
            a_sys
                .cmp(&b_sys)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        sessions
    }
}

unsafe fn collect_device_sessions(
    device: &IMMDevice,
    own_pid: u32,
    seen_ids: &mut HashSet<String>,
    out: &mut Vec<AppAudioSession>,
) {
    let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
        return;
    };
    let Ok(senum) = mgr.GetSessionEnumerator() else {
        return;
    };
    let count = senum.GetCount().unwrap_or(0);
    for i in 0..count {
        let Ok(ctl) = senum.GetSession(i) else {
            continue;
        };
        let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let Ok(vol_ctl) = ctl.cast::<ISimpleAudioVolume>() else {
            continue;
        };
        let Ok(state) = ctl2.GetState() else {
            continue;
        };
        if state != AudioSessionStateActive && state != AudioSessionStateInactive {
            continue;
        }
        let is_sys = ctl2.IsSystemSoundsSession() == HRESULT(0);
        let pid = ctl2.GetProcessId().unwrap_or(0);
        if !is_sys && pid == own_pid {
            continue;
        }

        let (id, name, exe_path) = if is_sys {
            ("sys:sounds".to_string(), "System Sounds".to_string(), String::new())
        } else if pid > 0 {
            let exe = query_process_exe(pid).unwrap_or_default();
            let friendly = exe
                .rsplit(['\\', '/'])
                .next()
                .map(|s| s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s))
                .filter(|s| !s.is_empty())
                .map(prettify_app_name)
                .unwrap_or_else(|| format!("App ({pid})"));
            (format!("app:{}", friendly.to_ascii_lowercase()), friendly, exe)
        } else {
            continue;
        };

        if !seen_ids.insert(id.clone()) {
            continue;
        }

        let Ok(volume) = vol_ctl.GetMasterVolume() else {
            continue;
        };
        let muted = vol_ctl.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let icon = if !exe_path.is_empty() {
            extract_icon(&exe_path, 32)
        } else {
            None
        };

        out.push(AppAudioSession {
            id,
            pid: if is_sys { 0 } else { pid },
            name,
            exe_path,
            volume: volume.clamp(0.0, 1.0),
            muted,
            icon,
            handle: vol_ctl,
        });
    }
}

fn prettify_app_name(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    match lower.as_str() {
        "spotify" => "Spotify".to_string(),
        "brave" => "Brave".to_string(),
        "chrome" => "Chrome".to_string(),
        "msedge" => "Edge".to_string(),
        "discord" => "Discord".to_string(),
        "firefox" => "Firefox".to_string(),
        "code" => "VS Code".to_string(),
        "zeron" => "Zeron".to_string(),
        _ => {
            let mut chars = raw.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => "App".to_string(),
            }
        }
    }
}

unsafe fn read_device_id(dev: &IMMDevice) -> Option<String> {
    let pw = dev.GetId().ok()?;
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const c_void));
    s
}

unsafe fn read_device_name(dev: &IMMDevice) -> Option<String> {
    let store = dev.OpenPropertyStore(STGM_READ).ok()?;
    let pv = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
    let pw = PropVariantToStringAlloc(&pv).ok()?;
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const c_void));
    s
}

fn query_process_exe(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_FORMAT(0),
            windows::core::PWSTR(buf.as_mut_ptr()),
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

/// Switches the system default audio device (Output or Input) via Windows' undocumented
/// `IPolicyConfig::SetDefaultEndpoint` COM interface (same mechanism as OpenTaskbar & EarTrumpet).
fn set_default_endpoint_com(device_id: &str) -> bool {
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    unsafe {
        let mut raw_ptr: *mut c_void = std::ptr::null_mut();
        let hr = windows::Win32::System::Com::CoCreateInstance(
            &CLSID_POLICY_CONFIG,
            None,
            CLSCTX_ALL,
        );
        // Query IUnknown then QI for IID_IPOLICY_CONFIG so we can call vtable slot 13 cleanly.
        let Ok(unk): windows::core::Result<windows::core::IUnknown> = hr else {
            return false;
        };
        if unk.query(&IID_IPOLICY_CONFIG, &mut raw_ptr).is_err() || raw_ptr.is_null() {
            return false;
        }
        // Vtable layout of IPolicyConfig (inherits IUnknown: slots 0,1,2):
        // 3: GetMixFormat, 4: GetDeviceFormat, 5: ResetDeviceFormat, 6: SetDeviceFormat,
        // 7: GetProcessingPeriod, 8: SetProcessingPeriod, 9: GetShareMode, 10: SetShareMode,
        // 11: GetPropertyValue, 12: SetPropertyValue, 13: SetDefaultEndpoint
        let vtable = *(raw_ptr as *const *const usize);
        let set_default: extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT =
            std::mem::transmute(*vtable.add(13));
        let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtable.add(2));

        let wide: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
        let pcw = PCWSTR(wide.as_ptr());
        let r0 = set_default(raw_ptr, pcw, eConsole.0);
        let r1 = set_default(raw_ptr, pcw, eMultimedia.0);
        let r2 = set_default(raw_ptr, pcw, eCommunications.0);
        let _ = r2;
        release(raw_ptr);

        default_switch_succeeded(r0.is_ok(), r1.is_ok())
    }
}

fn default_switch_succeeded(console_ok: bool, multimedia_ok: bool) -> bool {
    console_ok && multimedia_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_device_switch_requires_console_and_multimedia_roles() {
        assert!(default_switch_succeeded(true, true));
        assert!(!default_switch_succeeded(true, false));
        assert!(!default_switch_succeeded(false, true));
        assert!(!default_switch_succeeded(false, false));
    }
}
