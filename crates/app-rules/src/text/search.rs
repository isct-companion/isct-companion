//! How a typed word is looked up in names and codes, the same in every list
//! searched on the device: how text is compared, and which match is closest.
use unicode_normalization::UnicodeNormalization;

/// Widths, compatibility forms and the variant characters of names aside, in
/// lower case.
pub(crate) fn searchable(text: &str) -> String {
    text.nfkc().map(plain).collect::<String>().to_lowercase()
}

/// The usual form of a character that names of teachers print a variant of,
/// and that a keyboard offers second: NFKC keeps these apart.
fn plain(character: char) -> char {
    match character {
        '﨑' => '崎',
        '髙' => '高',
        '德' => '徳',
        '邊' | '邉' => '辺',
        '栁' => '柳',
        other => other,
    }
}

/// `text` without its spaces, as [`rank`] compares names.
pub(crate) fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// `MTH.T301` as it is typed in a hurry.
pub(crate) fn undotted(code: &str) -> String {
    code.replace('.', "")
}

/// Whether every word of `typed` is somewhere in `texts`, both `searchable`.
pub(crate) fn has_words(texts: &[&str], typed: &str) -> bool {
    typed
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}

/// How closely a name answers what was typed, closest first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Closeness {
    Exact,
    Prefix,
    Contains,
}

pub fn closeness(name: &str, typed: &str) -> Option<Closeness> {
    if name == typed {
        Some(Closeness::Exact)
    } else if name.starts_with(typed) {
        Some(Closeness::Prefix)
    } else {
        name.contains(typed).then_some(Closeness::Contains)
    }
}

/// Where a course stands among those `typed` finds, lowest first: by the
/// closest of its codes and titles (`squeezed`), then found otherwise, as by
/// a teacher.
pub(crate) fn rank(names: &[String], typed: &str) -> (bool, Option<Closeness>) {
    let whole = squeezed(typed);
    let closest = names
        .iter()
        .filter_map(|name| {
            closeness(name, &whole)
                .or_else(|| has_words(&[name], typed).then_some(Closeness::Contains))
        })
        .min();
    (closest.is_none(), closest)
}
