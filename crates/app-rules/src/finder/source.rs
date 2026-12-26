//! Which year's syllabus each quarter of a year is planned from. The school
//! publishes a year's courses in parts, so a quarter it has not published yet
//! borrows the newest one it has.
use crate::schedule::plan_rows::first_quarter;
use serde_json::Value;
use std::collections::BTreeMap;

/// The academic year behind each quarter, 1Q first.
pub type CatalogYears = [u16; 4];

/// The stored offerings of each year with known class times, per quarter.
pub type CatalogCounts = BTreeMap<u16, CatalogYears>;

/// The newest year whose syllabus of each quarter is published. The first few
/// courses of a quarter do not make it published: it has to list times for
/// half as many as an earlier year does. A quarter no year publishes stays
/// `year`'s own.
pub fn catalog_years(year: u16, counts: &CatalogCounts) -> CatalogYears {
    std::array::from_fn(|quarter| {
        counts
            .range(..=year)
            .rev()
            .find(|(own, timed)| {
                let earlier = counts.range(..**own).map(|(_, timed)| timed[quarter]).max();
                timed[quarter] > 0 && timed[quarter] * 2 >= earlier.unwrap_or(0)
            })
            .map_or(year, |(own, _)| *own)
    })
}

/// Whether an offering is one of the courses `years` plans from. A course
/// over several quarters goes by the first, so it is listed once.
pub fn serves(years: &CatalogYears, offering: &Value) -> bool {
    let first = first_quarter(offering).map_or(0, |quarter| usize::from(quarter - 1));
    offering["year"].as_u64() == Some(u64::from(years[first]))
}
