//! Which blocks of one day clash, and with what.
use super::contracts::Occurrence;
use crate::error::RuleError;
use crate::schedule::alternation;
use crate::workspace::dates::add_days;

/// Whether two blocks clash: they share time, and neither is cancelled or a
/// candidate, nor are they the 演習 and 実験 of one class that meet in
/// turns. The timetable marks by it and the year's clash list groups by it.
pub(crate) fn clash(a: &Occurrence, b: &Occurrence) -> Result<bool, RuleError> {
    let out = |block: &Occurrence| block.cancelled == Some(true) || block.candidate == Some(true);
    if out(a) || out(b) || alternation::alternate(a, b) {
        return Ok(false);
    }
    overlap(a, b)
}

/// Marks every two blocks which clash as a conflict, and names the other
/// one on each.
pub(crate) fn mark_conflicts(blocks: &mut [Occurrence]) -> Result<(), RuleError> {
    for i in 0..blocks.len() {
        for j in i + 1..blocks.len() {
            if clash(&blocks[i], &blocks[j])? {
                blocks[i].conflict = Some(true);
                blocks[j].conflict = Some(true);
                // Name the other block so a red block says what it clashes with.
                if blocks[i].course_id.is_none() || blocks[i].course_id != blocks[j].course_id {
                    let (left, right) = (blocks[i].title.clone(), blocks[j].title.clone());
                    for (block, name) in [(i, right), (j, left)] {
                        let names = blocks[block].conflict_with.get_or_insert_with(Vec::new);
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether two blocks share any time, a block that ends past midnight included.
pub(crate) fn overlap(a: &Occurrence, b: &Occurrence) -> Result<bool, RuleError> {
    let (end_a, end_b) = (end_of(a)?, end_of(b)?);
    Ok(format!("{}T{}", a.date, a.start_time) < end_b
        && format!("{}T{}", b.date, b.start_time) < end_a)
}

/// `YYYY-MM-DDTHH:MM`: the next day's when the block ends no later than it
/// starts.
fn end_of(block: &Occurrence) -> Result<String, RuleError> {
    let date = match &block.end_date {
        Some(date) => date.clone(),
        None if block.end_time <= block.start_time => add_days(&block.date, 1)?,
        None => block.date.clone(),
    };
    Ok(format!("{date}T{}", block.end_time))
}
