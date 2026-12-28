//! Isct-Data's subject registry: which subject a printed code belongs to.
use crate::text::search::undotted;
use std::collections::HashMap;

/// The subject codes a printed code names, its class section (`-01`) aside:
/// one, or two for a code printed as `ENT.A635(LAC.A635)`, its own first. The
/// review service reads codes by the same rule (`printedCodes` in
/// `workers/reviews/src/catalog.ts`).
pub fn printed_codes(code: &str) -> Vec<&str> {
    let code = match code.rsplit_once('-') {
        Some((code, class)) if class.bytes().all(|byte| byte.is_ascii_digit()) => code,
        _ => code,
    };
    match code.strip_suffix(')').and_then(|code| code.split_once('(')) {
        Some((first, second)) => vec![first, second],
        None => vec![code],
    }
}

/// Isct-Data's subject registry as the finder matches with it: which
/// subject a printed code belongs to, merges followed, and every code of a
/// subject (`d/ty6xqz`). Codes only find subjects; offerings stay apart.
#[derive(Clone, Debug, Default)]
pub struct SubjectIndex {
    subject_of: HashMap<String, String>,
    codes_of: HashMap<String, Vec<String>>,
}

/// The subject `id` stands for once every `mergedInto` is followed
/// (`d/ty6xqz`); `merged_into` answers one step. The registry refuses loops;
/// the bound keeps a bad copy finite.
pub fn follow_merges<E>(
    id: String,
    mut merged_into: impl FnMut(&str) -> Result<Option<String>, E>,
) -> Result<String, E> {
    let mut id = id;
    for _ in 0..64 {
        match merged_into(&id)? {
            Some(next) => id = next,
            None => break,
        }
    }
    Ok(id)
}

impl SubjectIndex {
    /// From the registry's subjects (id and the subject it was merged
    /// into) and its codes (code and subject id).
    pub fn new(subjects: Vec<(String, Option<String>)>, codes: Vec<(String, String)>) -> Self {
        let merged: HashMap<String, String> = subjects
            .into_iter()
            .filter_map(|(id, into)| Some((id, into?)))
            .collect();
        let canonical = |id: String| {
            follow_merges(id, |id| Ok::<_, std::convert::Infallible>(merged.get(id).cloned()))
                .unwrap_or_else(|never| match never {})
        };
        let mut index = Self::default();
        for (code, subject) in codes {
            let subject = canonical(subject);
            index
                .codes_of
                .entry(subject.clone())
                .or_default()
                .push(code.clone());
            index.subject_of.insert(code, subject);
        }
        index
    }

    /// The subject a printed code (`PHY.M204`) belongs to.
    pub fn subject(&self, code: &str) -> Option<&str> {
        self.subject_of.get(code).map(String::as_str)
    }

    /// The subject of an offering's printed code.
    pub fn offering(&self, code: &str) -> Option<&str> {
        printed_codes(code)
            .into_iter()
            .find_map(|code| self.subject(code))
    }

    /// Every code a subject is printed under.
    pub fn codes(&self, subject: &str) -> &[String] {
        self.codes_of
            .get(subject)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The code typed without its dot (`phym204`).
    pub(crate) fn printed(&self, typed: &str) -> Option<&str> {
        let mut codes = self.subject_of.keys();
        let code = codes.find(|code| undotted(code).eq_ignore_ascii_case(typed));
        code.map(String::as_str)
    }

    /// Every code of the subject `code` belongs to, `code` included; just
    /// `code` when the registry does not list it.
    pub fn same_subject<'a>(&'a self, code: &'a str) -> Vec<&'a str> {
        match self
            .subject(code)
            .and_then(|subject| self.codes_of.get(subject))
        {
            Some(codes) => codes.iter().map(String::as_str).collect(),
            None => vec![code],
        }
    }
}
