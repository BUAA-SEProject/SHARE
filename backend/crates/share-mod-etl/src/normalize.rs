//! Shared SP01 normalization. Partial dates never acquire an invented day.
use chrono::NaiveDate;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum SourceDate {
    Unknown,
    Year(i32),
    Month(i32, u32),
    Day(NaiveDate),
    NeedsReview,
}

pub(crate) fn normalize(text: &str) -> String {
    text.nfkc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn iso_day(value: &serde_json::Value) -> Option<&str> {
    let s = value.as_str()?;
    (s.len() == 10 && s.parse::<NaiveDate>().is_ok_and(|d| d.to_string() == s)).then_some(s)
}
