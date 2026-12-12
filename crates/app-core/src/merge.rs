//! Three-way comparison, as git compares two branches with where they
//! parted: what was changed here, there, or differently on both sides. Every
//! place that sets a person's edit against a newer value uses it.

/// How `mine` and `theirs` left `base`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Changed {
    /// Nowhere, or to the same value on both sides.
    Alike,
    Mine,
    Theirs,
    /// On both sides, to different values.
    Conflict,
}

pub(crate) fn three_way<T: PartialEq + ?Sized>(base: &T, mine: &T, theirs: &T) -> Changed {
    if mine == theirs {
        Changed::Alike
    } else if base == theirs {
        Changed::Mine
    } else if base == mine {
        Changed::Theirs
    } else {
        Changed::Conflict
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct MergedText {
    pub(crate) text: String,
    /// The places both sides changed, which are as `mine` has them.
    pub(crate) conflicts: usize,
}

/// `text` with LF line breaks, as texts are compared and kept: one written on
/// another system (CRLF) differs only where its lines do.
pub(crate) fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Merges two versions of `base` line by line. Where both changed the same
/// lines, `mine` stands: a conflict marker would break the CSS or script.
/// Line breaks are compared and returned as LF ([`lf`]).
pub(crate) fn merge_text(base: &str, mine: &str, theirs: &str) -> MergedText {
    let [base, mine, theirs] = [base, mine, theirs].map(lf);
    let (base, mine, theirs) = (base.as_str(), mine.as_str(), theirs.as_str());
    match three_way(base, mine, theirs) {
        Changed::Alike | Changed::Mine => {
            return MergedText {
                text: mine.to_owned(),
                conflicts: 0,
            }
        }
        Changed::Theirs => {
            return MergedText {
                text: theirs.to_owned(),
                conflicts: 0,
            }
        }
        Changed::Conflict => {}
    }
    let [base, mine, theirs] =
        [base, mine, theirs].map(|text| text.split_inclusive('\n').collect::<Vec<_>>());
    let mut merged = MergedText {
        text: String::new(),
        conflicts: 0,
    };
    for group in merge3::Merge3::new(&base, &mine, &theirs).merge_groups() {
        use merge3::MergeGroup::*;
        let lines = match group {
            Unchanged(lines) | Same(lines) | A(lines) | B(lines) => lines,
            Conflict(_, mine, _) => {
                merged.conflicts += 1;
                mine
            }
        };
        for line in lines {
            // The last line of a file may come without its line break.
            if !merged.text.is_empty() && !merged.text.ends_with('\n') {
                merged.text.push('\n');
            }
            merged.text.push_str(line);
        }
    }
    merged
}

#[cfg(test)]
#[path = "tests/merge.rs"]
mod tests;
