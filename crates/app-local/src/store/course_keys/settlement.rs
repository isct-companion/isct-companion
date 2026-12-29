use super::*;
use app_rules::workspace::course_ids::is_formal;

/// Gives every temporary course its formal id where the registry now names
/// its subject (`approach/course-internal-id`), keeping the old id as an
/// alias; a course the person made keeps its own. Runs when the store opens,
/// when Isct-Data's registry or catalog changes and with a school write's
/// keys; running it again changes nothing. The person's copy of a school
/// course names its offering, whose key generating its row keeps
/// (`from_synced`). Returns the courses that moved.
pub(crate) fn settle(transaction: &Transaction<'_>) -> Result<usize, DataError> {
    let ids: Vec<String> = {
        let mut statement = transaction.prepare("SELECT DISTINCT course_id FROM course_keys")?;
        let ids = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids
    };
    let mut moved = 0;
    for id in ids {
        if is_formal(&id) || is_manual_course(transaction, &id)? {
            continue;
        }
        let keys = keys_of(transaction, &id)?;
        if let Some(formal) = formal_of_keys(transaction, &keys, None)? {
            absorb(transaction, &id, &formal)?;
            moved += 1;
        }
    }
    Ok(moved)
}
