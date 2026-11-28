use chrono::{DateTime, Local};

pub fn format_number(value: Option<u64>) -> String {
    let Some(value) = value else {
        return "—".to_owned();
    };
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn format_compact_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        let millions = value as f64 / 1_000_000.0;
        if (millions * 10.0).round() % 10.0 == 0.0 {
            format!("{:.0}M", millions)
        } else {
            format!("{:.1}M", millions)
        }
    } else if value >= 1_000 {
        let thousands = value as f64 / 1_000.0;
        if thousands >= 100.0 || (thousands * 10.0).round() % 10.0 == 0.0 {
            format!("{:.0}K", thousands)
        } else {
            format!("{:.1}K", thousands)
        }
    } else {
        value.to_string()
    }
}

pub fn format_percent(value: Option<f64>) -> String {
    match value {
        Some(v) => format!("{:.1}%", (v * 10.0).round() / 10.0),
        None => "未知".to_owned(),
    }
}

pub fn format_time(value: Option<&str>) -> String {
    let Some(raw) = value else {
        return "尚無回報".to_owned();
    };
    match DateTime::parse_from_rfc3339(raw) {
        Ok(dt) => dt
            .with_timezone(&Local)
            .format("%Y/%m/%d %H:%M")
            .to_string(),
        Err(_) => raw.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_not_turn_unknown_values_into_zero() {
        assert_eq!(format_number(None), "—");
        assert_eq!(format_percent(None), "未知");
        assert_eq!(format_time(None), "尚無回報");
    }

    #[test]
    fn formats_numbers_with_thousands_separators() {
        assert_eq!(format_number(Some(0)), "0");
        assert_eq!(format_number(Some(999)), "999");
        assert_eq!(format_number(Some(12_345)), "12,345");
        assert_eq!(format_number(Some(1_234_567)), "1,234,567");
    }

    #[test]
    fn formats_compact_tokens() {
        assert_eq!(format_compact_tokens(464), "464");
        assert_eq!(format_compact_tokens(3_100), "3.1K");
        assert_eq!(format_compact_tokens(35_900), "35.9K");
        assert_eq!(format_compact_tokens(256_000), "256K");
        assert_eq!(format_compact_tokens(1_000_000), "1M");
        assert_eq!(format_compact_tokens(1_250_000), "1.2M");
    }

    #[test]
    fn keeps_over_window_percentages_visible() {
        assert_eq!(format_percent(Some(103.25)), "103.3%");
    }

    #[test]
    fn preserves_unparseable_timestamps() {
        assert_eq!(format_time(Some("not-a-date")), "not-a-date");
    }
}
