//! What a published grade says by itself: whether it is a pass, and the
//! quarters it was earned in. Credit totals and the required list each
//! read grades through it, and neither through the other.
use crate::workspace::records::text;
use serde_json::Value;

/// The quarters a grade was earned in (`2026-1Q`), from the academic year it
/// was completed in and its quarter or span of quarters; none when either
/// is unreadable.
pub(crate) fn grade_terms(grade: &Value) -> Vec<String> {
    let completed = text(grade, "completed").unwrap_or("");
    let Some(year) = completed
        .get(..4)
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
    else {
        return Vec::new();
    };
    let quarter_text = text(grade, "quarter").unwrap_or("");
    let mut quarters: std::collections::BTreeSet<_> = quarter_text
        .chars()
        .filter_map(|c| c.to_digit(10))
        .filter(|q| (1..=4).contains(q))
        .collect();
    if quarter_text.contains(['-', '〜', '～', '–']) && quarters.len() == 2 {
        if let (Some(&first), Some(&last)) = (quarters.first(), quarters.last()) {
            quarters.extend(first..=last);
        }
    }
    quarters
        .into_iter()
        .map(|quarter| format!("{year}-{quarter}Q"))
        .collect()
}

/// Whether a grade is a pass; None while it is pending or unknown.
pub(crate) fn passed(grade: &Value) -> Option<bool> {
    let result = text(grade, "result").unwrap_or("").trim();
    if let Some(points) = result.parse::<f64>().ok().filter(|v| v.is_finite()) {
        return Some(points >= 60.0);
    }
    match result {
        "合格" | "認定" | "P" | "Pass" | "認" | "A" | "B" | "C" | "S" => Some(true),
        "不合格" | "不可" | "F" | "Fail" => Some(false),
        _ => None,
    }
}
