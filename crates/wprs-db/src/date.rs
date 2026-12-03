use std::fmt;

/// Raw MySQL DATETIME components (SPEC §5.2). Unlike civil-date libraries, this
/// represents WordPress's all-zero dates and any partial-zero MySQL components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WpDateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub microseconds: u32,
}

impl WpDateTime {
    pub const ZERO: Self = Self {
        year: 0,
        month: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        microseconds: 0,
    };

    /// wp-includes/class-wpdb.php query values, preserving zero DATETIME columns.
    pub fn from_mysql(value: &mysql::Value) -> Option<Self> {
        match value {
            mysql::Value::Date(year, month, day, hour, minute, second, microseconds) => {
                Some(Self {
                    year: *year,
                    month: *month,
                    day: *day,
                    hour: *hour,
                    minute: *minute,
                    second: *second,
                    microseconds: *microseconds,
                })
            }
            mysql::Value::Bytes(bytes) => {
                if !matches!(bytes.len(), 19 | 26)
                    || bytes[4] != b'-'
                    || bytes[7] != b'-'
                    || bytes[10] != b' '
                    || bytes[13] != b':'
                    || bytes[16] != b':'
                    || (bytes.len() == 26 && bytes[19] != b'.')
                {
                    return None;
                }
                let number = |range: std::ops::Range<usize>| -> Option<u32> {
                    let digits = &bytes[range];
                    if !digits.iter().all(u8::is_ascii_digit) {
                        return None;
                    }
                    std::str::from_utf8(digits).ok()?.parse().ok()
                };
                let value = Self {
                    year: number(0..4)? as u16,
                    month: number(5..7)? as u8,
                    day: number(8..10)? as u8,
                    hour: number(11..13)? as u8,
                    minute: number(14..16)? as u8,
                    second: number(17..19)? as u8,
                    microseconds: if bytes.len() == 26 {
                        number(20..26)?
                    } else {
                        0
                    },
                };
                (value.month <= 12
                    && value.day <= 31
                    && value.hour <= 23
                    && value.minute <= 59
                    && value.second <= 59)
                    .then_some(value)
            }
            _ => None,
        }
    }

    pub fn to_mysql(self) -> mysql::Value {
        mysql::Value::Date(
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.microseconds,
        )
    }
}

impl fmt::Display for WpDateTime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )?;
        if self.microseconds != 0 {
            write!(formatter, ".{:06}", self.microseconds)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_and_partial_zero_dates_roundtrip_without_civil_date_validation() {
        for text in [
            "0000-00-00 00:00:00",
            "2024-00-00 00:00:00",
            "2024-02-29 12:34:56.123456",
        ] {
            let value =
                WpDateTime::from_mysql(&mysql::Value::Bytes(text.as_bytes().to_vec())).unwrap();
            assert_eq!(value.to_string(), text);
            assert_eq!(WpDateTime::from_mysql(&value.to_mysql()), Some(value));
        }
        assert_eq!(WpDateTime::ZERO.to_string(), "0000-00-00 00:00:00");
        for text in [
            "",
            "2024-13-01 00:00:00",
            "2024-01-01 24:00:00",
            "2024-01-01 00:00:xx",
        ] {
            assert!(
                WpDateTime::from_mysql(&mysql::Value::Bytes(text.as_bytes().to_vec())).is_none()
            );
        }
    }
}
