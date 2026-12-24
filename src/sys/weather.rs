use crate::ai::winhttp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherLocation {
    pub city: String,
    pub region: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl WeatherLocation {
    pub fn subtitle(&self) -> String {
        let region = self.region.trim();
        let country = self.country.trim();
        match (region.is_empty(), country.is_empty()) {
            (false, false) => {
                if region.eq_ignore_ascii_case(country) {
                    country.to_string()
                } else {
                    format!("{region}, {country}")
                }
            }
            (false, true) => region.to_string(),
            (true, false) => country.to_string(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WeatherSearchState {
    pub query: String,
    pub results: Vec<WeatherLocation>,
    pub loading: bool,
    pub error: Option<String>,
    pub version: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

impl WeatherKind {
    pub const UNIQUE_ICONS: [Self; 9] = [
        Self::ClearDay,
        Self::ClearNight,
        Self::PartlyCloudyDay,
        Self::PartlyCloudyNight,
        Self::Cloudy,
        Self::Fog,
        Self::Rain,
        Self::Snow,
        Self::Thunderstorm,
    ];

    pub fn icon_key(self) -> Self {
        match self {
            Self::Drizzle | Self::Showers => Self::Rain,
            other => other,
        }
    }

    /// Returns embedded 96x96 3D weather PNG bytes (sourced/derived from MIT-licensed
    /// Microsoft Fluent Emoji 3D assets; see `assets/weather_icons/LICENSE-MIT.txt`).
    pub fn icon_png_bytes(self) -> &'static [u8] {
        match self.icon_key() {
            Self::ClearDay => include_bytes!("../../assets/weather_icons/clear_day.png"),
            Self::ClearNight => include_bytes!("../../assets/weather_icons/clear_night.png"),
            Self::PartlyCloudyDay => {
                include_bytes!("../../assets/weather_icons/partly_cloudy_day.png")
            }
            Self::PartlyCloudyNight => {
                include_bytes!("../../assets/weather_icons/partly_cloudy_night.png")
            }
            Self::Cloudy => include_bytes!("../../assets/weather_icons/cloudy.png"),
            Self::Fog => include_bytes!("../../assets/weather_icons/fog.png"),
            Self::Drizzle | Self::Rain | Self::Showers => {
                include_bytes!("../../assets/weather_icons/rain.png")
            }
            Self::Snow => include_bytes!("../../assets/weather_icons/snow.png"),
            Self::Thunderstorm => include_bytes!("../../assets/weather_icons/thunderstorm.png"),
        }
    }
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
    pub precip_prob_pct: u8,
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
    #[serde(default)]
    pub uv_index: f32,
    #[serde(default)]
    pub sunrise_label: String,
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
    #[serde(default)]
    pub is_custom_location: bool,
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
            uv_index: 0.0,
            sunrise_label: String::new(),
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
            is_custom_location: false,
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
            crate::i18n::tr("island.weather.cached").to_string()
        } else if age >= 86400 {
            crate::i18n::tr_fmt(
                "island.weather.updated_d",
                &[("n", &(age / 86400).to_string())],
            )
        } else if age >= 3600 {
            crate::i18n::tr_fmt(
                "island.weather.updated_h",
                &[("n", &(age / 3600).to_string())],
            )
        } else {
            crate::i18n::tr_fmt(
                "island.weather.updated_m",
                &[("n", &(age / 60).max(1).to_string())],
            )
        };
        if offline {
            Some(crate::i18n::tr_fmt(
                "island.weather.age_offline",
                &[("age", &age_str)],
            ))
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
    custom_location: Arc<Mutex<Option<WeatherLocation>>>,
    location_gen: Arc<AtomicU64>,
    refresh_tx: mpsc::Sender<()>,
    version: Arc<AtomicU64>,
    search_state: Arc<Mutex<WeatherSearchState>>,
    search_gen: Arc<AtomicU64>,
    search_tx: mpsc::Sender<(u64, String)>,
}

impl WeatherService {
    #[allow(dead_code)]
    pub fn start_if(enabled: bool) -> Self {
        Self::start_if_with_location(enabled, None)
    }

    pub fn start_if_with_location(
        enabled: bool,
        initial_custom: Option<WeatherLocation>,
    ) -> Self {
        if enabled {
            Self::start_with_location(initial_custom)
        } else {
            let (refresh_tx, _rx) = mpsc::channel::<()>();
            let (search_tx, _srx) = mpsc::channel::<(u64, String)>();
            let initial = WeatherSnapshot {
                is_custom_location: initial_custom.is_some(),
                ..Default::default()
            };
            Self {
                state: Arc::new(Mutex::new(initial)),
                custom_location: Arc::new(Mutex::new(initial_custom)),
                location_gen: Arc::new(AtomicU64::new(0)),
                refresh_tx,
                version: Arc::new(AtomicU64::new(0)),
                search_state: Arc::new(Mutex::new(WeatherSearchState::default())),
                search_gen: Arc::new(AtomicU64::new(0)),
                search_tx,
            }
        }
    }

    #[allow(dead_code)]
    pub fn start() -> Self {
        Self::start_with_location(None)
    }

    pub fn start_with_location(initial_custom: Option<WeatherLocation>) -> Self {
        let mut initial = match (&initial_custom, load_weather_cache()) {
            (Some(loc), Some(cached))
                if cached.is_custom_location
                    && cached.city == loc.city
                    && cached.region == loc.region =>
            {
                cached
            }
            (Some(loc), _) => WeatherSnapshot {
                city: loc.city.clone(),
                region: loc.region.clone(),
                is_custom_location: true,
                ..Default::default()
            },
            (None, Some(cached)) if !cached.is_custom_location => cached,
            (None, _) => WeatherSnapshot::default(),
        };
        initial.loading = true;
        initial.error = None;
        initial.is_custom_location = initial_custom.is_some();

        let state = Arc::new(Mutex::new(initial));
        let custom_location = Arc::new(Mutex::new(initial_custom));
        let location_gen = Arc::new(AtomicU64::new(0));
        let version = Arc::new(AtomicU64::new(1));
        let (refresh_tx, refresh_rx) = mpsc::channel::<()>();

        let search_state = Arc::new(Mutex::new(WeatherSearchState::default()));
        let search_gen = Arc::new(AtomicU64::new(0));
        let (search_tx, search_rx) = mpsc::channel::<(u64, String)>();

        let bg_state = Arc::clone(&state);
        let bg_custom = Arc::clone(&custom_location);
        let bg_loc_gen = Arc::clone(&location_gen);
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
                    let gen_before = bg_loc_gen.load(Ordering::SeqCst);
                    let active_custom = bg_custom.lock().ok().and_then(|g| g.clone());

                    if let Ok(mut guard) = bg_state.lock() {
                        if bg_loc_gen.load(Ordering::SeqCst) != gen_before {
                            next_due = Instant::now();
                            continue;
                        }
                        guard.loading = true;
                        guard.is_custom_location = active_custom.is_some();
                        bg_ver.fetch_add(1, Ordering::Relaxed);
                    }

                    let fetch_result = fetch_live_weather(active_custom.as_ref());
                    let is_ok = fetch_result.is_ok();
                    if !apply_weather_fetch_result(
                        &bg_state,
                        &bg_loc_gen,
                        &bg_ver,
                        gen_before,
                        active_custom.is_some(),
                        fetch_result,
                        true,
                    ) {
                        // Custom location changed mid-flight; discard stale fetch and refetch immediately.
                        next_due = Instant::now();
                        continue;
                    }
                    if is_ok {
                        fail_streak = 0;
                        next_due = Instant::now() + Duration::from_secs(HEALTHY_REFRESH_SECS);
                    } else {
                        let delay = RETRY_SECS[fail_streak.min(RETRY_SECS.len() - 1)];
                        fail_streak = (fail_streak + 1).min(RETRY_SECS.len() - 1);
                        next_due = Instant::now() + Duration::from_secs(delay);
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

        // Dedicated debounced search dispatcher (latest-query-wins via atomic search_gen).
        let bg_search_state = Arc::clone(&search_state);
        let bg_search_gen = Arc::clone(&search_gen);
        thread::spawn(move || {
            const DEBOUNCE_MS: u64 = 120;
            while let Ok(mut pending) = search_rx.recv() {
                loop {
                    match search_rx.recv_timeout(Duration::from_millis(DEBOUNCE_MS)) {
                        Ok(newer) => pending = newer,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }

                let (req_gen, query) = pending;
                if bg_search_gen.load(Ordering::SeqCst) != req_gen {
                    continue;
                }

                let fetch_state = Arc::clone(&bg_search_state);
                let fetch_gen = Arc::clone(&bg_search_gen);
                thread::spawn(move || {
                    let result = fetch_geocoding_locations(&query);
                    if fetch_gen.load(Ordering::SeqCst) != req_gen {
                        return;
                    }
                    if let Ok(mut guard) = fetch_state.lock() {
                        if fetch_gen.load(Ordering::SeqCst) != req_gen {
                            return;
                        }
                        match result {
                            Ok(results) => {
                                guard.query = query;
                                guard.results = results;
                                guard.loading = false;
                                guard.error = None;
                            }
                            Err(err) => {
                                guard.query = query;
                                guard.results.clear();
                                guard.loading = false;
                                guard.error = Some(err);
                            }
                        }
                        guard.version = guard.version.wrapping_add(1);
                    }
                });
            }
        });

        Self {
            state,
            custom_location,
            location_gen,
            refresh_tx,
            version,
            search_state,
            search_gen,
            search_tx,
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

    pub fn set_custom_location(&self, loc: Option<WeatherLocation>) {
        let (is_custom, city, region) = match &loc {
            Some(l) => (true, l.city.clone(), l.region.clone()),
            None => (false, String::new(), String::new()),
        };
        // Bump generation before AND after updating custom_location so any in-flight or racing
        // worker fetch from the prior location is strictly discarded.
        self.location_gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.custom_location.lock() {
            *guard = loc;
        }
        self.location_gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.state.lock() {
            *guard = WeatherSnapshot {
                city,
                region,
                loading: true,
                error: None,
                has_data: false,
                is_custom_location: is_custom,
                ..Default::default()
            };
            self.version.fetch_add(1, Ordering::Relaxed);
        }
        let _ = self.refresh_tx.send(());
    }

    pub fn search_locations(&self, query: &str) {
        let trimmed = query.trim();
        let req_gen = self.search_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let query_owned = trimmed.to_string();
        let should_search = trimmed.chars().count() >= 2;

        if let Ok(mut guard) = self.search_state.lock() {
            guard.query = query_owned.clone();
            guard.results.clear();
            guard.loading = should_search;
            guard.error = None;
            guard.version = guard.version.wrapping_add(1);
        }

        if !should_search {
            return;
        }

        if self.search_tx.send((req_gen, query_owned)).is_err() {
            if let Ok(mut guard) = self.search_state.lock() {
                if self.search_gen.load(Ordering::SeqCst) == req_gen {
                    guard.loading = false;
                    guard.version = guard.version.wrapping_add(1);
                }
            }
        }
    }

    pub fn search_snapshot(&self) -> WeatherSearchState {
        self.search_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn clear_search(&self) {
        self.search_gen.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.search_state.lock() {
            guard.query.clear();
            guard.results.clear();
            guard.loading = false;
            guard.error = None;
            guard.version = guard.version.wrapping_add(1);
        }
    }
}

fn apply_weather_fetch_result(
    state: &Mutex<WeatherSnapshot>,
    location_gen: &AtomicU64,
    version: &AtomicU64,
    gen_before: u64,
    is_custom: bool,
    result: Result<WeatherSnapshot, String>,
    write_cache: bool,
) -> bool {
    if location_gen.load(Ordering::SeqCst) != gen_before {
        return false;
    }
    match result {
        Ok(mut snap) => {
            snap.is_custom_location = is_custom;
            if let Ok(mut guard) = state.lock() {
                if location_gen.load(Ordering::SeqCst) != gen_before {
                    return false;
                }
                *guard = snap.clone();
                version.fetch_add(1, Ordering::Relaxed);
            } else {
                return false;
            }
            if write_cache && location_gen.load(Ordering::SeqCst) == gen_before {
                save_weather_cache(&snap);
            }
            true
        }
        Err(err) => {
            if let Ok(mut guard) = state.lock() {
                if location_gen.load(Ordering::SeqCst) != gen_before {
                    return false;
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

fn fetch_live_weather(custom: Option<&WeatherLocation>) -> Result<WeatherSnapshot, String> {
    let (loc, is_custom) = match custom {
        Some(c) => (
            GeoLocation {
                city: c.city.clone(),
                region: c.region.clone(),
                lat: c.lat,
                lon: c.lon,
            },
            true,
        ),
        None => (fetch_location()?, false),
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day,uv_index&hourly=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,precipitation_probability_max&timezone=auto&forecast_days=7",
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
    let mut snap = parse_open_meteo_payload(&resp.body, &loc.city, &loc.region, now_unix)?;
    snap.is_custom_location = is_custom;
    Ok(snap)
}

pub fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn fetch_geocoding_locations(query: &str) -> Result<Vec<WeatherLocation>, String> {
    let encoded = percent_encode_query(query.trim());
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=5&language=en&format=json"
    );
    let resp = winhttp::request("GET", &url, &[], None)?;
    if resp.status < 200 || resp.status >= 300 {
        return Err(format!("Geocoding API HTTP {}", resp.status));
    }
    parse_geocoding_payload(&resp.body)
}

pub fn parse_geocoding_payload(body: &str) -> Result<Vec<WeatherLocation>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("geocoding json: {e}"))?;
    let Some(results_val) = v.get("results") else {
        return Ok(Vec::new());
    };
    if results_val.is_null() {
        return Ok(Vec::new());
    }
    let results = results_val
        .as_array()
        .ok_or("geocoding results is not an array")?;

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for entry in results {
        let Some(city) = entry
            .get("name")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(lat) = json_f64(entry.get("latitude")).filter(|x| x.is_finite()) else {
            continue;
        };
        let Some(lon) = json_f64(entry.get("longitude")).filter(|x| x.is_finite()) else {
            continue;
        };
        let region = entry
            .get("admin1")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                entry
                    .get("admin2")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("")
            .to_string();
        let country = entry
            .get("country")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                entry
                    .get("country_code")
                    .and_then(|x| x.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or("")
            .to_string();

        let key = (
            city.to_lowercase(),
            region.to_lowercase(),
            country.to_lowercase(),
        );
        if !seen.insert(key) {
            continue;
        }

        out.push(WeatherLocation {
            city: city.to_string(),
            region,
            country,
            lat,
            lon,
        });
        if out.len() >= 5 {
            break;
        }
    }

    Ok(out)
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
            crate::i18n::tr("island.weather.local").to_string()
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
            crate::i18n::tr("island.weather.local").to_string()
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
            crate::i18n::tr("weather.cond.clear"),
        ),
        1 | 2 => (
            if is_day {
                WeatherKind::PartlyCloudyDay
            } else {
                WeatherKind::PartlyCloudyNight
            },
            crate::i18n::tr("weather.cond.partly_cloudy"),
        ),
        3 => (WeatherKind::Cloudy, crate::i18n::tr("weather.cond.overcast")),
        45 | 48 => (WeatherKind::Fog, crate::i18n::tr("weather.cond.foggy")),
        51..=57 => (WeatherKind::Drizzle, crate::i18n::tr("weather.cond.drizzle")),
        61..=67 => (WeatherKind::Rain, crate::i18n::tr("weather.cond.rain")),
        71..=77 | 85 | 86 => (WeatherKind::Snow, crate::i18n::tr("weather.cond.snow")),
        80..=82 => (WeatherKind::Showers, crate::i18n::tr("weather.cond.showers")),
        95..=99 => (
            WeatherKind::Thunderstorm,
            crate::i18n::tr("weather.cond.thunderstorm"),
        ),
        _ => (WeatherKind::Cloudy, crate::i18n::tr("weather.cond.cloudy")),
    }
}

pub fn format_temp(temp_c: i32, use_fahrenheit: bool) -> String {
    if use_fahrenheit {
        format!("{}°", (f64::from(temp_c) * 1.8 + 32.0).round() as i64)
    } else {
        format!("{temp_c}°")
    }
}

pub fn uv_category(uv: f32) -> &'static str {
    match uv {
        ..3.0 => crate::i18n::tr("weather.uv.low"),
        ..6.0 => crate::i18n::tr("weather.uv.moderate"),
        ..8.0 => crate::i18n::tr("weather.uv.high"),
        ..11.0 => crate::i18n::tr("weather.uv.very_high"),
        _ => crate::i18n::tr("weather.uv.extreme"),
    }
}

fn sunrise_time(iso: &str) -> Option<String> {
    let (hour, minute) = iso.split_once('T')?.1.split_once(':')?;
    let (h, m) = (hour.parse::<u8>().ok()?, minute.parse::<u8>().ok()?);
    if h > 23 || m > 59 {
        return None;
    }
    let suffix = if h < 12 { "AM" } else { "PM" };
    Some(format!("{}:{m:02} {suffix}", (h + 11) % 12 + 1))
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
        0 => crate::i18n::tr("island.weather.day.sun"),
        1 => crate::i18n::tr("island.weather.day.mon"),
        2 => crate::i18n::tr("island.weather.day.tue"),
        3 => crate::i18n::tr("island.weather.day.wed"),
        4 => crate::i18n::tr("island.weather.day.thu"),
        5 => crate::i18n::tr("island.weather.day.fri"),
        6 => crate::i18n::tr("island.weather.day.sat"),
        _ => "---",
    }
}

/// Translates cached weather tokens (`Now`, `Today`, `Local`, short weekdays, and WMO conditions)
/// into the active locale at render time so live language switches update immediately without a refetch.
pub fn localize_weather_label(raw: &str) -> &str {
    match raw {
        "Now" | "现在" => crate::i18n::tr("island.weather.now"),
        "Today" | "今天" => crate::i18n::tr("island.weather.today"),
        "Local" | "本地" => crate::i18n::tr("island.weather.local"),
        "Sun" | "周日" => crate::i18n::tr("island.weather.day.sun"),
        "Mon" | "周一" => crate::i18n::tr("island.weather.day.mon"),
        "Tue" | "周二" => crate::i18n::tr("island.weather.day.tue"),
        "Wed" | "周三" => crate::i18n::tr("island.weather.day.wed"),
        "Thu" | "周四" => crate::i18n::tr("island.weather.day.thu"),
        "Fri" | "周五" => crate::i18n::tr("island.weather.day.fri"),
        "Sat" | "周六" => crate::i18n::tr("island.weather.day.sat"),
        "Clear" | "晴" => crate::i18n::tr("weather.cond.clear"),
        "Partly Cloudy" | "多云" => crate::i18n::tr("weather.cond.partly_cloudy"),
        "Overcast" | "阴" => crate::i18n::tr("weather.cond.overcast"),
        "Foggy" | "雾" => crate::i18n::tr("weather.cond.foggy"),
        "Drizzle" | "毛毛雨" => crate::i18n::tr("weather.cond.drizzle"),
        "Rain" | "雨" => crate::i18n::tr("weather.cond.rain"),
        "Snow" | "雪" => crate::i18n::tr("weather.cond.snow"),
        "Showers" | "阵雨" => crate::i18n::tr("weather.cond.showers"),
        "Thunderstorm" | "雷阵雨" => crate::i18n::tr("weather.cond.thunderstorm"),
        "Cloudy" => crate::i18n::tr("weather.cond.cloudy"),
        _ => raw,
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
            crate::i18n::tr("island.weather.today").to_string()
        } else {
            short_weekday_from_iso(&day.iso_date).to_string()
        }
    } else {
        localize_weather_label(&day.label).to_string()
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
    let uv_index = current["uv_index"].as_f64().unwrap_or_default().max(0.0) as f32;
    let sunrise_label = v["daily"]["sunrise"][0]
        .as_str()
        .and_then(sunrise_time)
        .unwrap_or_default();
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
                    crate::i18n::tr("island.weather.now").to_string()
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
            let count = times.len().min(mins.len()).min(maxs.len()).min(7);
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
                    crate::i18n::tr("island.weather.today").to_string()
                } else {
                    short_weekday_from_iso(date_str).to_string()
                };
                daily_out.push(DailyForecast {
                    precip_prob_pct: d["precipitation_probability_max"][idx]
                        .as_f64()
                        .unwrap_or_default()
                        .round()
                        .clamp(0.0, 100.0) as u8,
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
        uv_index,
        sunrise_label,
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
        is_custom_location: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uv_sunrise_and_daily_rain_chance() {
        let body = r#"{
            "current":{"temperature_2m":13,"uv_index":4.5},
            "daily":{"time":["2026-12-20","2026-12-21","2026-12-22"],
                "temperature_2m_min":[12,13,14],"temperature_2m_max":[14,15,16],
                "sunrise":["2026-12-20T06:42"],"precipitation_probability_max":[73,101,null]}
        }"#;
        let snap = parse_open_meteo_payload(body, "", "", 0).unwrap();
        assert_eq!(snap.uv_index, 4.5);
        assert_eq!(snap.sunrise_label, "6:42 AM");
        let chances: Vec<_> = snap.daily.iter().map(|d| d.precip_prob_pct).collect();
        assert_eq!(chances, [73, 100, 0]);
        assert_eq!(sunrise_time("2026-12-20T12:05").as_deref(), Some("12:05 PM"));
        assert_eq!(sunrise_time("2026-12-20T24:00"), None);
    }

    #[test]
    fn temperature_units_and_uv_bands() {
        assert_eq!(format_temp(13, false), "13°");
        assert_eq!(format_temp(13, true), "55°");
        assert_eq!(format_temp(-40, true), "-40°");
        assert_eq!(
            [2.9, 3.0, 6.0, 8.0, 11.0].map(uv_category),
            ["Low", "Moderate", "High", "Very High", "Extreme"]
        );
    }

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

        assert_eq!(snap.daily.len(), 7);
        assert_eq!(
            snap.daily[0],
            DailyForecast {
                precip_prob_pct: 0,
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
                precip_prob_pct: 0,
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
        assert_eq!(cached.uv_index, 0.0);
        assert!(cached.sunrise_label.is_empty());
        let mut day = serde_json::to_value(&snap.daily[0]).unwrap();
        day.as_object_mut().unwrap().remove("precip_prob_pct");
        let legacy_day = serde_json::from_value::<DailyForecast>(day).unwrap();
        assert_eq!(legacy_day.precip_prob_pct, 0);
        assert_eq!(cached.city, "Taipei");
    }

    #[test]
    fn midnight_rollover_filters_past_days_and_promotes_new_today() {
        let daily = vec![
            DailyForecast {
                precip_prob_pct: 0,
                iso_date: "2026-11-28".to_string(),
                label: "Today".to_string(),
                low_c: 14,
                high_c: 23,
                kind: WeatherKind::PartlyCloudyDay,
            },
            DailyForecast {
                precip_prob_pct: 0,
                iso_date: "2026-11-29".to_string(),
                label: "Sun".to_string(),
                low_c: 15,
                high_c: 25,
                kind: WeatherKind::ClearDay,
            },
            DailyForecast {
                precip_prob_pct: 0,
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
            precip_prob_pct: 0,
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

    #[test]
    fn weather_location_subtitle_formats_non_empty_parts_cleanly() {
        let full = WeatherLocation {
            city: "Calamba".into(),
            region: "Calabarzon".into(),
            country: "Philippines".into(),
            lat: 14.2117,
            lon: 121.1653,
        };
        assert_eq!(full.subtitle(), "Calabarzon, Philippines");

        let country_only = WeatherLocation {
            city: "Tokyo".into(),
            region: "".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        assert_eq!(country_only.subtitle(), "Japan");

        let region_only = WeatherLocation {
            city: "Austin".into(),
            region: "Texas".into(),
            country: "   ".into(),
            lat: 30.2672,
            lon: -97.7431,
        };
        assert_eq!(region_only.subtitle(), "Texas");

        let duplicate = WeatherLocation {
            city: "Singapore".into(),
            region: "Singapore".into(),
            country: "Singapore".into(),
            lat: 1.3521,
            lon: 103.8198,
        };
        assert_eq!(duplicate.subtitle(), "Singapore");

        let empty = WeatherLocation {
            city: "Local".into(),
            region: "".into(),
            country: "".into(),
            lat: 0.0,
            lon: 0.0,
        };
        assert_eq!(empty.subtitle(), "");
    }

    #[test]
    fn percent_encode_query_preserves_unreserved_and_encodes_spaces_and_utf8() {
        assert_eq!(percent_encode_query("Tokyo"), "Tokyo");
        assert_eq!(percent_encode_query("aZ09-_.~"), "aZ09-_.~");
        assert_eq!(percent_encode_query("New York"), "New%20York");
        assert_eq!(
            percent_encode_query("São Paulo, BR"),
            "S%C3%A3o%20Paulo%2C%20BR"
        );
        assert_eq!(percent_encode_query("a&b=c?d"), "a%26b%3Dc%3Fd");
    }

    #[test]
    fn parse_geocoding_payload_handles_valid_empty_dedup_and_limit_5() {
        // Missing results key (Open-Meteo "no match" response)
        assert_eq!(
            parse_geocoding_payload(r#"{"generationtime_ms": 0.31}"#)
                .expect("missing results should succeed"),
            Vec::<WeatherLocation>::new()
        );

        // Empty or null results
        assert_eq!(
            parse_geocoding_payload(r#"{"results": []}"#).expect("empty results"),
            Vec::<WeatherLocation>::new()
        );
        assert_eq!(
            parse_geocoding_payload(r#"{"results": null}"#).expect("null results"),
            Vec::<WeatherLocation>::new()
        );

        // Invalid JSON returns Err
        assert!(parse_geocoding_payload("not-json").is_err());

        // Valid results with duplicates, missing fields, admin2 fallback, and >5 items capped at 5
        let payload = r#"{
            "results": [
                {"name": "Manila", "latitude": 14.6042, "longitude": 120.9822, "admin1": "Metro Manila", "country": "Philippines"},
                {"name": "manila", "latitude": 14.6000, "longitude": 120.9800, "admin1": "Metro Manila", "country": "Philippines"},
                {"name": "", "latitude": 1.0, "longitude": 2.0, "country": "Ignored"},
                {"name": "NoCoords", "country": "Ignored"},
                {"name": "Tokyo", "latitude": 35.6762, "longitude": 139.6503, "country": "Japan"},
                {"name": "Paris", "latitude": 48.8566, "longitude": 2.3522, "admin1": "Île-de-France", "country": "France"},
                {"name": "Cebu City", "latitude": 10.3157, "longitude": 123.8854, "admin2": "Cebu", "country": "Philippines"},
                {"name": "London", "latitude": 51.5072, "longitude": -0.1276, "admin1": "England", "country_code": "GB"},
                {"name": "Berlin", "latitude": 52.52, "longitude": 13.405, "admin1": "Berlin", "country": "Germany"}
            ]
        }"#;

        let parsed = parse_geocoding_payload(payload).expect("valid payload should parse");
        assert_eq!(parsed.len(), 5, "results must be capped at 5 after dedup");
        assert_eq!(
            parsed[0],
            WeatherLocation {
                city: "Manila".into(),
                region: "Metro Manila".into(),
                country: "Philippines".into(),
                lat: 14.6042,
                lon: 120.9822,
            }
        );
        assert_eq!(parsed[1].city, "Tokyo");
        assert_eq!(parsed[1].subtitle(), "Japan");
        assert_eq!(parsed[2].city, "Paris");
        assert_eq!(parsed[2].subtitle(), "Île-de-France, France");
        assert_eq!(parsed[3].city, "Cebu City");
        assert_eq!(parsed[3].region, "Cebu");
        assert_eq!(parsed[4].city, "London");
        assert_eq!(parsed[4].country, "GB");
    }

    #[test]
    fn weather_service_short_query_and_clear_search_reset_state_synchronously() {
        let svc = WeatherService::start_if(false);
        assert!(!svc.snapshot().is_custom_location);

        // Short query (< 2 chars) immediately clears results and stays non-loading
        svc.search_locations(" a ");
        let st = svc.search_snapshot();
        assert_eq!(st.query, "a");
        assert!(st.results.is_empty());
        assert!(!st.loading);
        assert!(st.error.is_none());
        assert!(st.version >= 1);

        // Clearing search resets query & bumps version
        let v_before = st.version;
        svc.clear_search();
        let st2 = svc.search_snapshot();
        assert!(st2.query.is_empty());
        assert!(st2.results.is_empty());
        assert!(!st2.loading);
        assert!(st2.version > v_before);

        // set_custom_location sets loading + is_custom_location and clears error
        let tokyo = WeatherLocation {
            city: "Tokyo".into(),
            region: "Tokyo".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        svc.set_custom_location(Some(tokyo));
        let snap = svc.snapshot();
        assert!(snap.is_custom_location);
        assert!(snap.loading);
        assert!(snap.error.is_none());

        svc.set_custom_location(None);
        let snap2 = svc.snapshot();
        assert!(!snap2.is_custom_location);
        assert!(snap2.loading);
    }

    #[test]
    fn switching_location_resets_stale_forecast_and_discards_old_generation_fetches() {
        let svc = WeatherService::start_if(false);
        // Seed existing valid forecast for Manila
        {
            let mut guard = svc.state.lock().unwrap();
            guard.city = "Manila".into();
            guard.region = "Metro Manila".into();
            guard.temp_c = 32;
            guard.feels_like_c = 36;
            guard.has_data = true;
            guard.hourly.push(HourlyForecast {
                label: "2 PM".into(),
                temp_c: 32,
                kind: WeatherKind::ClearDay,
            });
            guard.daily.push(DailyForecast {
                precip_prob_pct: 0,
                iso_date: "2026-12-09".into(),
                label: "Today".into(),
                low_c: 26,
                high_c: 33,
                kind: WeatherKind::ClearDay,
            });
        }
        let gen_manila = svc.location_gen.load(Ordering::SeqCst);

        // Switch to Tokyo -> immediately wipes old Manila forecast and pre-fills Tokyo metadata
        let tokyo = WeatherLocation {
            city: "Tokyo".into(),
            region: "Kanto".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        svc.set_custom_location(Some(tokyo));
        let snap = svc.snapshot();
        assert!(!snap.has_data);
        assert!(snap.hourly.is_empty());
        assert!(snap.daily.is_empty());
        assert_eq!(snap.temp_c, 0);
        assert_eq!(snap.city, "Tokyo");
        assert_eq!(snap.region, "Kanto");
        assert!(snap.loading);
        assert!(snap.error.is_none());
        assert!(snap.is_custom_location);

        // A stale in-flight fetch (both Ok and Err) from Manila's generation MUST be ignored
        let stale_ok = WeatherSnapshot {
            city: "Manila".into(),
            temp_c: 33,
            has_data: true,
            ..Default::default()
        };
        assert!(!apply_weather_fetch_result(
            &svc.state,
            &svc.location_gen,
            &svc.version,
            gen_manila,
            false,
            Ok(stale_ok),
            false,
        ));
        assert!(!apply_weather_fetch_result(
            &svc.state,
            &svc.location_gen,
            &svc.version,
            gen_manila,
            false,
            Err("stale network timeout".into()),
            false,
        ));
        let after_stale = svc.snapshot();
        assert!(!after_stale.has_data);
        assert_eq!(after_stale.city, "Tokyo");
        assert!(after_stale.loading);
        assert!(after_stale.error.is_none());

        // If Tokyo's own fetch fails, error is recorded WITHOUT resurrecting Manila's forecast
        let gen_tokyo = svc.location_gen.load(Ordering::SeqCst);
        assert!(apply_weather_fetch_result(
            &svc.state,
            &svc.location_gen,
            &svc.version,
            gen_tokyo,
            true,
            Err("offline".into()),
            false,
        ));
        let after_fail = svc.snapshot();
        assert!(!after_fail.has_data);
        assert_eq!(after_fail.city, "Tokyo");
        assert!(!after_fail.loading);
        assert_eq!(after_fail.error.as_deref(), Some("offline"));
    }

    #[test]
    fn search_locations_immediately_clears_previous_results_on_query_change() {
        let svc = WeatherService::start_if(false);
        let tokyo = WeatherLocation {
            city: "Tokyo".into(),
            region: "Tokyo".into(),
            country: "Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        };
        {
            let mut guard = svc.search_state.lock().unwrap();
            guard.query = "To".into();
            guard.results = vec![tokyo];
            guard.loading = false;
            guard.version = 3;
        }

        // Changing query immediately wipes prior results and bumps version
        svc.search_locations("Tok");
        let st = svc.search_snapshot();
        assert_eq!(st.query, "Tok");
        assert!(st.results.is_empty());
        assert!(st.version > 3);
    }
}
