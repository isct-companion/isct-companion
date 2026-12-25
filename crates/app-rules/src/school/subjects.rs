//! Isct-Data's subject registry: which subject a printed code belongs to.
use serde_json::Value;
use std::collections::HashMap;

/// A code without the class it names: `LAS.P106` of `LAS.P106-01`.
pub fn without_class(code: &str) -> &str {
    match code.rsplit_once('-') {
        Some((code, class)) if class.bytes().all(|byte| byte.is_ascii_digit()) => code,
        _ => code,
    }
}

/// Whether a class is half of a ウェルネス科目 practical (ウェルネス実習,
/// 生涯ウェルネス実習, 生涯スポーツ実習, トータル・ウェルネス実習): 0-0-1 on
/// paper, but a quarter of one class a week is half a credit, which the
/// school does not grant alone. The credit takes two classes: two quarters,
/// best consecutive, or two periods in one quarter (学修案内（学士課程）
/// 2026, Ⅵ ウェルネス科目). The group's lecture and exercise, 健康科学概論
/// and 健康科学演習, are whole credits.
pub fn half_credit_class(code: &str, lecture: f64, exercise: f64, lab: f64) -> bool {
    printed_codes(without_class(code.trim()))
        .iter()
        .any(|code| code.to_ascii_uppercase().starts_with("LAW.W"))
        && lab > 0.0
        && lecture <= 0.0
        && exercise <= 0.0
}

/// The subject codes an offering's printed code names: one, or two for a
/// code the syllabus prints as `ENT.A635(LAC.A635)`.
pub fn printed_codes(code: &str) -> Vec<&str> {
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

    /// The subjects a printed code names, whatever class it is of, each
    /// once: a dual code (`ENT.G311(LAW.X301)`) of one subject names it
    /// once. A code the registry does not list stands for itself.
    pub fn subjects_of<'a>(&'a self, code: &'a str) -> Vec<&'a str> {
        let mut subjects = Vec::new();
        for code in printed_codes(without_class(code)) {
            let subject = self.subject(code).unwrap_or(code);
            if !subjects.contains(&subject) {
                subjects.push(subject);
            }
        }
        subjects
    }

    /// The subjects of which a person plans one class, so another class of
    /// them replaces it: those `code` names, or none for a half-credit class
    /// (`half_credit_class`), two of which make the credit. `split` holds its
    /// lecture, exercise and lab credits: an offering's `credits`, a planned
    /// course's `creditSplit`.
    pub fn one_class_of<'a>(&'a self, code: &'a str, split: &Value) -> Vec<&'a str> {
        let credit = |kind: &str| split[kind].as_f64().unwrap_or(0.0);
        if half_credit_class(code, credit("lecture"), credit("exercise"), credit("lab")) {
            Vec::new()
        } else {
            self.subjects_of(code)
        }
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
