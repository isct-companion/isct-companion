//! Credits: an offering's, a term's declared ones and a term's earned ones.
use crate::error::RuleError;
use crate::workspace::dates::Term;
use crate::workspace::rows;
use crate::workspace::school_records::{Grade, Registration};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn declared_term_credits(
    rows: &[Registration],
    term: &str,
) -> Result<Option<f64>, RuleError> {
    let term = Term::parse(term)?;
    let year = term.year.to_string();
    fn quarters(row: &Registration) -> &[u8] {
        row.quarters.as_deref().unwrap_or_default()
    }
    let declared = rows::visible(rows).filter(|row| row.kind.as_deref() == Some("declared"));
    let declared: Vec<_> = declared
        .filter(|row| row.offering_id.starts_with(&year))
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
pub(crate) fn earned_credits_by_term(rows: &[Grade]) -> BTreeMap<String, f64> {
    let mut totals = BTreeMap::new();
    for row in rows::visible(rows) {
        let quarters = row.quarters();
        let (Some(year), Some(passed), Some(credits)) =
            (row.year_completed(), row.passed(), row.credit_total())
        else {
            continue;
        };
        let earned = if passed {
            credits / quarters.len() as f64
        } else {
            0.0
        };
        for quarter in quarters {
            *totals.entry(format!("{year}-{quarter}Q")).or_insert(0.0) += earned;
        }
    }
    for total in totals.values_mut() {
        *total = (*total * 100.0).round() / 100.0;
    }
    totals
}

impl Grade {
    fn year_completed(&self) -> Option<&str> {
        let year = self.completed.as_deref()?.get(..4)?;
        year.bytes().all(|b| b.is_ascii_digit()).then_some(year)
    }

    /// The quarters it names (`1-2Q`, `3〜4Q`), a span with those between.
    fn quarters(&self) -> BTreeSet<u32> {
        let text = self.quarter.as_deref().unwrap_or_default();
        let digits = text.chars().filter_map(|c| c.to_digit(10));
        let mut quarters: BTreeSet<_> = digits.filter(|q| (1..=4).contains(q)).collect();
        if text.contains(['-', '〜', '～', '–']) && quarters.len() == 2 {
            if let (Some(&first), Some(&last)) = (quarters.first(), quarters.last()) {
                quarters.extend(first..=last);
            }
        }
        quarters
    }

    /// Whether the result earns its credits. None while it is pending or
    /// unknown: that establishes no earned-credit ledger.
    fn passed(&self) -> Option<bool> {
        let result = self.result.as_deref().unwrap_or_default().trim();
        if let Some(mark) = result.parse::<f64>().ok().filter(|v| v.is_finite()) {
            return Some(mark >= 60.0);
        }
        match result {
            "合格" | "認定" | "P" | "Pass" | "認" | "A" | "B" | "C" | "S" => Some(true),
            "不合格" | "不可" | "F" | "Fail" => Some(false),
            _ => None,
        }
    }

    /// The credits the school counts, else the sum of the printed ones
    /// (`[1-0-0]`).
    fn credit_total(&self) -> Option<f64> {
        let printed = || {
            let parts = self.credits.as_deref()?.trim();
            let parts = parts.trim_matches(['[', ']']).split('-');
            let parts = parts.map(|part| part.trim().parse::<f64>());
            parts.sum::<Result<f64, _>>().ok()
        };
        let total = self.effective_credits.or_else(printed);
        total.filter(|v| v.is_finite() && *v >= 0.0)
    }
}
