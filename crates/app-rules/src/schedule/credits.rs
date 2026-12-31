//! Credits: an offering's, a term's declared ones and a term's earned ones.
use crate::error::RuleError;
use crate::workspace::dates::Term;
use crate::workspace::rows;
use crate::workspace::school_records::{Grade, Registration};

pub(crate) fn declared_term_credits(
    rows: &[Registration],
    term: &str,
) -> Result<Option<f64>, RuleError> {
    let term = Term::parse(term)?;
    let year = term.year.to_string();
    fn quarters(row: &Registration) -> &[u8] {
        row.quarters.as_deref().unwrap_or_default()
    }
    let declared: Vec<_> = rows::visible(rows)
        .filter(|row| row.kind.as_deref() == Some("declared") && row.offering_id.starts_with(&year))
        .filter(|row| quarters(row).contains(&term.quarter))
        .collect();
    if declared.is_empty() {
        return Ok(None);
    }
    let total = declared.iter().fold(0.0, |sum, row| {
        sum + row.effective_credits.unwrap_or(0.0) / quarters(row).len() as f64
    });
    Ok(Some((total * 100.0).round() / 100.0))
}

/// Published results are the historical credit ledger. Quarter spans share
/// the effective total, as they do on the current declaration page.
pub(crate) fn earned_credits_by_term(rows: &[Grade]) -> std::collections::BTreeMap<String, f64> {
    let mut totals = std::collections::BTreeMap::new();
    for row in rows::visible(rows) {
        let completed = row.completed.as_deref().unwrap_or_default();
        let Some(year) = completed
            .get(..4)
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let quarter_text = row.quarter.as_deref().unwrap_or_default();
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
        if quarters.is_empty() {
            continue;
        }
        let result = row.result.as_deref().unwrap_or_default().trim();
        let numeric = result.parse::<f64>().ok().filter(|v| v.is_finite());
        let passed = numeric.is_some_and(|v| v >= 60.0)
            || matches!(result, "合格" | "認定" | "P" | "Pass" | "認" | "A" | "B" | "C" | "S");
        // Pending/unknown results do not establish an earned-credit ledger.
        if !passed && numeric.is_none() && !matches!(result, "不合格" | "不可" | "F" | "Fail")
        {
            continue;
        }
        let credits = row.effective_credits.or_else(|| {
            let raw = row.credits.as_deref()?;
            raw.trim()
                .trim_matches(['[', ']'])
                .split('-')
                .map(|part| part.trim().parse::<f64>())
                .collect::<Result<Vec<_>, _>>()
                .ok()
                .map(|parts| parts.iter().sum())
        });
        let Some(credits) = credits.filter(|v| v.is_finite() && *v >= 0.0) else {
            continue;
        };
        for quarter in &quarters {
            *totals.entry(format!("{year}-{quarter}Q")).or_insert(0.0) += if passed {
                credits / quarters.len() as f64
            } else {
                0.0
            };
        }
    }
    for total in totals.values_mut() {
        *total = (*total * 100.0).round() / 100.0;
    }
    totals
}
