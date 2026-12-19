//! Reference files: what the person follows, when a file is due, and the
//! executor that reads one leased reference key: `{kind}/{year}` for a file
//! chosen by a year, `campus-map/v3` for the map, or `subjects/v1` for the
//! subject registry.

use super::subscriptions::{ReferenceFetch, SubscriptionClient};
use crate::school::{Gated, KeyEnd, Lease};
use app_local::{
    ingest::subscriptions::{
        self, AcademicCalendar, ClassSchedules, CourseManifest, Departments, ImportantDates,
        PublishedExamFeed, SubjectRegistry, SubscriptionError,
    },
    store::{
        sync_state::{self, Commit},
        DataError, KnownCourseFiles, WorkspaceChangeSource,
    },
};
#[cfg(feature = "campus-map")]
use app_rules::campus_map::CampusMapFile;
use app_rules::freshness::reference::PUBLIC_INDEX;
use app_rules::{
    error::{Coded, ErrorCode},
    freshness::{
        self,
        failure::ReadFailure,
        reference::{parse_key, FileScope, Validator, COURSES_KIND},
        Due, Key, KeyState, Outcome, RunOutcome, Term,
    },
    rooms::RoomTableFile,
};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, Transaction};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// How long a cohort's study guide (`departments`) stays fresh. It is
/// published once per admission year and almost never corrected.
const DEPARTMENTS_TTL: chrono::Duration = chrono::Duration::days(365);

#[derive(Clone, Debug, thiserror::Error)]
pub enum ReferenceError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Storage(String),
    /// A concurrent local edit won (stale revision).
    #[error("{0}")]
    Conflict(String),
    /// Stored data has an unsupported shape or version.
    #[error("{0}")]
    Compatibility(String),
    #[error("Pull cancelled.")]
    Cancelled,
    /// A reset moved the sync generation; the read may not write.
    #[error("The sync was reset.")]
    Superseded,
}

impl Coded for ReferenceError {
    fn code(&self) -> ErrorCode {
        match self {
            ReferenceError::InvalidInput(_) => ErrorCode::InvalidInput,
            ReferenceError::Network(_) => ErrorCode::Network,
            ReferenceError::Storage(_) => ErrorCode::Storage,
            ReferenceError::Conflict(_) => ErrorCode::Conflict,
            ReferenceError::Compatibility(_) => ErrorCode::SchoolSiteChanged,
            ReferenceError::Cancelled | ReferenceError::Superseded => ErrorCode::Cancelled,
        }
    }
}

impl From<DataError> for ReferenceError {
    fn from(error: DataError) -> Self {
        match error {
            DataError::ExamUnavailable | DataError::StudyProfile(_) => {
                Self::InvalidInput(error.to_string())
            }
            DataError::InvalidInput(message) => Self::InvalidInput(message),
            DataError::Conflict(message) => Self::Conflict(message),
            DataError::Compatibility(message) => Self::Compatibility(message),
            DataError::Storage(message) => Self::Storage(message),
            DataError::Open(error) => Self::Storage(error.to_string()),
        }
    }
}

impl From<SubscriptionError> for ReferenceError {
    fn from(error: SubscriptionError) -> Self {
        match error {
            SubscriptionError::Validation(_) | SubscriptionError::NotPublished(_) => {
                Self::InvalidInput(error.to_string())
            }
            SubscriptionError::Network(message) => Self::Network(message),
            SubscriptionError::Storage(message) => Self::Storage(message),
        }
    }
}

#[derive(Clone, Debug)]
enum ReferencePayload {
    Calendar(AcademicCalendar),
    Departments(Departments),
    ImportantDates(ImportantDates),
    Exams(Vec<PublishedExamFeed>),
    ClassSchedules(ClassSchedules),
    Courses(CourseManifest),
    Subjects(SubjectRegistry),
    Rooms(RoomTableFile),
    #[cfg(feature = "campus-map")]
    CampusMap(CampusMapFile),
}

#[derive(Clone, Debug)]
struct TransportFetch {
    value: Option<ReferencePayload>,
    data_url: String,
    remote_hash: String,
}

impl<T> From<ReferenceFetch<T>> for TransportFetch
where
    ReferencePayload: From<T>,
{
    fn from(value: ReferenceFetch<T>) -> Self {
        Self {
            value: value.value.map(ReferencePayload::from),
            data_url: value.data_url,
            remote_hash: value.remote_hash,
        }
    }
}

impl From<AcademicCalendar> for ReferencePayload {
    fn from(value: AcademicCalendar) -> Self {
        Self::Calendar(value)
    }
}
impl From<Departments> for ReferencePayload {
    fn from(value: Departments) -> Self {
        Self::Departments(value)
    }
}
impl From<ImportantDates> for ReferencePayload {
    fn from(value: ImportantDates) -> Self {
        Self::ImportantDates(value)
    }
}
impl From<ClassSchedules> for ReferencePayload {
    fn from(value: ClassSchedules) -> Self {
        Self::ClassSchedules(value)
    }
}
impl From<Vec<PublishedExamFeed>> for ReferencePayload {
    fn from(value: Vec<PublishedExamFeed>) -> Self {
        Self::Exams(value)
    }
}
impl From<CourseManifest> for ReferencePayload {
    fn from(value: CourseManifest) -> Self {
        Self::Courses(value)
    }
}
impl From<RoomTableFile> for ReferencePayload {
    fn from(value: RoomTableFile) -> Self {
        Self::Rooms(value)
    }
}
impl From<SubjectRegistry> for ReferencePayload {
    fn from(value: SubjectRegistry) -> Self {
        Self::Subjects(value)
    }
}
#[cfg(feature = "campus-map")]
impl From<CampusMapFile> for ReferencePayload {
    fn from(value: CampusMapFile) -> Self {
        Self::CampusMap(value)
    }
}

impl ReferencePayload {
    /// Rows this version publishes.
    fn rows(&self) -> usize {
        match self {
            Self::Calendar(calendar) => calendar.quarters.len() * 2 + calendar.days.len(),
            Self::Departments(guide) => guide
                .departments
                .iter()
                .map(|department| 1 + department.recommended.len())
                .sum(),
            Self::ImportantDates(dates) => dates.entries.len(),
            Self::Exams(feeds) => feeds.iter().map(|feed| feed.feed.entries.len()).sum(),
            Self::ClassSchedules(schedules) => schedules.entries.len(),
            Self::Courses(manifest) => manifest.rows(),
            Self::Subjects(registry) => registry.subjects.len(),
            Self::Rooms(file) => file.rooms.len(),
            #[cfg(feature = "campus-map")]
            Self::CampusMap(file) => file.units,
        }
    }

    /// Writes the file's rows; every exam feed of the file shares the one
    /// transaction.
    fn apply(&self, transaction: &Transaction<'_>) -> Result<usize, SubscriptionError> {
        match self {
            Self::Calendar(value) => subscriptions::apply_reference(transaction, Some(value), None),
            Self::Departments(value) => {
                subscriptions::apply_reference(transaction, None, Some(value))
            }
            Self::ImportantDates(value) => subscriptions::apply_important_dates(transaction, value),
            Self::ClassSchedules(value) => subscriptions::apply_class_schedules(transaction, value),
            Self::Courses(manifest) => subscriptions::apply_courses(transaction, manifest),
            Self::Subjects(registry) => subscriptions::apply_subjects(transaction, registry),
            Self::Rooms(file) => {
                app_local::store::put_room_table(transaction, file).map_err(Into::into)
            }
            #[cfg(feature = "campus-map")]
            Self::CampusMap(file) => {
                app_local::store::put_campus_map(transaction, &file.hash, &file.gz, file.units)
                    .map_err(Into::into)
            }
            Self::Exams(feeds) => feeds.iter().try_fold(0, |changed, feed| {
                Ok(changed + subscriptions::apply_exam_feed(transaction, feed)?)
            }),
        }
    }
}
async fn fetch(
    kind: &str,
    index_url: &str,
    scope: FileScope,
    expected_index_hash: &str,
    known_hash: Option<&str>,
    known_files: &KnownCourseFiles,
) -> Result<TransportFetch, SubscriptionError> {
    let client = SubscriptionClient::new()?;
    if scope == FileScope::Rooms {
        return Ok(client
            .fetch_rooms(index_url, Some(expected_index_hash), known_hash)
            .await?
            .into());
    }
    if scope == FileScope::Subjects {
        return Ok(client
            .fetch_subjects(index_url, Some(expected_index_hash), known_hash)
            .await?
            .into());
    }
    #[cfg(feature = "campus-map")]
    if scope == FileScope::Campus {
        return Ok(client
            .fetch_campus_map(index_url, Some(expected_index_hash), known_hash)
            .await?
            .into());
    }
    let year = scope
        .year()
        .ok_or_else(|| SubscriptionError::Validation("this file is not chosen by a year".into()))?;
    match kind {
        "calendar" => Ok(client
            .fetch_calendar(index_url, year, Some(expected_index_hash), known_hash)
            .await?
            .into()),
        "departments" => Ok(client
            .fetch_departments(index_url, year, Some(expected_index_hash), known_hash)
            .await?
            .into()),
        "important-dates" => Ok(client
            .fetch_important_dates(index_url, year, Some(expected_index_hash), known_hash)
            .await?
            .into()),
        "exams" => Ok(client
            .fetch_exams(index_url, year, Some(expected_index_hash), known_hash)
            .await?
            .into()),
        "class-schedules" => Ok(client
            .fetch_class_schedules(index_url, year, Some(expected_index_hash), known_hash)
            .await?
            .into()),
        COURSES_KIND => Ok(client
            .fetch_courses(
                index_url,
                year,
                Some(expected_index_hash),
                known_hash,
                known_files,
            )
            .await?
            .into()),
        _ => Err(SubscriptionError::Validation(
            "unsupported subscription type".into(),
        )),
    }
}
/// Index hashes probed recently, so one evaluation's reference keys probe a
/// shared Isct-Data index once.
#[derive(Default)]
pub(crate) struct IndexProbes(Mutex<HashMap<String, Probe>>);

/// When an index was probed, and the hash (or error) it answered.
type Probe = (Instant, Result<String, ReferenceError>);

/// How long a probed index hash is reused.
const PROBE_REUSE: Duration = Duration::from_secs(60);

impl IndexProbes {
    async fn hash(&self, index_url: &str) -> Result<String, ReferenceError> {
        let mut cache = self.0.lock().await;
        if let Some((at, result)) = cache.get(index_url) {
            if at.elapsed() < PROBE_REUSE {
                return result.clone();
            }
        }
        let result = SubscriptionClient::new()?
            .probe_index_source(index_url)
            .await
            .map_err(ReferenceError::from);
        cache.insert(index_url.into(), (Instant::now(), result.clone()));
        result
    }
}

/// Whether a reference key is due, and when a fresh one goes stale.
pub(crate) fn reference_due(
    connection: &Connection,
    key: &Key,
    kind: &str,
    scope: FileScope,
    index_url: &str,
    now: DateTime<Utc>,
) -> Result<(Due, Option<DateTime<Utc>>), DataError> {
    let stored = StoredFile::read(connection, key, kind, scope)?;
    let ttl = if kind == "departments" {
        Some(DEPARTMENTS_TTL)
    } else {
        freshness::ttl(key, Term::Current)
    };
    let due = match freshness::due(stored.state.as_ref(), ttl, now) {
        Due::Fresh if stored.validator(index_url).is_none() => Due::Stale,
        due => due,
    };
    let stale_at = (due == Due::Fresh)
        .then(|| {
            stored
                .state
                .as_ref()
                .and_then(|state| state.fetched_at)
                .and_then(|fetched| freshness::expires_at(fetched, ttl))
        })
        .flatten();
    Ok((due, stale_at))
}

/// Reads one leased reference key over Isct-Data.
pub(crate) async fn read_reference(lease: &Lease, probes: &IndexProbes) -> KeyEnd {
    let index_url = lease
        .locator
        .clone()
        .unwrap_or_else(|| PUBLIC_INDEX.to_string());
    let Some((kind, scope)) = parse_key(&lease.key.key) else {
        return KeyEnd::failed(
            ReadFailure::Unsupported,
            index_url,
            "not an official data key",
        );
    };
    match read_scope(lease, &kind, scope, &index_url, probes).await {
        Ok(changed) => KeyEnd::Done { changed },
        Err(ReferenceError::Cancelled) => KeyEnd::Cancelled { source: index_url },
        Err(ReferenceError::Superseded) => KeyEnd::Stale,
        Err(error) => KeyEnd::failed(error_kind(&error), index_url, error),
    }
}

/// Reads one key's file. Its freshness, validator and failures are the
/// sync engine's (`dataset_state`); the person's subscription row only
/// says whether the kind is on (slotledger xwza19).
async fn read_scope(
    lease: &Lease,
    kind: &str,
    scope: FileScope,
    index_url: &str,
    probes: &IndexProbes,
) -> Result<usize, ReferenceError> {
    let stored = lease.writer().store().write(None, |transaction| {
        StoredFile::read(transaction, &lease.key, kind, scope)
    })?;
    let result = read_file(lease, kind, scope, index_url, probes, &stored).await;
    if lease.is_cancelled() {
        return Err(ReferenceError::Cancelled);
    }
    result
}

/// Reads one Isct-Data file. A matching validator only renews freshness
/// when the file's rows are stored; a fetched file replaces its rows and
/// is marked fresh in one transaction.
async fn read_file(
    lease: &Lease,
    kind: &str,
    scope: FileScope,
    index_url: &str,
    probes: &IndexProbes,
    stored: &StoredFile,
) -> Result<usize, ReferenceError> {
    let key = &lease.key;
    let writer = lease.writer();
    // A course file is a commit to its year's catalog, which shells hear
    // as its own change.
    let catalog_year = (kind == COURSES_KIND)
        .then(|| scope.year().and_then(|year| u16::try_from(year).ok()))
        .flatten();
    let write =
        |source: Option<WorkspaceChangeSource>,
         work: &mut dyn FnMut(&Transaction<'_>) -> Result<usize, ReferenceError>| {
            match catalog_year {
                Some(year) => writer.catalog_write(year, |transaction| work(transaction)),
                None => writer.write(source, |transaction| work(transaction)),
            }
            .map_err(|gated| match gated {
                Gated::Stale => ReferenceError::Superseded,
                Gated::Failed(error) => error,
            })
        };
    let record =
        |connection: &Transaction<'_>, outcome: RunOutcome, changed: usize, source: &str| {
            sync_state::record_run(
                connection,
                &lease.run_record(outcome, changed, source, app_infra::clock::now()),
            )
        };
    let index_hash = probes.hash(index_url).await?;
    if lease.is_cancelled() {
        return Err(ReferenceError::Cancelled);
    }
    let validator = stored.validator(index_url);
    if validator
        .as_ref()
        .is_some_and(|validator| validator.index_hash == index_hash)
    {
        let now = app_infra::clock::now();
        return write(
            None,
            &mut |transaction: &Transaction<'_>| -> Result<usize, ReferenceError> {
                if !sync_state::renew(transaction, key, now)? {
                    return Err(ReferenceError::Superseded);
                }
                record(transaction, RunOutcome::Unchanged, 0, index_url)?;
                Ok(0)
            },
        );
    }
    let known_hash = validator
        .as_ref()
        .map(|validator| validator.file_hash.as_str());
    // Files of a stored copy that is no longer trusted are read again.
    let no_files = KnownCourseFiles::new();
    let known_files = if validator.is_some() {
        &stored.files
    } else {
        &no_files
    };
    let (fetched, outcome) =
        match fetch(kind, index_url, scope, &index_hash, known_hash, known_files).await {
            // 2025 has no course catalog, and a new year starts with its
            // calendar. Stored rows stay, and nothing is read again until the
            // index changes.
            Err(SubscriptionError::NotPublished(_)) => {
                let nothing = TransportFetch {
                    value: None,
                    data_url: index_url.to_string(),
                    remote_hash: "unpublished".into(),
                };
                (nothing, Outcome::Unavailable)
            }
            fetched => (fetched?, Outcome::Complete),
        };
    if lease.is_cancelled() {
        return Err(ReferenceError::Cancelled);
    }
    let now = app_infra::clock::now();
    let mut next = Validator {
        index_url: index_url.to_string(),
        index_hash,
        file_hash: fetched.remote_hash.clone(),
        rows: validator.as_ref().map_or(0, |validator| validator.rows),
        data_url: fetched.data_url.clone(),
    };
    let Some(payload) = fetched.value.as_ref() else {
        // Only the index changed, or the year has no file: what is stored
        // is still current.
        if known_hash.is_none() && outcome == Outcome::Complete {
            return Err(ReferenceError::InvalidInput(
                "The reference source returned no data.".into(),
            ));
        }
        let encoded = next.encode();
        return write(None, &mut |transaction: &Transaction<'_>| {
            if next.rows > 0 && stored_rows(transaction, kind, scope)? == 0 {
                return Err(ReferenceError::Storage(
                    "Stored reference rows disappeared during the refresh.".into(),
                ));
            }
            sync_state::commit(
                transaction,
                key,
                Commit {
                    validator: Some(&encoded),
                    outcome,
                    message: None,
                },
                now,
            )?;
            record(transaction, RunOutcome::Unchanged, 0, &fetched.data_url)?;
            Ok(0)
        });
    };
    next.rows = payload.rows();
    let encoded = next.encode();
    write(
        Some(WorkspaceChangeSource::ReferencePull),
        &mut |transaction: &Transaction<'_>| -> Result<usize, ReferenceError> {
            let changed = payload.apply(transaction)?;
            sync_state::commit(
                transaction,
                key,
                Commit {
                    validator: Some(&encoded),
                    outcome: Outcome::Complete,
                    message: None,
                },
                now,
            )?;
            record(
                transaction,
                RunOutcome::Complete,
                changed,
                &fetched.data_url,
            )?;
            Ok(changed)
        },
    )
}

/// What is stored for one reference key when a read starts.
struct StoredFile {
    state: Option<KeyState>,
    /// Live rows the file published.
    rows: usize,
    /// For a course catalog, the stored copy of each of its files.
    files: KnownCourseFiles,
}

impl StoredFile {
    fn read(
        connection: &Connection,
        key: &Key,
        kind: &str,
        scope: FileScope,
    ) -> Result<Self, DataError> {
        Ok(Self {
            state: sync_state::get(connection, key)?,
            rows: stored_rows(connection, kind, scope)?,
            files: match (kind, scope.year()) {
                (COURSES_KIND, Some(year)) => {
                    app_local::store::known_course_files(connection, year)?
                }
                _ => KnownCourseFiles::new(),
            },
        })
    }

    /// The validator, when it was taken from this index and the file's rows
    /// are still stored: missing content beats validators.
    fn validator(&self, index_url: &str) -> Option<Validator> {
        self.state
            .as_ref()?
            .validator
            .as_deref()
            .and_then(Validator::parse)
            .filter(|validator| {
                validator.index_url == index_url && (validator.rows == 0 || self.rows > 0)
            })
    }
}

/// Live rows one reference file published; the campus map counts its units.
fn stored_rows(connection: &Connection, kind: &str, scope: FileScope) -> Result<usize, DataError> {
    let count = |sql: &str, year: Option<i32>| -> Result<usize, DataError> {
        let count: i64 = connection
            .query_row(sql, rusqlite::params_from_iter(year), |row| row.get(0))
            .map_err(DataError::from)?;
        Ok(usize::try_from(count).unwrap_or(0))
    };
    let year = match scope {
        FileScope::AcademicYear(year) | FileScope::AdmissionYear(year) => year,
        #[cfg(feature = "campus-map")]
        FileScope::Campus => return app_local::store::campus_map_units(connection),
        FileScope::Rooms => return app_local::store::room_table_rooms(connection),
        FileScope::Subjects => return count("SELECT COUNT(*) FROM subjects", None),
    };
    if kind == COURSES_KIND {
        return count(
            "SELECT COUNT(*) FROM offerings
             WHERE year=?1 AND missing_since IS NULL AND deleted_at IS NULL",
            Some(year),
        );
    }
    let sources: &[(&str, &str)] = match kind {
        "calendar" => &[("academic_calendar", "calendar")],
        "departments" => &[("departments", "cohort"), ("recommended_courses", "cohort")],
        "important-dates" => &[("important_dates", "important-date")],
        "exams" => &[("exams", "exam"), ("exams", "exam-week-class")],
        "class-schedules" => &[("class_schedules", "class-schedule")],
        _ => {
            return Err(DataError::InvalidInput(
                "unsupported subscription type".into(),
            ))
        }
    };
    let mut rows = 0;
    for (table, prefix) in sources {
        let count: i64 = connection
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM {table}
                     WHERE id LIKE ?1 AND missing_since IS NULL AND deleted_at IS NULL"
                ),
                [format!("{prefix}:{year}:%")],
                |row| row.get(0),
            )
            .map_err(DataError::from)?;
        rows += usize::try_from(count).unwrap_or(0);
    }
    Ok(rows)
}

fn error_kind(error: &ReferenceError) -> ReadFailure {
    match error {
        ReferenceError::Network(_) => ReadFailure::Network,
        ReferenceError::InvalidInput(_) | ReferenceError::Compatibility(_) => ReadFailure::Parse,
        ReferenceError::Storage(_) | ReferenceError::Conflict(_) => ReadFailure::Storage,
        ReferenceError::Cancelled => ReadFailure::Cancelled,
        ReferenceError::Superseded => ReadFailure::Superseded,
    }
}

#[cfg(test)]
#[path = "../tests/jobs__public__references.rs"]
mod tests;
