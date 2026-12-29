//! How a typed word is looked up in names and codes, the same in every list
//! searched on the device: how text is compared, and which match is closest.
use std::borrow::Cow;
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

/// `text` without its spaces and punctuation, as names and codes are typed in a
/// hurry: `MTH.T301` as `MTHT301`. C++ and C# keep what tells them from C.
pub(crate) fn squeezed(text: &str) -> String {
    text.chars().filter(kept).collect()
}

fn kept(character: &char) -> bool {
    character.is_alphanumeric() || matches!(character, '+' | '#')
}

/// The text one thing is found by: its fields `squeezed`, so that no word is
/// found across two of them, and as printed, for the words they hold
/// (`spelling::Words`). Both are `searchable`.
#[derive(Clone, Default)]
pub(crate) struct SearchText {
    printed: String,
    squeezed: String,
}

impl SearchText {
    pub(crate) fn of<T: AsRef<str>>(fields: impl IntoIterator<Item = T>) -> Self {
        let mut text = Self::default();
        for field in fields {
            text.add(field.as_ref());
        }
        text
    }

    pub(crate) fn add(&mut self, field: &str) {
        let field = searchable(field);
        self.squeezed.push_str(&squeezed(&field));
        self.squeezed.push(' ');
        self.printed.push_str(&field);
        self.printed.push(' ');
    }

    pub(crate) fn printed(&self) -> &str {
        &self.printed
    }
}

/// Whether `word` (`searchable`) is somewhere in `texts`, with or without its
/// punctuation and theirs.
pub(crate) fn has_word<'a>(mut texts: impl Iterator<Item = &'a SearchText>, word: &str) -> bool {
    // Asked of every course, mostly with nothing to leave out.
    let word = match word.chars().all(|character| kept(&character)) {
        true => Cow::Borrowed(word),
        false => Cow::Owned(squeezed(word)),
    };
    texts.any(|text| text.squeezed.contains(&*word))
}

/// Whether every word of `typed` (`searchable`) is somewhere in `texts`.
pub(crate) fn has_words(texts: &[&SearchText], typed: &str) -> bool {
    typed
        .split_whitespace()
        .all(|word| has_word(texts.iter().copied(), word))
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
            closeness(name, &whole).or_else(|| {
                let mut words = typed.split_whitespace().map(squeezed);
                words
                    .all(|word| name.contains(&word))
                    .then_some(Closeness::Contains)
            })
        })
        .min();
    (closest.is_none(), closest)
}
