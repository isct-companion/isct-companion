//! Keeping only the pages a person chose before a PDF is sent. The printer
//! renders the PDF itself and PJL has no standard way to pick pages, so the
//! document that is sent holds just those pages, in their order in the
//! file; everything else in it (fonts, forms, links) is kept for them.

use lopdf::Document;
use std::collections::BTreeSet;
use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum PagesError {
    /// A PDF whose page tree cannot be read or written again, such as one
    /// locked with an open password.
    Unreadable,
    /// No page chosen, or a page number past the document's end.
    OutOfRange,
}

impl fmt::Display for PagesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "the PDF's pages cannot be read",
            Self::OutOfRange => "the chosen pages are not in the document",
        })
    }
}

impl std::error::Error for PagesError {}

/// `document` with only `pages` (1-based, any order, repeats ignored).
/// Every page chosen: the document unchanged, byte for byte.
pub fn keep(document: &[u8], pages: &[u32]) -> Result<Vec<u8>, PagesError> {
    let chosen: BTreeSet<u32> = pages.iter().copied().collect();
    if chosen.is_empty() {
        return Err(PagesError::OutOfRange);
    }
    let mut pdf = Document::load_mem(document).map_err(|_| PagesError::Unreadable)?;
    let all = pdf.get_pages();
    if chosen.iter().any(|page| !all.contains_key(page)) {
        return Err(PagesError::OutOfRange);
    }
    let dropped: Vec<u32> = all
        .keys()
        .copied()
        .filter(|page| !chosen.contains(page))
        .collect();
    if dropped.is_empty() {
        return Ok(document.to_vec());
    }
    pdf.delete_pages(&dropped);
    pdf.prune_objects();
    let mut out = Vec::with_capacity(document.len());
    pdf.save_to(&mut out).map_err(|_| PagesError::Unreadable)?;
    Ok(out)
}

#[cfg(test)]
#[path = "tests/pages.rs"]
mod tests;
