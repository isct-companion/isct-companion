//! The ids a course goes by: the formal id its subject, year and offering make,
//! and the external keys the school's services know it by. Which id a key names
//! on this device is the store's (`course_keys`).

use crate::school::syllabus::valid_offering;

/// The key of a catalog offering, when `offering` is a 9-digit offering id.
pub fn offering_key(year: i32, offering: &str) -> Option<String> {
    ((1000..=9999).contains(&year)
        && offering.len() == 9
        && offering.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| format!("offering:{year}:{offering}"))
}

/// The key used by the catalog, including offerings without a school-wide ID.
pub fn catalog_key(year: i32, offering: &str) -> String {
    offering_key(year, offering).unwrap_or_else(|| format!("catalog:{year}:{offering}"))
}

pub fn lms_key(lms_id: impl std::fmt::Display) -> String {
    format!("lms:{lms_id}")
}

pub fn kyomu_key(year: i32, external: &str) -> String {
    format!("kyomu:{year}:{external}")
}

/// The id of an offering whose subject the registry names.
pub fn formal_id(subject: &str, year: i32, offering: &str) -> String {
    format!("{subject}.{year}.{offering}")
}

/// Whether `id` is a formal course id: an 8-hex subject, a year and a
/// 9-digit offering.
pub fn is_formal(id: &str) -> bool {
    let mut parts = id.split('.');
    let (Some(subject), Some(year), Some(offering), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    subject.len() == 8
        && subject
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        && year.len() == 4
        && year.bytes().all(|byte| byte.is_ascii_digit())
        && valid_offering(offering)
}

/// The subject a formal course id names; `None` for any other id.
pub(crate) fn subject_of(id: &str) -> Option<&str> {
    is_formal(id).then(|| &id[..8])
}

/// The year and offering of an `offering:` key.
pub fn offering_of_key(key: &str) -> Option<(i32, &str)> {
    let (year, offering) = key.strip_prefix("offering:")?.split_once(':')?;
    Some((year.parse().ok()?, offering))
}

/// The key a course made on a device keeps everywhere: its own id.
pub fn manual_key(id: &str) -> String {
    format!("manual:{id}")
}

/// An internal id another one absorbed.
pub fn internal_key(id: &str) -> String {
    format!("internal:{id}")
}
