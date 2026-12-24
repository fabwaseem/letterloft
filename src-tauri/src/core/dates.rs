// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Calendar arithmetic without a time zone database.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Civil {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 is Sunday.
    pub weekday: u32,
}

pub const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The date and time of a moment, seen from a zone some minutes from UTC.
pub fn civil(secs: i64, zone: i16) -> Civil {
    let s = secs + i64::from(zone) * 60;
    let days = s.div_euclid(86_400);
    let rest = s.rem_euclid(86_400) as u32;
    // Days since 1 March of the year 0, in 400-year eras.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    Civil {
        year: (yoe + era * 400) as i32 + i32::from(month <= 2),
        month,
        day: (doy - (153 * mp + 2) / 5 + 1) as u32,
        hour: rest / 3600,
        minute: rest / 60 % 60,
        second: rest % 60,
        weekday: (days + 4).rem_euclid(7) as u32,
    }
}

/// Seconds since 1970 of midnight UTC on a day.
pub fn midnight(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    (era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468) * 86_400
}

fn offset(zone: Option<i16>) -> String {
    match zone {
        None | Some(0) => "UTC".into(),
        Some(z) => format!("UTC{}{:02}:{:02}", if z < 0 { '-' } else { '+' }, z.abs() / 60, z.abs() % 60),
    }
}

/// Such as `Friday 12 March 2004, 09:15 (UTC+01:00)`.
pub fn long(secs: i64, zone: Option<i16>) -> String {
    let c = civil(secs, zone.unwrap_or(0));
    format!(
        "{} {} {} {}, {:02}:{:02} ({})",
        DAYS[c.weekday as usize % 7],
        c.day,
        MONTHS[c.month as usize - 1],
        c.year,
        c.hour,
        c.minute,
        offset(zone)
    )
}

/// Such as `2004-03-12T09:15:00+01:00`.
pub fn iso(secs: i64, zone: Option<i16>) -> String {
    let z = zone.unwrap_or(0);
    let c = civil(secs, z);
    let end =
        if z == 0 { "Z".into() } else { format!("{}{:02}:{:02}", if z < 0 { '-' } else { '+' }, z.abs() / 60, z.abs() % 60) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{end}", c.year, c.month, c.day, c.hour, c.minute, c.second)
}

/// The form mail headers use.
pub fn rfc822(secs: i64, zone: Option<i16>) -> String {
    let z = zone.unwrap_or(0);
    let c = civil(secs, z);
    format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} {}{:02}{:02}",
        &DAYS[c.weekday as usize % 7][..3],
        c.day,
        &MONTHS[c.month as usize - 1][..3],
        c.year,
        c.hour,
        c.minute,
        c.second,
        if z < 0 { '-' } else { '+' },
        z.abs() / 60,
        z.abs() % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip() {
        for d in (-200_000..200_000).step_by(37) {
            let c = civil(d * 86_400 + 3_661, 0);
            assert_eq!(midnight(c.year, c.month, c.day), d * 86_400);
            assert_eq!((c.hour, c.minute, c.second), (1, 1, 1));
        }
        assert_eq!(long(1_079_079_300, Some(60)), "Friday 12 March 2004, 09:15 (UTC+01:00)");
        assert_eq!(rfc822(1_079_079_300, Some(-330)), "Fri, 12 Mar 2004 02:45:00 -0530");
        assert_eq!(iso(0, None), "1970-01-01T00:00:00Z");
    }
}
