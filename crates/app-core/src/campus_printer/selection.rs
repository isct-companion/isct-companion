//! A phone's page field and thumbnail strip edit the same selection.
use std::collections::BTreeSet;

pub struct Selection {
    /// None means all pages. An empty field stays editable and blocks sending.
    pub text: Option<String>,
    pub pages: Option<Vec<u32>>,
    pub count: u32,
    pub sheets: u32,
}

pub fn selection(total: u32, text: Option<String>, toggle: Option<u32>, duplex: bool) -> Selection {
    let mut text = text.filter(|_| total > 1);
    let mut pages = match &text {
        None => Some(BTreeSet::new()),
        Some(field) => parse(field, total),
    };
    if let Some(page) = toggle.filter(|p| total > 1 && (1..=total).contains(p)) {
        let set = pages.get_or_insert_with(BTreeSet::new);
        // All pages are chosen: the tap takes this one out.
        if text.is_none() {
            set.extend(1..=total);
        }
        if !set.insert(page) {
            set.remove(&page);
        }
        if set.len() == total as usize {
            text = None;
            set.clear();
        } else {
            text = Some(ranges(set));
            if set.is_empty() {
                pages = None;
            }
        }
    }
    let count = if text.is_none() {
        total
    } else {
        pages.as_ref().map_or(0, |p| p.len() as u32)
    };
    Selection {
        text,
        pages: pages.map(|p| p.into_iter().collect()),
        count,
        sheets: if duplex { count.div_ceil(2) } else { count },
    }
}

fn parse(text: &str, total: u32) -> Option<BTreeSet<u32>> {
    let mut pages = BTreeSet::new();
    for part in text
        .split(|c: char| c.is_whitespace() || ",，、".contains(c))
        .filter(|s| !s.is_empty())
    {
        let mut ends = part.split(['-', '–', '~', '〜']);
        let number = |s: &str| {
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse::<u32>().ok())
                .flatten()
        };
        let first = number(ends.next()?)?;
        let last = match ends.next() {
            Some(end) => number(end)?,
            None => first,
        };
        if ends.next().is_some() || first == 0 || first > last || last > total {
            return None;
        }
        pages.extend(first..=last);
    }
    (!pages.is_empty()).then_some(pages)
}

fn ranges(pages: &BTreeSet<u32>) -> String {
    let mut pages = pages.iter().copied().peekable();
    let mut runs = Vec::new();
    while let Some(first) = pages.next() {
        let mut last = first;
        while let Some(next) = pages.next_if(|p| last.checked_add(1) == Some(*p)) {
            last = next;
        }
        runs.push(if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        });
    }
    runs.join(", ")
}
