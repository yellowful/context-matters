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
    fn keeps_over_window_percentages_visible() {
        assert_eq!(format_percent(Some(103.25)), "103.3%");
    }

    #[test]
    fn preserves_unparseable_timestamps() {
        assert_eq!(format_time(Some("not-a-date")), "not-a-date");
    }
}
