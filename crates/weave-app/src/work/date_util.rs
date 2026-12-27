//! 纯 Rust 离线公历日期与 UTC 时间戳换算工具（零外部依赖）。

use crate::project::ProjectError;

pub(crate) const MS_PER_SECOND: u64 = 1_000;
pub(crate) const MS_PER_MINUTE: u64 = 60 * MS_PER_SECOND;
pub(crate) const MS_PER_DAY: u64 = 86_400 * MS_PER_SECOND;

/// 校验并返回 `(year, month, day)`，严格要求 `YYYY-MM-DD` 格式。
pub(crate) fn parse_ymd(input: &str) -> Result<(i32, u32, u32), ProjectError> {
    let bytes = input.as_bytes();
    if bytes.len() != 10
        || bytes.iter().enumerate().any(|(i, b)| {
            if i == 4 || i == 7 {
                *b != b'-'
            } else {
                !b.is_ascii_digit()
            }
        })
    {
        return Err(ProjectError::InvalidMetadata);
    }
    let year: i32 = input[0..4]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let month: u32 = input[5..7]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let day: u32 = input[8..10]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    validate_ymd(year, month, day)?;
    Ok((year, month, day))
}

/// 校验并解析紧凑格式 `YYYYMMDD`。
pub(crate) fn parse_ymd_compact(input: &str) -> Result<(i32, u32, u32), ProjectError> {
    if input.len() != 8 || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ProjectError::InvalidMetadata);
    }
    let year: i32 = input[0..4]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let month: u32 = input[4..6]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    let day: u32 = input[6..8]
        .parse()
        .map_err(|_| ProjectError::InvalidMetadata)?;
    validate_ymd(year, month, day)?;
    Ok((year, month, day))
}

pub(crate) fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub(crate) fn validate_ymd(year: i32, month: u32, day: u32) -> Result<(), ProjectError> {
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(ProjectError::InvalidMetadata);
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok(())
}

/// Howard Hinnant 公历转 Unix 纪元天数算法（1970-01-01 为 0）。
pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

/// Unix 纪元天数转公历 `(year, month, day)`。
pub(crate) fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = mp + if mp < 10 { 3 } else { -9 }; // [1, 12]
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

pub(crate) fn parse_iso_date_days(input: &str) -> Result<i64, ProjectError> {
    let (y, m, d) = parse_ymd(input)?;
    Ok(days_from_civil(y, m, d))
}

pub(crate) fn ymd_to_epoch_ms(year: i32, month: u32, day: u32) -> Result<u64, ProjectError> {
    validate_ymd(year, month, day)?;
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return Err(ProjectError::InvalidMetadata);
    }
    Ok((days as u64) * MS_PER_DAY)
}

pub(crate) fn ymd_hms_to_epoch_ms(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Result<u64, ProjectError> {
    validate_ymd(year, month, day)?;
    if hour > 23 || minute > 59 || second > 59 {
        return Err(ProjectError::InvalidMetadata);
    }
    let base = ymd_to_epoch_ms(year, month, day)?;
    let time_ms =
        (u64::from(hour) * 3600 + u64::from(minute) * 60 + u64::from(second)) * MS_PER_SECOND;
    Ok(base + time_ms)
}

pub(crate) fn epoch_ms_to_ymd_hms(ms: u64) -> (i32, u32, u32, u32, u32, u32) {
    let total_secs = ms / MS_PER_SECOND;
    let days = (total_secs / 86_400) as i64;
    let rem = (total_secs % 86_400) as u32;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    let (y, m, d) = civil_from_days(days);
    (y, m, d, hour, minute, second)
}

pub(crate) fn format_ymd(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn format_ics_date(ms: u64) -> String {
    let (y, m, d, _, _, _) = epoch_ms_to_ymd_hms(ms);
    format!("{y:04}{m:02}{d:02}")
}

pub(crate) fn format_ics_datetime_utc(ms: u64) -> String {
    let (y, m, d, h, min, s) = epoch_ms_to_ymd_hms(ms);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{s:02}Z")
}

/// 给给定时间戳加上 `months` 个公历月（月末自动截断到目标月最大天数，保留原日内时分秒毫秒）。
pub(crate) fn add_months_utc(base_ms: u64, months: u32) -> u64 {
    let sub_day_ms = base_ms % MS_PER_DAY;
    let (y, m, d, _, _, _) = epoch_ms_to_ymd_hms(base_ms);
    let total_months = (y as i64) * 12 + i64::from(m - 1) + i64::from(months);
    let target_y = (total_months / 12) as i32;
    let target_m = (total_months % 12) as u32 + 1;
    let max_d = days_in_month(target_y, target_m);
    let clamped_d = d.min(max_d);
    let days = days_from_civil(target_y, target_m, clamped_d).max(0) as u64;
    days * MS_PER_DAY + sub_day_ms
}
