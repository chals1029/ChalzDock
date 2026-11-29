use crate::ai::winhttp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherKind {
    ClearDay,
    ClearNight,
    PartlyCloudyDay,
    PartlyCloudyNight,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Showers,
    Snow,
    Thunderstorm,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyForecast {
    pub label: String,
    pub temp_c: i32,
    pub kind: WeatherKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyForecast {
    #[serde(default)]
    pub iso_date: String, // "YYYY-MM-DD"
    pub label: String,    // "Today", "Sun", "Mon", ...
    pub low_c: i32,
    pub high_c: i32,
    pub kind: WeatherKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub city: String,
    pub region: String,
    pub temp_c: i32,
    pub feels_like_c: i32,
    pub high_c: i32,
    pub low_c: i32,
    pub humidity_pct: u8,
    pub wind_kmh: u16,
    pub condition: String,
    pub kind: WeatherKind,
    pub is_day: bool,
    #[serde(default)]
    pub utc_offset_secs: i32,
    #[serde(default)]
    pub current_hour_iso: String,
    pub hourly: Vec<HourlyForecast>,
    #[serde(default)]
    pub daily: Vec<DailyForecast>,
    pub updated_unix: u64,
    pub has_data: bool,
    pub loading: bool,
    pub error: Option<String>,
}

impl Default for WeatherSnapshot {
    fn default() -> Self {
        Self {
            city: String::new(),
            region: String::new(),
            temp_c: 0,
            feels_like_c: 0,
            high_c: 0,
            low_c: 0,
            humidity_pct: 0,
            wind_kmh: 0,
            condition: String::new(),
            kind: WeatherKind::ClearDay,
            is_day: true,
            utc_offset_secs: 0,
            current_hour_iso: String::new(),
            hourly: Vec::new(),
            daily: Vec::new(),
            updated_unix: 0,
            has_data: false,
            loading: false,
            error: None,
        }
    }
}

impl WeatherSnapshot {
    pub fn age_secs(&self, now_unix: u64) -> u64 {
        if !self.has_data || self.updated_unix == 0 {
            return u64::MAX;
        }
        now_unix.saturating_sub(self.updated_unix)
    }

    pub fn is_hourly_stale(&self, now_unix: u64) -> bool {
        self.age_secs(now_unix) >= 3600
    }

    pub fn freshness_label(&self, now_unix: u64) -> Option<String> {
        if !self.has_data {
            return None;
        }
        let age = self.age_secs(now_unix);
        let offline = self.error.is_some();
        if age <= 3600 && !offline {
            return None;
        }
        let age_str = if age == u64::MAX {
            "Cached".to_string()
        } else if age >= 86400 {
            format!("Updated {}d ago", age / 86400)
        } else if age >= 3600 {
            format!("Updated {}h ago", age / 3600)
        } else {
            format!("Updated {}m ago", (age / 60).max(1))
        };
        if offline {
            Some(format!("{age_str} · Offline"))
        } else {
            Some(age_str)
        }
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct WeatherService {
    state: Arc<Mutex<WeatherSnapshot>>,
    refresh_tx: mpsc::Sender<()>,
    version: Arc<AtomicU64>,
}

impl WeatherService {
    pub fn start_if(enabled: bool) -> Self {
        if enabled {
            Self::start()
        } else {
            let (refresh_tx, _rx) = mpsc::channel::<()>();
            Self {
                state: Arc::new(Mutex::new(WeatherSnapshot::default())),
                refresh_tx,
                version: Arc::new(AtomicU64::new(0)),
            }
        }
    }

    pub fn start() -> Self {
        let mut initial = load_weather_cache().unwrap_or_default();
        initial.loading = true;
        initial.error = None;

        let state = Arc::new(Mutex::new(initial));
        let version = Arc::new(AtomicU64::new(1));
        let (refresh_tx, refresh_rx) = mpsc::channel::<()>();

        let bg_state = Arc::clone(&state);
        let bg_ver = Arc::clone(&version);

        thread::spawn(move || {
            const RETRY_SECS: [u64; 4] = [5, 15, 30, 60];
            const HEALTHY_REFRESH_SECS: u64 = 20 * 60;

            let mut fail_streak: usize = 0;
            let mut next_due = Instant::now();

            loop {
                while refresh_rx.try_recv().is_ok() {
                    next_due = Instant::now();
                }

                if Instant::now() >= next_due {
                    if let Ok(mut guard) = bg_state.lock() {
                        guard.loading = true;
                        bg_ver.fetch_add(1, Ordering::Relaxed);
                    }

                    match fetch_live_weather() {
                        Ok(snap) => {
                            save_weather_cache(&snap);
                            if let Ok(mut guard) = bg_state.lock() {
                                *guard = snap;
                                bg_ver.fetch_add(1, Ordering::Relaxed);
                            }
                            fail_streak = 0;
                            next_due = Instant::now() + Duration::from_secs(HEALTHY_REFRESH_SECS);
                        }
                        Err(err) => {
                            if let Ok(mut guard) = bg_state.lock() {
                                guard.loading = false;
                                guard.error = Some(err);
                                bg_ver.fetch_add(1, Ordering::Relaxed);
                            }
                            let delay = RETRY_SECS[fail_streak.min(RETRY_SECS.len() - 1)];
                            fail_streak = (fail_streak + 1).min(RETRY_SECS.len() - 1);
                            next_due = Instant::now() + Duration::from_secs(delay);
                        }
                    }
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
            refresh_tx,
            version,
        }
    }

    pub fn snapshot(&self) -> WeatherSnapshot {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| WeatherSnapshot {
                loading: true,
                ..Default::default()
            })
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    pub fn request_refresh(&self) {
        let _ = self.refresh_tx.send(());
    }
}

fn weather_cache_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ChalzDock").join("weather_cache.json")
}

fn load_weather_cache() -> Option<WeatherSnapshot> {
    let raw = fs::read_to_string(weather_cache_path()).ok()?;
    let snap = serde_json::from_str::<WeatherSnapshot>(&raw).ok()?;
    if snap.has_data {
        Some(snap)
    } else {
        None
    }
}

fn save_weather_cache(snap: &WeatherSnapshot) {
    if !snap.has_data {
        return;
    }
    let path = weather_cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(snap) {
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

struct GeoLocation {
    city: String,
    region: String,
    lat: f64,
    lon: f64,
}

fn fetch_live_weather() -> Result<WeatherSnapshot, String> {
    let loc = fetch_location()?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day&hourly=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=6",
        loc.lat, loc.lon
    );
    let resp = winhttp::request("GET", &url, &[], None)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("Weather API HTTP {}", resp.status));
    }
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    parse_open_meteo_payload(&resp.body, &loc.city, &loc.region, now_unix)
}

fn fetch_location() -> Result<GeoLocation, String> {
    if let Ok(resp) = winhttp::request("GET", "https://ipwho.is/", &[], None) {
        if resp.status >= 200 && resp.status < 300 {
            if let Ok(loc) = parse_ipwhois(&resp.body) {
                return Ok(loc);
            }
        }
    }

    let resp = winhttp::request("GET", "https://get.geojs.io/v1/ip/geo.json", &[], None)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("Location API HTTP {}", resp.status));
    }
    parse_geojs(&resp.body)
}

fn parse_ipwhois(body: &str) -> Result<GeoLocation, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("ipwho.is json: {e}"))?;
    if v.get("success").and_then(|s| s.as_bool()) != Some(true) {
        return Err("ipwho.is lookup unsuccessful".into());
    }
    let lat = json_f64(v.get("latitude")).ok_or("ipwho.is missing latitude")?;
    let lon = json_f64(v.get("longitude")).ok_or("ipwho.is missing longitude")?;
    let region = v
        .get("region")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let city_raw = v.get("city").and_then(|s| s.as_str()).unwrap_or("");
    let city = if city_raw.is_empty() {
        if region.is_empty() {
            "Local".to_string()
        } else {
            region.clone()
        }
    } else {
        city_raw.to_string()
    };
    Ok(GeoLocation {
        city,
        region,
        lat,
        lon,
    })
}

fn parse_geojs(body: &str) -> Result<GeoLocation, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("geojs json: {e}"))?;
    let lat = json_f64(v.get("latitude")).ok_or("geojs missing latitude")?;
    let lon = json_f64(v.get("longitude")).ok_or("geojs missing longitude")?;
    let region = v
        .get("region")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let city_raw = v.get("city").and_then(|s| s.as_str()).unwrap_or("");
    let city = if city_raw.is_empty() {
        if region.is_empty() {
            "Local".to_string()
        } else {
            region.clone()
        }
    } else {
        city_raw.to_string()
    };
    Ok(GeoLocation {
        city,
        region,
        lat,
        lon,
    })
}

fn json_f64(val: Option<&Value>) -> Option<f64> {
    let v = val?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

pub fn map_wmo_code(code: u16, is_day: bool) -> (WeatherKind, &'static str) {
    match code {
        0 => (
            if is_day {
                WeatherKind::ClearDay
            } else {
                WeatherKind::ClearNight
            },
            "Clear",
        ),
        1 | 2 => (
            if is_day {
                WeatherKind::PartlyCloudyDay
            } else {
                WeatherKind::PartlyCloudyNight
            },
            "Partly Cloudy",
        ),
        3 => (WeatherKind::Cloudy, "Overcast"),
        45 | 48 => (WeatherKind::Fog, "Foggy"),
        51..=57 => (WeatherKind::Drizzle, "Drizzle"),
        61..=67 => (WeatherKind::Rain, "Rain"),
        71..=77 | 85 | 86 => (WeatherKind::Snow, "Snow"),
        80..=82 => (WeatherKind::Showers, "Showers"),
        95..=99 => (WeatherKind::Thunderstorm, "Thunderstorm"),
        _ => (WeatherKind::Cloudy, "Cloudy"),
    }
}

pub fn format_short_hour(iso_time: &str) -> String {
    let hour_part = iso_time
        .split('T')
        .nth(1)
        .and_then(|t| t.get(..2))
        .and_then(|h| h.parse::<u8>().ok());
    match hour_part {
        Some(0) => "12 AM".to_string(),
        Some(h @ 1..=11) => format!("{h} AM"),
        Some(12) => "12 PM".to_string(),
        Some(h @ 13..=23) => format!("{} PM", h - 12),
        _ => iso_time.to_string(),
    }
}

pub fn short_weekday_from_iso(iso_date: &str) -> &'static str {
    let date_part = iso_date.split('T').next().unwrap_or(iso_date);
    let mut parts = date_part.split('-');
    let (Some(y), Some(m), Some(d)) = (
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<i32>().ok()),
    ) else {
        return "---";
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return "---";
    }
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let dow = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d).rem_euclid(7);
    match dow {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        6 => "Sat",
        _ => "---",
    }
}

pub fn forecast_today_iso(now_unix: u64, utc_offset_secs: i32) -> String {
    let days = (now_unix as i64 + utc_offset_secs as i64).div_euclid(86_400);
    // Howard Hinnant's civil_from_days algorithm (days since 1970-01-01)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

pub fn display_daily_label(day: &DailyForecast, today_iso: &str) -> String {
    if !day.iso_date.is_empty() {
        if day.iso_date == today_iso {
            "Today".to_string()
        } else {
            short_weekday_from_iso(&day.iso_date).to_string()
        }
    } else {
        day.label.clone()
    }
}

pub fn visible_daily_forecasts<'a>(
    daily: &'a [DailyForecast],
    today_iso: &str,
    max_days: usize,
) -> Vec<(&'a DailyForecast, String)> {
    daily
        .iter()
        .filter(|d| d.iso_date.is_empty() || d.iso_date.as_str() >= today_iso)
        .take(max_days)
        .map(|d| (d, display_daily_label(d, today_iso)))
        .collect()
}

pub fn parse_open_meteo_payload(
    body: &str,
    city: &str,
    region: &str,
    updated_unix: u64,
) -> Result<WeatherSnapshot, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("open-meteo json: {e}"))?;
    let current = v.get("current").ok_or("open-meteo missing current")?;

    let temp_c = current
        .get("temperature_2m")
        .and_then(|x| x.as_f64())
        .ok_or("missing temperature_2m")?
        .round() as i32;
    let feels_like_c = current
        .get("apparent_temperature")
        .and_then(|x| x.as_f64())
        .map(|x| x.round() as i32)
        .unwrap_or(temp_c);
    let humidity_pct = current
        .get("relative_humidity_2m")
        .and_then(|x| x.as_f64())
        .map(|x| x.round().clamp(0.0, 100.0) as u8)
        .unwrap_or(0);
    let wind_kmh = current
        .get("wind_speed_10m")
        .and_then(|x| x.as_f64())
        .map(|x| x.round().clamp(0.0, u16::MAX as f64) as u16)
        .unwrap_or(0);
    let wmo = current
        .get("weather_code")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u16;
    let is_day = current
        .get("is_day")
        .and_then(|x| x.as_i64())
        .map(|x| x != 0)
        .unwrap_or(true);
    let utc_offset_secs = v
        .get("utc_offset_seconds")
        .and_then(|x| x.as_i64())
        .unwrap_or(0)
        .clamp(i32::MIN as i64, i32::MAX as i64) as i32;

    let (kind, condition_label) = map_wmo_code(wmo, is_day);

    let daily = v.get("daily");
    let high_c = daily
        .and_then(|d| d.get("temperature_2m_max"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_f64())
        .map(|x| x.round() as i32)
        .unwrap_or(temp_c);
    let low_c = daily
        .and_then(|d| d.get("temperature_2m_min"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_f64())
        .map(|x| x.round() as i32)
        .unwrap_or(temp_c);

    let current_hour_iso = current
        .get("time")
        .and_then(|x| x.as_str())
        .and_then(|s| s.get(..13))
        .unwrap_or("")
        .to_string();

    let mut hourly_out = Vec::new();
    if let Some(hourly) = v.get("hourly") {
        let times = hourly.get("time").and_then(|x| x.as_array());
        let temps = hourly.get("temperature_2m").and_then(|x| x.as_array());
        let codes = hourly.get("weather_code").and_then(|x| x.as_array());
        let days = hourly.get("is_day").and_then(|x| x.as_array());

        if let (Some(times), Some(temps)) = (times, temps) {
            let start_idx = if !current_hour_iso.is_empty() {
                times
                    .iter()
                    .position(|t| {
                        t.as_str()
                            .map(|s| s.starts_with(current_hour_iso.as_str()))
                            .unwrap_or(false)
                    })
                    .unwrap_or(0)
            } else {
                0
            };

            let count = times.len().min(temps.len());
            for (offset, idx) in (start_idx..count).take(5).enumerate() {
                let time_str = times[idx].as_str().unwrap_or("");
                let h_temp = temps[idx]
                    .as_f64()
                    .map(|x| x.round() as i32)
                    .unwrap_or(temp_c);
                let h_code = codes
                    .and_then(|c| c.get(idx))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(wmo as u64) as u16;
                let h_is_day = days
                    .and_then(|d| d.get(idx))
                    .and_then(|x| x.as_i64())
                    .map(|x| x != 0)
                    .unwrap_or(is_day);

                let (h_kind, _) = map_wmo_code(h_code, h_is_day);
                let label = if offset == 0 {
                    "Now".to_string()
                } else {
                    format_short_hour(time_str)
                };

                hourly_out.push(HourlyForecast {
                    label,
                    temp_c: h_temp,
                    kind: h_kind,
                });
            }
        }
    }

    let mut daily_out = Vec::new();
    if let Some(d) = daily {
        let times = d.get("time").and_then(|x| x.as_array());
        let mins = d.get("temperature_2m_min").and_then(|x| x.as_array());
        let maxs = d.get("temperature_2m_max").and_then(|x| x.as_array());
        let codes = d.get("weather_code").and_then(|x| x.as_array());

        if let (Some(times), Some(mins), Some(maxs)) = (times, mins, maxs) {
            let count = times.len().min(mins.len()).min(maxs.len()).min(6);
            for idx in 0..count {
                let date_str = times[idx].as_str().unwrap_or("");
                let d_low = mins[idx]
                    .as_f64()
                    .map(|x| x.round() as i32)
                    .unwrap_or(temp_c);
                let d_high = maxs[idx]
                    .as_f64()
                    .map(|x| x.round() as i32)
                    .unwrap_or(temp_c);
                let d_code = codes
                    .and_then(|c| c.get(idx))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(wmo as u64) as u16;
                let (d_kind, _) = map_wmo_code(d_code, true);
                let iso_date = date_str.split('T').next().unwrap_or(date_str).to_string();
                let label = if idx == 0 {
                    "Today".to_string()
                } else {
                    short_weekday_from_iso(date_str).to_string()
                };
                daily_out.push(DailyForecast {
                    iso_date,
                    label,
                    low_c: d_low,
                    high_c: d_high,
                    kind: d_kind,
                });
            }
        }
    }

    Ok(WeatherSnapshot {
        city: city.to_string(),
        region: region.to_string(),
        temp_c,
        feels_like_c,
        high_c,
        low_c,
        humidity_pct,
        wind_kmh,
        condition: condition_label.to_string(),
        kind,
        is_day,
        utc_offset_secs,
        current_hour_iso,
        hourly: hourly_out,
        daily: daily_out,
        updated_unix,
        has_data: true,
        loading: false,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_wmo_codes_for_day_and_night() {
        assert_eq!(map_wmo_code(0, true), (WeatherKind::ClearDay, "Clear"));
        assert_eq!(map_wmo_code(0, false), (WeatherKind::ClearNight, "Clear"));
        assert_eq!(
            map_wmo_code(1, true),
            (WeatherKind::PartlyCloudyDay, "Partly Cloudy")
        );
        assert_eq!(
            map_wmo_code(2, false),
            (WeatherKind::PartlyCloudyNight, "Partly Cloudy")
        );
        assert_eq!(map_wmo_code(3, true), (WeatherKind::Cloudy, "Overcast"));
        assert_eq!(map_wmo_code(45, false), (WeatherKind::Fog, "Foggy"));
        assert_eq!(map_wmo_code(53, true), (WeatherKind::Drizzle, "Drizzle"));
        assert_eq!(map_wmo_code(63, true), (WeatherKind::Rain, "Rain"));
        assert_eq!(map_wmo_code(73, true), (WeatherKind::Snow, "Snow"));
        assert_eq!(map_wmo_code(81, true), (WeatherKind::Showers, "Showers"));
        assert_eq!(
            map_wmo_code(95, false),
            (WeatherKind::Thunderstorm, "Thunderstorm")
        );
    }

    #[test]
    fn formats_short_hour_labels() {
        assert_eq!(format_short_hour("2026-11-28T00:00"), "12 AM");
        assert_eq!(format_short_hour("2026-11-28T01:00"), "1 AM");
        assert_eq!(format_short_hour("2026-11-28T11:00"), "11 AM");
        assert_eq!(format_short_hour("2026-11-28T12:00"), "12 PM");
        assert_eq!(format_short_hour("2026-11-28T15:00"), "3 PM");
        assert_eq!(format_short_hour("2026-11-28T23:00"), "11 PM");
    }

    #[test]
    fn parses_open_meteo_payload_into_current_and_5_hourly_slots() {
        let payload = r#"{
            "current": {
                "time": "2026-11-28T22:15",
                "temperature_2m": 18.6,
                "apparent_temperature": 17.2,
                "relative_humidity_2m": 74,
                "weather_code": 2,
                "wind_speed_10m": 12.4,
                "is_day": 0
            },
            "daily": {
                "temperature_2m_max": [23.4, 24.0],
                "temperature_2m_min": [14.1, 15.0]
            },
            "hourly": {
                "time": [
                    "2026-11-28T21:00",
                    "2026-11-28T22:00",
                    "2026-11-28T23:00",
                    "2026-11-29T00:00",
                    "2026-11-29T01:00",
                    "2026-11-29T02:00",
                    "2026-11-29T03:00"
                ],
                "temperature_2m": [19.0, 18.6, 17.9, 17.1, 16.4, 15.8, 15.2],
                "weather_code": [1, 2, 0, 0, 45, 61, 3],
                "is_day": [0, 0, 0, 0, 0, 0, 0]
            }
        }"#;

        let snap = parse_open_meteo_payload(payload, "Taipei", "Taipei City", 1795876500)
            .expect("payload should parse");

        assert_eq!(snap.city, "Taipei");
        assert_eq!(snap.region, "Taipei City");
        assert_eq!(snap.temp_c, 19);
        assert_eq!(snap.feels_like_c, 17);
        assert_eq!(snap.high_c, 23);
        assert_eq!(snap.low_c, 14);
        assert_eq!(snap.humidity_pct, 74);
        assert_eq!(snap.wind_kmh, 12);
        assert_eq!(snap.condition, "Partly Cloudy");
        assert_eq!(snap.kind, WeatherKind::PartlyCloudyNight);
        assert!(!snap.is_day);
        assert_eq!(snap.current_hour_iso, "2026-11-28T22");
        assert!(snap.has_data);
        assert!(!snap.loading);
        assert!(snap.error.is_none());
        assert_eq!(snap.updated_unix, 1795876500);

        assert_eq!(snap.hourly.len(), 5);
        assert_eq!(snap.hourly[0].label, "Now");
        assert_eq!(snap.hourly[0].temp_c, 19);
        assert_eq!(snap.hourly[0].kind, WeatherKind::PartlyCloudyNight);

        assert_eq!(snap.hourly[1].label, "11 PM");
        assert_eq!(snap.hourly[1].temp_c, 18);
        assert_eq!(snap.hourly[1].kind, WeatherKind::ClearNight);

        assert_eq!(snap.hourly[2].label, "12 AM");
        assert_eq!(snap.hourly[2].temp_c, 17);
        assert_eq!(snap.hourly[2].kind, WeatherKind::ClearNight);

        assert_eq!(snap.hourly[3].label, "1 AM");
        assert_eq!(snap.hourly[3].temp_c, 16);
        assert_eq!(snap.hourly[3].kind, WeatherKind::Fog);

        assert_eq!(snap.hourly[4].label, "2 AM");
        assert_eq!(snap.hourly[4].temp_c, 16);
        assert_eq!(snap.hourly[4].kind, WeatherKind::Rain);
    }

    #[test]
    fn computes_cache_age_hourly_staleness_and_freshness_labels() {
        let base = 1_800_000_000u64;
        let mut snap = WeatherSnapshot {
            has_data: true,
            updated_unix: base,
            ..Default::default()
        };

        // Fresh online cache (30 min old)
        assert_eq!(snap.age_secs(base + 1800), 1800);
        assert!(!snap.is_hourly_stale(base + 1800));
        assert_eq!(snap.freshness_label(base + 1800), None);

        // 59 min old: still within 1 hour
        assert!(!snap.is_hourly_stale(base + 3540));

        // 60+ min old: hourly "Now" is stale
        assert!(snap.is_hourly_stale(base + 3600));
        assert!(snap.is_hourly_stale(base + 4500));
        assert_eq!(
            snap.freshness_label(base + 4500).as_deref(),
            Some("Updated 1h ago")
        );

        // 2 hours old: hourly is stale
        assert!(snap.is_hourly_stale(base + 7200));
        assert_eq!(
            snap.freshness_label(base + 7200).as_deref(),
            Some("Updated 2h ago")
        );

        // Offline error with 2h old cache
        snap.error = Some("network down".into());
        assert_eq!(
            snap.freshness_label(base + 7200).as_deref(),
            Some("Updated 2h ago · Offline")
        );

        // Offline error with 10m old cache still surfaces offline state
        assert_eq!(
            snap.freshness_label(base + 600).as_deref(),
            Some("Updated 10m ago · Offline")
        );

        // Multi-day cache
        assert_eq!(
            snap.freshness_label(base + 2 * 86400).as_deref(),
            Some("Updated 2d ago · Offline")
        );
    }

    #[test]
    fn computes_short_weekday_from_iso_dates() {
        assert_eq!(short_weekday_from_iso("2026-11-28"), "Sat");
        assert_eq!(short_weekday_from_iso("2026-11-29"), "Sun");
        assert_eq!(short_weekday_from_iso("2026-11-30"), "Mon");
        assert_eq!(short_weekday_from_iso("2026-12-01"), "Tue");
        assert_eq!(short_weekday_from_iso("2026-12-02"), "Wed");
        assert_eq!(short_weekday_from_iso("2026-12-03"), "Thu");
        assert_eq!(short_weekday_from_iso("2026-12-04"), "Fri");
        assert_eq!(short_weekday_from_iso("2026-01-01T12:00"), "Thu");
        assert_eq!(short_weekday_from_iso("bad-date"), "---");
    }

    #[test]
    fn parses_open_meteo_payload_daily_forecast_and_backward_compat_cache() {
        let payload = r#"{
            "current": {
                "time": "2026-11-28T22:15",
                "temperature_2m": 18.6,
                "weather_code": 2,
                "is_day": 0
            },
            "daily": {
                "time": [
                    "2026-11-28",
                    "2026-11-29",
                    "2026-11-30",
                    "2026-12-01",
                    "2026-12-02",
                    "2026-12-03",
                    "2026-12-04"
                ],
                "weather_code": [2, 0, 61, 3, 95, 45, 71],
                "temperature_2m_max": [23.4, 24.6, 20.1, 19.8, 21.0, 22.2, 18.0],
                "temperature_2m_min": [14.1, 15.2, 13.8, 12.4, 14.9, 15.5, 11.0]
            },
            "hourly": {
                "time": ["2026-11-28T22:00"],
                "temperature_2m": [18.6],
                "weather_code": [2],
                "is_day": [0]
            }
        }"#;

        let snap = parse_open_meteo_payload(payload, "Taipei", "Taipei City", 1795876500)
            .expect("payload should parse");

        assert_eq!(snap.daily.len(), 6);
        assert_eq!(
            snap.daily[0],
            DailyForecast {
                iso_date: "2026-11-28".to_string(),
                label: "Today".to_string(),
                low_c: 14,
                high_c: 23,
                kind: WeatherKind::PartlyCloudyDay,
            }
        );
        assert_eq!(
            snap.daily[1],
            DailyForecast {
                iso_date: "2026-11-29".to_string(),
                label: "Sun".to_string(),
                low_c: 15,
                high_c: 25,
                kind: WeatherKind::ClearDay,
            }
        );
        assert_eq!(snap.daily[2].label, "Mon");
        assert_eq!(snap.daily[2].kind, WeatherKind::Rain);
        assert_eq!(snap.daily[3].label, "Tue");
        assert_eq!(snap.daily[3].kind, WeatherKind::Cloudy);
        assert_eq!(snap.daily[4].label, "Wed");
        assert_eq!(snap.daily[4].kind, WeatherKind::Thunderstorm);
        assert_eq!(snap.daily[5].label, "Thu");
        assert_eq!(snap.daily[5].kind, WeatherKind::Fog);

        let old_cache_json = r#"{
            "city": "Taipei",
            "region": "Taipei City",
            "temp_c": 19,
            "feels_like_c": 18,
            "high_c": 23,
            "low_c": 14,
            "humidity_pct": 70,
            "wind_kmh": 10,
            "condition": "Clear",
            "kind": "ClearDay",
            "is_day": true,
            "hourly": [],
            "updated_unix": 1795876500,
            "has_data": true,
            "loading": false,
            "error": null
        }"#;
        let cached: WeatherSnapshot =
            serde_json::from_str(old_cache_json).expect("old cache without daily should deserialize");
        assert!(cached.daily.is_empty());
        assert_eq!(cached.city, "Taipei");
    }

    #[test]
    fn midnight_rollover_filters_past_days_and_promotes_new_today() {
        let daily = vec![
            DailyForecast {
                iso_date: "2026-11-28".to_string(),
                label: "Today".to_string(),
                low_c: 14,
                high_c: 23,
                kind: WeatherKind::PartlyCloudyDay,
            },
            DailyForecast {
                iso_date: "2026-11-29".to_string(),
                label: "Sun".to_string(),
                low_c: 15,
                high_c: 25,
                kind: WeatherKind::ClearDay,
            },
            DailyForecast {
                iso_date: "2026-11-30".to_string(),
                label: "Mon".to_string(),
                low_c: 13,
                high_c: 20,
                kind: WeatherKind::Rain,
            },
        ];

        // After midnight on 2026-11-29, yesterday (11-28) is skipped and 11-29 becomes "Today"
        let visible = visible_daily_forecasts(&daily, "2026-11-29", 5);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].0.iso_date, "2026-11-29");
        assert_eq!(visible[0].1, "Today");
        assert_eq!(visible[1].0.iso_date, "2026-11-30");
        assert_eq!(visible[1].1, "Mon");

        // Legacy cached entries without iso_date fall back to stored label
        let legacy = DailyForecast {
            iso_date: String::new(),
            label: "Today".to_string(),
            low_c: 14,
            high_c: 23,
            kind: WeatherKind::ClearDay,
        };
        assert_eq!(display_daily_label(&legacy, "2026-11-29"), "Today");
    }

    #[test]
    fn forecast_today_iso_handles_positive_and_negative_utc_offsets_across_midnight() {
        // 2026-11-28T22:00:00Z = 1795903200
        let utc_22 = 1_795_903_200u64;
        assert_eq!(forecast_today_iso(utc_22, 0), "2026-11-28");
        // UTC+8 (Taipei): already 06:00 on 2026-11-29
        assert_eq!(forecast_today_iso(utc_22, 8 * 3600), "2026-11-29");
        // UTC-5 (New York): still 17:00 on 2026-11-28
        assert_eq!(forecast_today_iso(utc_22, -5 * 3600), "2026-11-28");

        // 2026-11-29T02:00:00Z = 1795917600
        let utc_02 = 1_795_917_600u64;
        assert_eq!(forecast_today_iso(utc_02, 0), "2026-11-29");
        // UTC-5 (New York): still 21:00 on 2026-11-28
        assert_eq!(forecast_today_iso(utc_02, -5 * 3600), "2026-11-28");
        // Leap day check: 2024-02-29T12:00:00Z = 1709208000
        assert_eq!(forecast_today_iso(1_709_208_000, 0), "2024-02-29");
    }
}
