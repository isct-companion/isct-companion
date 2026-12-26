//! How a typed word is looked up in names and codes, the same in every list
//! searched on the device.
use unicode_normalization::UnicodeNormalization;

/// Widths and compatibility forms aside, in lower case.
pub(crate) fn searchable(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

/// Whether every word of `typed` is somewhere in `texts`, both `searchable`.
pub(crate) fn has_words(texts: &[&str], typed: &str) -> bool {
    typed
        .split_whitespace()
        .all(|word| texts.iter().any(|text| text.contains(word)))
}
