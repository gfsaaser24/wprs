//! UTC MySQL datetime conversion and the PHP date formats used by feeds.

/// gmdate('Y-m-d H:i:s', $timestamp) for any i64 timestamp PHP accepts.
pub fn gmdate_mysql(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86_400);
    let seconds = timestamp.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats() {
        assert_eq!(super::gmdate_mysql(0), "1970-01-01 00:00:00");
        assert_eq!(super::gmdate_mysql(1_794_811_993), "2026-11-16 06:53:13");
        assert_eq!(super::gmdate_mysql(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(super::gmdate_mysql(-1), "1969-12-31 23:59:59");
    }
}

/// Parse a MySQL `Y-m-d H:i:s` UTC datetime into a Unix timestamp.
pub fn parse_mysql_gmt(text: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(text).ok()?;
    let (date, time) = text.split_once(' ')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(|p| p.parse::<i64>());
    let (h, i, s) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + i * 60 + s)
}

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const DAYS_FULL: [&str; 7] = [
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_FULL: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// PHP gmdate() for the format characters D l d j F M n m Y y H G i s r and
/// backslash escapes; other format characters return None.
pub fn gmdate(format: &str, timestamp: i64) -> Option<String> {
    let mysql = gmdate_mysql(timestamp);
    let (y, rest) = mysql.split_once('-')?;
    let (mo, rest) = rest.split_once('-')?;
    let (d, rest) = rest.split_once(' ')?;
    let mut parts = rest.split(':');
    let (h, i, s) = (parts.next()?, parts.next()?, parts.next()?);
    let wd_idx = timestamp.div_euclid(86_400).rem_euclid(7) as usize;
    let weekday = DAYS[wd_idx];
    let month: usize = mo.parse().ok()?;
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        match c {
            'D' => out.push_str(weekday),
            'l' => out.push_str(DAYS_FULL[wd_idx]),
            'd' => out.push_str(d),
            'j' => out.push_str(d.trim_start_matches('0')),
            'F' => out.push_str(MONTHS_FULL[month - 1]),
            'M' => out.push_str(MONTHS[month - 1]),
            'm' => out.push_str(mo),
            'n' => out.push_str(&month.to_string()),
            'Y' => out.push_str(y),
            'y' => out.push_str(&y[y.len().saturating_sub(2)..]),
            'H' => out.push_str(h),
            'G' => {
                let trimmed = h.trim_start_matches('0');
                out.push_str(if trimmed.is_empty() { "0" } else { trimmed });
            }
            'i' => out.push_str(i),
            's' => out.push_str(s),
            'r' => out.push_str(&gmdate("D, d M Y H:i:s +0000", timestamp)?),
            '\\' => out.push(chars.next()?),
            c if c.is_ascii_alphabetic() => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

#[cfg(test)]
mod format_tests {
    #[test]
    fn formats() {
        let ts = super::parse_mysql_gmt(b"2026-11-15 14:16:16").unwrap();
        assert_eq!(super::gmdate_mysql(ts), "2026-11-15 14:16:16");
        assert_eq!(
            super::gmdate("r", ts).unwrap(),
            "Sun, 15 Nov 2026 14:16:16 +0000"
        );
        assert_eq!(
            super::gmdate(
                "D, d M Y H:i:s",
                super::parse_mysql_gmt(b"2024-02-29 04:34:56").unwrap()
            )
            .unwrap(),
            "Thu, 29 Feb 2024 04:34:56"
        );
    }
}
