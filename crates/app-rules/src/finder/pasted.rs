//! A list of course codes pasted into the search.
use crate::error::RuleError;
use crate::finder::catalog::FinderCatalog;
use crate::finder::conditions::normalized;
use crate::finder::contracts::FinderRowView;
use crate::finder::matching::IndexedCourse;
use crate::finder::personal::FinderPersonal;
use regex::Regex;
use std::collections::HashSet;
use std::sync::Arc;

/// What the codes of a pasted text are. Fewer than two are no list: the text is
/// typed input.
#[derive(Default)]
pub(crate) struct PastedCodes {
    pub(crate) is_list: bool,
    /// The courses that can be added.
    pub(crate) rows: Vec<FinderRowView>,
    pub(crate) missing: Vec<String>,
    pub(crate) other_quarter: Vec<String>,
    pub(crate) ineligible: Vec<String>,
}

impl PastedCodes {
    pub(crate) fn read(
        text: &str,
        catalog: &FinderCatalog,
        personal: &FinderPersonal,
    ) -> Result<Self, RuleError> {
        if text.len() > 64 * 1024 {
            return Err(RuleError::InvalidInput("Pasted course list is too large.".into()));
        }
        let codes = codes_in(text)?;
        let mut pasted = Self::default();
        if codes.len() < 2 {
            return Ok(pasted);
        }

        pasted.is_list = true;
        for code in codes {
            let named = |course: &&Arc<IndexedCourse>| course.offering.code == code;
            if let Some(course) = personal.taught.iter().find(named) {
                let id = &course.offering.meta.id;
                if personal.ineligible(id) {
                    pasted.ineligible.push(code);
                } else if !personal.placed_offerings.contains(id) {
                    pasted.rows.push(personal.row(course, Vec::new()));
                }
            } else if catalog.courses.iter().any(|course| named(&course)) {
                pasted.other_quarter.push(code);
            } else {
                pasted.missing.push(code);
            }
        }
        Ok(pasted)
    }
}

/// Each course code of the text, once.
fn codes_in(text: &str) -> Result<Vec<String>, RuleError> {
    let pattern = Regex::new(r"(?i)[a-z]{3}\.[a-z][0-9]{3}(?:-[0-9]{2})?")
        .map_err(|error| RuleError::InvalidInput(error.to_string()))?;
    let mut seen = HashSet::new();
    let normalized = normalized(text);
    let codes = pattern.find_iter(&normalized);
    Ok(codes
        .map(|code| code.as_str().to_uppercase())
        .filter(|code| seen.insert(code.clone()))
        .collect())
}
