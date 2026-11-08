use chrono::{DateTime, FixedOffset};

pub fn built_at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-08T03:46:00+02:00").unwrap()
}
