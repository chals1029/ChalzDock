use std::collections::{HashMap, VecDeque};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

const HISTORY_CAP: usize = 45;

#[derive(Debug, Clone)]
pub struct ProcessMemoryRow {
    pub name: String,
    pub mem_mb: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub cpu_pct: u32,
    pub ram_pct: u32,
    pub gpu_pct: u32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub uptime_text: String,
    pub clock_text: String,
    pub cpu_history: Vec<u32>,
    pub gpu_history: Vec<u32>,
}

pub struct StatsMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    pdh_query: isize,
    pdh_gpu: isize,
    pdh_primed: bool,
    last_gpu_pct: u32,
    cpu_hist: VecDeque<u32>,
    gpu_hist: VecDeque<u32>,
}

impl StatsMonitor {
    pub fn new() -> Self {
        let mut s = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            pdh_query: 0,
            pdh_gpu: 0,
            pdh_primed: false,
            last_gpu_pct: 0,
            cpu_hist: VecDeque::with_capacity(HISTORY_CAP),
            gpu_hist: VecDeque::with_capacity(HISTORY_CAP),
        };
        let (i, k, u) = read_cpu_times();
        s.prev_idle = i;
        s.prev_kernel = k;
        s.prev_user = u;
        s.init_pdh_gpu();
        s
    }

    fn init_pdh_gpu(&mut self) {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(None, 0, &mut query) == 0 {
                let mut counter: isize = 0;
                if PdhAddEnglishCounterW(
                    query,
                    w!(r"\GPU Engine(*engtype_3D)\Utilization Percentage"),
                    0,
                    &mut counter,
                ) == 0
                {
                    let _ = PdhCollectQueryData(query);
                    self.pdh_query = query;
                    self.pdh_gpu = counter;
                } else {
                    let _ = PdhCloseQuery(query);
                }
            }
        }
    }

    pub fn sample(&mut self, poll_gpu: bool) -> SystemSnapshot {
        let (idle, kernel, user) = read_cpu_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_total = kernel
            .saturating_sub(self.prev_kernel)
            .saturating_add(user.saturating_sub(self.prev_user));
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;
        let cpu_pct = if d_total > 0 {
            (((d_total.saturating_sub(d_idle)) as f64 / d_total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u32
        } else {
            0
        };

        let (ram_pct, ram_used_gb, ram_total_gb) = unsafe {
            let mut mem = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut mem).is_ok() {
                let total = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let used =
                    mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys) as f64 / (1024.0 * 1024.0 * 1024.0);
                (mem.dwMemoryLoad, used as f32, total as f32)
            } else {
                (0, 0.0, 0.0)
            }
        };

        let gpu_pct = if poll_gpu {
            let v = self.sample_gpu();
            self.last_gpu_pct = v;
            v
        } else {
            self.last_gpu_pct
        };
        push_hist(&mut self.cpu_hist, cpu_pct);
        push_hist(&mut self.gpu_hist, gpu_pct);

        SystemSnapshot {
            cpu_pct,
            ram_pct,
            gpu_pct,
            ram_used_gb,
            ram_total_gb,
            uptime_text: format_uptime(),
            clock_text: format_local_clock(),
            cpu_history: self.cpu_hist.iter().copied().collect(),
            gpu_history: self.gpu_hist.iter().copied().collect(),
        }
    }

    fn sample_gpu(&mut self) -> u32 {
        if self.pdh_query == 0 || self.pdh_gpu == 0 {
            return 0;
        }
        unsafe {
            if PdhCollectQueryData(self.pdh_query) != 0 {
                return 0;
            }
            if !self.pdh_primed {
                self.pdh_primed = true;
                return 0;
            }
            let mut val = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(self.pdh_gpu, PDH_FMT_DOUBLE, None, &mut val) == 0 {
                val.Anonymous.doubleValue.round().clamp(0.0, 100.0) as u32
            } else {
                0
            }
        }
    }
}

impl Drop for StatsMonitor {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
        }
    }
}

fn push_hist(buf: &mut VecDeque<u32>, v: u32) {
    if buf.len() >= HISTORY_CAP {
        buf.pop_front();
    }
    buf.push_back(v);
}

/// Samples the top N memory-consuming applications (grouped by executable name, like Task Manager).
/// Called ONLY while the System Monitor popup is open so idle overhead stays 0%.
pub fn sample_top_processes(limit: usize) -> Vec<ProcessMemoryRow> {
    let mut totals: HashMap<String, u64> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID > 4 {
                    if let Ok(h) =
                        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID)
                    {
                        let mut pmc = PROCESS_MEMORY_COUNTERS {
                            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            ..Default::default()
                        };
                        if K32GetProcessMemoryInfo(
                            h,
                            &mut pmc,
                            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        )
                        .as_bool()
                        {
                            let end = entry
                                .szExeFile
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(entry.szExeFile.len());
                            let raw = String::from_utf16_lossy(&entry.szExeFile[..end]);
                            let clean = raw
                                .strip_suffix(".exe")
                                .or_else(|| raw.strip_suffix(".EXE"))
                                .unwrap_or(&raw)
                                .to_string();
                            if !clean.is_empty() && !clean.eq_ignore_ascii_case("Memory Compression")
                            {
                                *totals.entry(clean).or_insert(0) += pmc.WorkingSetSize as u64;
                            }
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

    let mut rows: Vec<ProcessMemoryRow> = totals
        .into_iter()
        .map(|(name, bytes)| ProcessMemoryRow {
            name,
            mem_mb: bytes / (1024 * 1024),
        })
        .filter(|r| r.mem_mb > 0)
        .collect();

    rows.sort_by(|a, b| b.mem_mb.cmp(&a.mem_mb));
    rows.truncate(limit);
    rows
}

fn read_cpu_times() -> (u64, u64, u64) {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user))
        } else {
            (0, 0, 0)
        }
    }
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn format_uptime() -> String {
    let secs = unsafe { GetTickCount64() } / 1000;
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("Up {}d {}h {}m", days, hours, mins)
    } else if hours > 0 {
        format!("Up {}h {}m", hours, mins)
    } else {
        format!("Up {}m", mins)
    }
}

pub fn format_local_clock() -> String {
    let st = unsafe { GetLocalTime() };
    let ampm = if st.wHour >= 12 { "PM" } else { "AM" };
    let h12 = match st.wHour % 12 {
        0 => 12,
        h => h,
    };
    format!("{:02}:{:02} {}", h12, st.wMinute, ampm)
}
