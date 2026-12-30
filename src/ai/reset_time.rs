//! Quota deadlines are stored as absolute Unix seconds and only turned into local text when drawn,
//! so sleep, a cache reload or a timezone change can never restart or shift a countdown.
use crate::i18n::{tr, tr_fmt};
use crate::sys::calendar;
use windows::Win32::{
    Foundation::SYSTEMTIME,
    System::Time::{SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION},
};

const DAY_SECS: i64 = 86_400;
/// Days between the FILETIME epoch used by `calendar` (1601) and the Unix epoch (1970).
const UNIX_EPOCH_DAY: i64 = 134_774;
/// 9999-12-31T23:59:59Z, the last instant a four-digit year can describe.
const MAX_UNIX: i64 = 253_402_300_799;
/// Longer than any quota window; larger relative values are malformed.
const MAX_RELATIVE_SECS: f64 = 366.0 * DAY_SECS as f64;

pub(crate) const WEEKDAY_KEYS: [&str; 7] = [
    "island.weather.day.sun",
    "island.weather.day.mon",
    "island.weather.day.tue",
    "island.weather.day.wed",
    "island.weather.day.thu",
    "island.weather.day.fri",
    "island.weather.day.sat",
];
pub(crate) const MONTH_KEYS: [&str; 12] = [
    "island.pulse.month.jan",
    "island.pulse.month.feb",
    "island.pulse.month.mar",
    "island.pulse.month.apr",
    "island.pulse.month.may",
    "island.pulse.month.jun",
    "island.pulse.month.jul",
    "island.pulse.month.aug",
    "island.pulse.month.sep",
    "island.pulse.month.oct",
    "island.pulse.month.nov",
    "island.pulse.month.dec",
];

pub fn now_unix() -> i64 {
    crate::ai::oauth::now_ms().div_euclid(1000)
}

/// Unix seconds for a complete RFC 3339 timestamp. A fraction is dropped, so the instant keeps its
/// own minute and day. Timestamps without an offset are rejected: they name no instant.
pub fn parse_rfc3339(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if !s.is_ascii()
        || b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<u16> {
        let digits = &s[from..to];
        digits
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    };

    let mut suffix = &s[19..];
    if let Some(rest) = suffix.strip_prefix('.') {
        suffix = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if suffix.len() == rest.len() {
            return None;
        }
    }
    let offset_secs = match suffix.as_bytes() {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let at = s.len() - 5;
            let (hours, mins) = (num(at, at + 2)?, num(at + 3, at + 5)?);
            if hours > 23 || mins > 59 {
                return None;
            }
            let secs = i64::from(hours) * 3600 + i64::from(mins) * 60;
            if *sign == b'-' {
                -secs
            } else {
                secs
            }
        }
        _ => return None,
    };

    let (year, hour, minute, second) = (num(0, 4)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // RFC 3339 allows :60 for a leap second.
    if year < 1970 || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let day = calendar::day(&SYSTEMTIME {
        wYear: year,
        wMonth: num(5, 7)?,
        wDay: num(8, 10)?,
        ..Default::default()
    })?;
    let unix = (i64::from(day) - UNIX_EPOCH_DAY) * DAY_SECS
        + i64::from(hour) * 3600
        + i64::from(minute) * 60
        + i64::from(second)
        - offset_secs;
    (0..=MAX_UNIX).contains(&unix).then_some(unix)
}

/// Anchors a relative "resets after N seconds" value to the moment the response was observed.
pub fn deadline_after(observed_at: i64, secs: f64) -> Option<i64> {
    if !(0.0..=MAX_RELATIVE_SECS).contains(&secs) {
        return None;
    }
    observed_at.checked_add(secs.ceil() as i64)
}

/// Wall-clock time in `zone`, or in the current Windows zone when `None`, using the daylight
/// saving rules in force at that instant.
fn local_time(unix: i64, zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> Option<SYSTEMTIME> {
    if !(0..=MAX_UNIX).contains(&unix) {
        return None;
    }
    let mut utc = calendar::date((unix / DAY_SECS + UNIX_EPOCH_DAY) as i32);
    let secs = unix % DAY_SECS;
    utc.wHour = (secs / 3600) as u16;
    utc.wMinute = (secs % 3600 / 60) as u16;
    utc.wSecond = (secs % 60) as u16;
    let mut local = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(zone.map(std::ptr::from_ref), &utc, &mut local) }
        .ok()?;
    Some(local)
}

fn clock(st: &SYSTEMTIME) -> String {
    let suffix = if st.wHour >= 12 { "PM" } else { "AM" };
    let hour = match st.wHour % 12 {
        0 => 12,
        h => h,
    };
    format!("{hour}:{:02} {suffix}", st.wMinute)
}

/// Local day and time, relative to `now` for today and tomorrow. Never rounds: 11:59:40 PM belongs
/// to that minute and that day.
pub fn format_local_moment(
    unix: i64,
    now: i64,
    zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>,
) -> Option<String> {
    let st = local_time(unix, zone)?;
    let time = clock(&st);
    let days = calendar::day(&st)? - calendar::day(&local_time(now, zone)?)?;
    Some(match days {
        0 => tr_fmt("island.ai.at_today", &[("time", &time)]),
        1 => tr_fmt("island.ai.at_tomorrow", &[("time", &time)]),
        _ => tr_fmt(
            "island.ai.at_date",
            &[
                ("weekday", tr(WEEKDAY_KEYS[usize::from(st.wDayOfWeek % 7)])),
                ("month", tr(MONTH_KEYS[usize::from(st.wMonth.clamp(1, 12) - 1)])),
                ("day", &st.wDay.to_string()),
                ("time", &time),
            ],
        ),
    })
}

pub fn format_local_clock(
    unix: i64,
    zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>,
) -> Option<String> {
    local_time(unix, zone).map(|st| clock(&st))
}

/// Compact countdown for a positive number of remaining seconds.
pub fn format_remaining(secs: i64) -> String {
    let (d, h, m) = (
        (secs / DAY_SECS).to_string(),
        (secs % DAY_SECS / 3600).to_string(),
        (secs % 3600 / 60).to_string(),
    );
    if secs >= DAY_SECS {
        tr_fmt("island.ai.left_days", &[("d", &d), ("h", &h)])
    } else if secs >= 3600 {
        tr_fmt("island.ai.left_hours", &[("h", &h), ("m", &m)])
    } else if secs >= 60 {
        tr_fmt("island.ai.left_mins", &[("m", &m)])
    } else {
        tr("island.ai.left_under_min").to_string()
    }
}

/// US Eastern rules spelled out, so DST tests do not depend on the machine's own zone.
#[cfg(test)]
pub fn us_eastern() -> DYNAMIC_TIME_ZONE_INFORMATION {
    let nth_sunday = |month, week| SYSTEMTIME {
        wMonth: month,
        wDayOfWeek: 0,
        wDay: week,
        wHour: 2,
        ..Default::default()
    };
    // Windows looks up each year's rules by this key and rejects a zone without one.
    let mut key = [0u16; 128];
    for (slot, c) in key.iter_mut().zip("Eastern Standard Time".encode_utf16()) {
        *slot = c;
    }
    DYNAMIC_TIME_ZONE_INFORMATION {
        TimeZoneKeyName: key,
        Bias: 300,
        StandardDate: nth_sunday(11, 1),
        DaylightDate: nth_sunday(3, 2),
        DaylightBias: -60,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-28T12:00:00Z
    const NOW: i64 = 1_798_459_200;

    #[test]
    fn rfc3339_offsets_and_fractions_name_the_same_instant() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        for same in [
            "2026-12-28T12:00:00Z",
            "2026-12-28t12:00:00z",
            "2026-12-28T12:00:00.000+00:00",
            "2026-12-28T20:00:00+08:00",
            "2026-12-28T17:30:00+05:30",
            "2026-12-28T04:00:00-08:00",
            "2026-12-29T02:00:00+14:00",
            "2026-12-28T12:00:00.951234+00:00",
        ] {
            assert_eq!(parse_rfc3339(same), Some(NOW), "{same}");
        }
        // Offsets that cross a year and a leap day.
        assert_eq!(
            parse_rfc3339("2026-12-31T20:00:00-05:00"),
            parse_rfc3339("2027-01-01T01:00:00Z")
        );
        assert_eq!(
            parse_rfc3339("2028-03-01T01:00:00+02:00"),
            parse_rfc3339("2028-02-29T23:00:00Z")
        );
        assert_eq!(
            parse_rfc3339("2026-12-31T23:59:60Z"),
            parse_rfc3339("2027-01-01T00:00:00Z")
        );
    }

    #[test]
    fn malformed_or_offsetless_timestamps_are_rejected() {
        for bad in [
            "",
            "soon",
            "2026-12-28",
            "2026-12-28 12:00",
            "2026-12-28T12:00:00",
            "2026-12-28T12:00:00.Z",
            "2026-12-28T12:00:00+0800",
            "2026-12-28T12:00:00+24:00",
            "2026-12-28T12:00:00+08:60",
            "2026-12-28T12:00:00Zjunk",
            "2026-02-30T12:00:00Z",
            "2026-13-01T12:00:00Z",
            "2026-12-28T25:00:00Z",
            "2026-12-28T12:61:00Z",
            "2026-+1-28T12:00:00Z",
            "1969-12-31T23:59:59Z",
            "2026-12-28T12:00:0\u{e9}Z",
        ] {
            assert_eq!(parse_rfc3339(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn relative_deadlines_use_checked_arithmetic() {
        assert_eq!(deadline_after(NOW, 3600.0), Some(NOW + 3600));
        assert_eq!(deadline_after(NOW, 0.2), Some(NOW + 1));
        assert_eq!(deadline_after(NOW, 0.0), Some(NOW));
        for bad in [-1.0, f64::NAN, f64::INFINITY, 1e300] {
            assert_eq!(deadline_after(NOW, bad), None);
        }
        assert_eq!(deadline_after(i64::MAX, 60.0), None);
    }

    #[test]
    fn local_moments_follow_dst_at_the_target_instant() {
        let zone = us_eastern();
        let at = |s: &str| parse_rfc3339(s).unwrap();
        // Standard time now, daylight time at the deadline: 16:00Z is 12:00 EDT, not 11:00.
        let now = at("2026-03-06T17:00:00Z");
        assert_eq!(
            format_local_moment(at("2026-03-10T16:00:00Z"), now, Some(&zone)).unwrap(),
            "Tue, Mar 10, 12:00 PM"
        );
        assert_eq!(
            format_local_moment(at("2026-03-06T20:00:00Z"), now, Some(&zone)).unwrap(),
            "Today, 3:00 PM"
        );
        // The last second before each change keeps its own minute.
        let clock = |s: &str| format_local_clock(at(s), Some(&zone)).unwrap();
        assert_eq!(clock("2026-03-08T06:59:59Z"), "1:59 AM");
        assert_eq!(clock("2026-03-08T07:00:00Z"), "3:00 AM");
        assert_eq!(clock("2026-11-01T05:59:59Z"), "1:59 AM");
        assert_eq!(clock("2026-11-01T06:00:00Z"), "1:00 AM");
        let moment = |s: &str| format_local_moment(at(s), at(s), Some(&zone)).unwrap();
        assert_eq!(moment("2026-03-08T06:59:59Z"), "Today, 1:59 AM");
        assert_eq!(moment("2026-11-01T05:59:59Z"), "Today, 1:59 AM");
        // Both sides of the repeated hour when daylight time ends.
        assert_eq!(format_local_clock(at("2026-11-01T05:30:00Z"), Some(&zone)).unwrap(), "1:30 AM");
        assert_eq!(format_local_clock(at("2026-11-01T06:30:00Z"), Some(&zone)).unwrap(), "1:30 AM");
    }

    #[test]
    fn local_moments_roll_over_the_local_day_not_the_utc_day() {
        let zone = us_eastern();
        let at = |s: &str| parse_rfc3339(s).unwrap();
        // 23:30 local on Dec 31; the UTC date has already changed.
        let now = at("2027-01-01T04:30:00Z");
        let moment = |s: &str| format_local_moment(at(s), now, Some(&zone)).unwrap();
        assert_eq!(moment("2027-01-01T04:45:00Z"), "Today, 11:45 PM");
        assert_eq!(moment("2027-01-01T05:00:00Z"), "Tomorrow, 12:00 AM");
        assert_eq!(moment("2027-01-01T04:59:40Z"), "Today, 11:59 PM");
        assert_eq!(moment("2027-01-01T04:59:59.999Z"), "Today, 11:59 PM");
        // The same instant once it has passed, seen from the next day's first seconds.
        let just_after = at("2027-01-01T05:00:05Z");
        assert_eq!(
            format_local_moment(at("2027-01-01T04:59:40Z"), just_after, Some(&zone)).unwrap(),
            "Thu, Dec 31, 11:59 PM"
        );
        assert_eq!(moment("2027-01-07T17:00:00Z"), "Thu, Jan 7, 12:00 PM");
        assert_eq!(moment("2026-12-30T17:00:00Z"), "Wed, Dec 30, 12:00 PM");
    }

    #[test]
    fn out_of_range_instants_have_no_local_text() {
        for bad in [i64::MIN, -1, MAX_UNIX + 1, i64::MAX] {
            assert_eq!(format_local_moment(bad, NOW, None), None);
            assert_eq!(format_local_clock(bad, None), None);
        }
    }

    #[test]
    fn countdown_text_covers_every_unit_boundary() {
        for (secs, text) in [
            (1, "<1m"),
            (59, "<1m"),
            (60, "1m"),
            (3_599, "59m"),
            (3_600, "1h 0m"),
            (15_120, "4h 12m"),
            (86_399, "23h 59m"),
            (86_400, "1d 0h"),
            (590_400, "6d 20h"),
        ] {
            assert_eq!(format_remaining(secs), text);
        }
    }
}
