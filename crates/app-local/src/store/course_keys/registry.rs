use super::*;
use app_rules::school::subjects::{follow_merges, printed_codes};
use app_rules::school::syllabus::lms_course_code;
use app_rules::workspace::course_ids::{formal_id, offering_of_key};

/// The subject the registry names for a code as a source prints it
/// (`LAS.P106-01`, `ENT.B101(LAS.F101)-02`): its class suffix dropped, each
/// code it names looked up exactly, merges followed. The codes the registry
/// lists must all name one subject; a code it does not list names none.
fn collect_subjects(
    connection: &Connection,
    printed: &str,
    subjects: &mut BTreeSet<String>,
) -> Result<(), DataError> {
    let printed = printed.trim();
    let printed = match printed.rsplit_once('-') {
        Some((code, class)) if class.bytes().all(|byte| byte.is_ascii_digit()) => code,
        _ => printed,
    };
    for code in printed_codes(printed) {
        let subject: Option<String> = connection
            .query_row(
                "SELECT subject_id FROM subject_codes WHERE code=?1",
                [code],
                |row| row.get(0),
            )
            .optional()?;
        let subject = subject
            .map(|subject| {
                follow_merges(subject, |id| {
                    connection
                        .query_row(
                            "SELECT merged_into FROM subjects WHERE id=?1",
                            [id],
                            |row| row.get::<_, Option<String>>(0),
                        )
                        .optional()
                        .map(Option::flatten)
                })
            })
            .transpose()?;
        subjects.extend(subject);
    }
    Ok(())
}

/// The codes stored sources print for an offering: the catalog's, the LMS
/// course's and the 教務 registration's.
fn printed_codes_of(
    connection: &Connection,
    year: i32,
    offering: &str,
) -> Result<Vec<String>, DataError> {
    let mut codes = Vec::new();
    for (sql, field) in [
        (
            "SELECT value FROM offerings WHERE id=?1 AND year=?2 AND deleted_at IS NULL",
            "code",
        ),
        (
            "SELECT value FROM lms_courses WHERE json_extract(value,'$.offeringId')=?1
             AND (json_extract(value,'$.year') IS NULL OR json_extract(value,'$.year')=?2)",
            "shortname",
        ),
        (
            "SELECT value FROM registrations WHERE json_extract(value,'$.offeringId')=?1
             AND ?2 IS NOT NULL",
            "code",
        ),
    ] {
        let mut statement = connection.prepare_cached(sql)?;
        let rows = statement
            .query_map(params![offering, year], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for raw in rows {
            let Ok(value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if let Some(code) = value.get(field).and_then(Value::as_str) {
                let code = if field == "shortname" {
                    lms_course_code(code)
                } else {
                    code.to_owned()
                };
                if !code.is_empty() && !codes.contains(&code) {
                    codes.push(code);
                }
            }
        }
    }
    Ok(codes)
}

/// The formal id of an offering: the subject every code stored sources (and
/// `printed`, a code the caller holds) print for it names, when they agree
/// on one.
fn formal_of_offering(
    connection: &Connection,
    year: i32,
    offering: &str,
    printed: &[String],
) -> Result<Option<String>, DataError> {
    let mut subjects = BTreeSet::new();
    let mut codes = printed_codes_of(connection, year, offering)?;
    codes.extend(printed.iter().cloned());
    for code in codes {
        collect_subjects(connection, &code, &mut subjects)?;
    }
    Ok((subjects.len() == 1)
        .then(|| subjects.into_iter().next())
        .flatten()
        .map(|subject| formal_id(&subject, year, offering)))
}

/// The formal id the offering keys among `keys` name. Besides the codes
/// stored sources print for the offering, the codes the course's own LMS
/// courses print (`keys`' `lms:` keys) find its subject: a past year has no
/// catalog, but its LMS course still names its code.
pub(super) fn formal_of_keys(
    connection: &Connection,
    keys: &[String],
    printed: Option<&str>,
) -> Result<Option<String>, DataError> {
    let mut codes: Vec<String> = printed.map(str::to_owned).into_iter().collect();
    for lms_id in keys.iter().filter_map(|key| key.strip_prefix("lms:")) {
        let Ok(lms_id) = lms_id.parse::<i64>() else {
            continue;
        };
        // `lms_id` is the row's `$.lmsId`, indexed: a merge asks this for
        // every LMS course, and reading every row's JSON each time made one
        // course's edit wait on all of them.
        let mut statement = connection.prepare_cached(
            "SELECT json_extract(value,'$.shortname') FROM lms_courses WHERE lms_id=?1",
        )?;
        let shortnames = statement
            .query_map([lms_id], |row| row.get::<_, Option<String>>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        codes.extend(
            shortnames
                .into_iter()
                .flatten()
                .map(|name| lms_course_code(&name)),
        );
    }
    let mut formal = BTreeSet::new();
    for key in keys {
        if let Some((year, offering)) = offering_of_key(key) {
            formal.extend(formal_of_offering(connection, year, offering, &codes)?);
        }
    }
    Ok((formal.len() == 1)
        .then(|| formal.into_iter().next())
        .flatten())
}
