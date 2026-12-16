//! Reference files: what the person follows, when a file is due, and the
//! executor that reads one leased reference key: `{kind}/{year}` for a file
//! chosen by a year, `campus-map/v3` for the map, or `subjects/v1` for the
//! subject registry.

#[cfg(feature = "campus-map")]
use crate::campus_map::CampusMapFile;
use crate::rooms::RoomTableFile;
use crate::{
    data::{DataError, WorkspaceChangeSource},
    plan::{Gated, KeyEnd, Lease},
    subscriptions::{
        self, AcademicCalendar, ClassSchedules, CourseManifest, Departments, ImportantDates,
        KnownCourseFiles, PublishedExamFeed, ReferenceFetch, SubjectRegistry, SubscriptionClient,
        SubscriptionError,
    },
    sync_state::{self, Commit, Dataset, Due, Key, KeyState, Outcome, RunOutcome, Term},
};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, Transaction};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// The public Isct-Data index every reference subscription starts from.
pub(crate) const PUBLIC_INDEX: &str = "https://data.isctcomp.app/index.json";
/// Every reference dataset kind a subscription can follow.
pub const REFERENCE_KINDS: [&str; 5] = [
    "calendar",
    "departments",
    "important-dates",
    "exams",
    "class-schedules",
];
/// How long a cohort's study guide (`departments`) stays fresh. It is
/// published once per admission year and almost never corrected.
const DEPARTMENTS_TTL: chrono::Duration = chrono::Duration::days(365);
/// The campus map's kind. It is no subscription: Core always follows it
/// from the public index, and it is not among [`REFERENCE_KINDS`].
#[cfg(feature = "campus-map")]
pub(crate) const CAMPUS_MAP_KIND: &str = "campus-map";
/// The year's course catalog (`courses/{year}`), the finder's offerings.
/// Like the campus map it is no subscription: Core follows it from the
/// public index for the academic year being viewed (`d/8j3ytx`).
pub(crate) const COURSES_KIND: &str = "courses";
/// The subject registry (`subjects/v1`), from the public index
/// (`d/ty6xqz`).
pub(crate) const SUBJECTS_KIND: &str = "subjects";
pub(crate) const ROOMS_KIND: &str = "rooms";

/// What a reference file is chosen by: the second part of its key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileScope {
    /// The academic year of the term being viewed.
    AcademicYear(i32),
    /// The person's admission year: the study guide.
    AdmissionYear(i32),
    /// The whole campus, one file per format version (`v1`).
    #[cfg(feature = "campus-map")]
    Campus,
    /// The subject registry, the one format this app reads (`v1`).
    Subjects,
    Rooms,
}

impl FileScope {
    /// The key segment: the year, or the format version.
    fn segment(self) -> String {
        match self {
            Self::AcademicYear(year) | Self::AdmissionYear(year) => year.to_string(),
            #[cfg(feature = "campus-map")]
            Self::Campus => format!("v{}", crate::campus_map::FORMAT_VERSION),
            Self::Subjects => "v1".into(),
            Self::Rooms => format!("v{}", crate::rooms::FORMAT_VERSION),
        }
    }

    fn year(self) -> Option<i32> {
        match self {
            Self::AcademicYear(year) | Self::AdmissionYear(year) => Some(year),
            #[cfg(feature = "campus-map")]
            Self::Campus => None,
            Self::Subjects | Self::Rooms => None,
        }
    }
}

/// The scope of a kind chosen by a year: the study guide by the admission
/// year, everything else by the academic year.
pub(crate) fn year_scope(kind: &str, year: i32) -> FileScope {
    if kind == "departments" {
        FileScope::AdmissionYear(year)
    } else {
        FileScope::AcademicYear(year)
    }
}

/// A reference key's kind and scope; `None` for a key no reader knows.
pub(crate) fn parse_key(key: &str) -> Option<(String, FileScope)> {
    let (kind, segment) = key.rsplit_once('/')?;
    #[cfg(feature = "campus-map")]
    if kind == CAMPUS_MAP_KIND {
        return (segment == FileScope::Campus.segment())
            .then(|| (kind.to_string(), FileScope::Campus));
    }
    if kind == ROOMS_KIND {
        return (segment == FileScope::Rooms.segment())
            .then(|| (kind.to_string(), FileScope::Rooms));
    }
    if kind == SUBJECTS_KIND {
        return (segment == FileScope::Subjects.segment())
            .then(|| (kind.to_string(), FileScope::Subjects));
    }
    let year = segment.parse::<i32>().ok()?;
    (REFERENCE_KINDS.contains(&kind) || kind == COURSES_KIND)
        .then(|| (kind.to_string(), year_scope(kind, year)))
}

/// Reference keys read ahead of other background work and on cellular too:
/// the campus map, which the map buttons wait for.
pub(crate) fn raised(key: &Key) -> bool {
    #[cfg(feature = "campus-map")]
    {
        *key == reference_key(CAMPUS_MAP_KIND, FileScope::Campus)
    }
    #[cfg(not(feature = "campus-map"))]
    {
        let _ = key;
        false
    }
}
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

impl From<DataError> for ReferenceError {
    fn from(error: DataError) -> Self {
        match error {
            DataError::ExamUnavailable | DataError::CourseClash => {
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
            SubscriptionError::Validation(message) | SubscriptionError::NotPublished(message) => {
                Self::InvalidInput(message)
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
            Self::Rooms(file) => crate::data::put_room_table(transaction, file).map_err(Into::into),
            #[cfg(feature = "campus-map")]
            Self::CampusMap(file) => {
                crate::data::put_campus_map(transaction, &file.hash, &file.gz, file.units)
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

/// The reference files the person follows: every enabled kind for its
/// year (`subscription_year`), from its subscription's index; and from the
/// public index, always, the subject registry, the course catalog of the
/// academic year being viewed and the campus map.
pub(crate) fn followed(workspace: &Value) -> Vec<(String, FileScope, String)> {
    let followed = subscriptions(workspace)
        .into_iter()
        .filter_map(|subscription| {
            let key = subscription.key()?;
            let (_, scope) = parse_key(&key.key)?;
            let index_url = subscription_row(workspace, subscription.kind)
                .and_then(|row| row["url"].as_str())
                .and_then(normalized_index)
                .unwrap_or_else(|| PUBLIC_INDEX.to_string());
            Some((subscription.kind.to_string(), scope, index_url))
        });
    let public = |kind: &str, scope| (kind.to_string(), scope, PUBLIC_INDEX.to_string());
    let followed = followed
        .chain([
            public(SUBJECTS_KIND, FileScope::Subjects),
            public(ROOMS_KIND, FileScope::Rooms),
        ])
        .chain(
            academic_year(workspace)
                .map(|year| public(COURSES_KIND, FileScope::AcademicYear(year))),
        );
    #[cfg(feature = "campus-map")]
    let followed = followed.chain(std::iter::once(public(CAMPUS_MAP_KIND, FileScope::Campus)));
    followed.collect()
}

/// An HTTPS index URL without credentials or fragment.
fn normalized_index(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    Some(url.to_string())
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
        sync_state::ttl(key, Term::Current)
    };
    let due = match sync_state::due(stored.state.as_ref(), ttl, now) {
        Due::Fresh if stored.validator(index_url).is_none() => Due::Stale,
        due => due,
    };
    let stale_at = (due == Due::Fresh)
        .then(|| {
            stored
                .state
                .as_ref()
                .and_then(|state| state.fetched_at)
                .and_then(|fetched| sync_state::expires_at(fetched, ttl))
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
        return KeyEnd::failed("unsupported", index_url);
    };
    match read_scope(lease, &kind, scope, &index_url, probes).await {
        Ok(changed) => KeyEnd::Done { changed },
        Err(ReferenceError::Cancelled) => KeyEnd::Cancelled { source: index_url },
        Err(ReferenceError::Superseded) => KeyEnd::Stale,
        Err(error) => KeyEnd::failed(error_kind(&error), index_url),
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
    let record = |connection: &Transaction<'_>,
                  outcome: RunOutcome,
                  changed: usize,
                  source: &str,
                  error_kind: Option<&str>| {
        sync_state::record_run(
            connection,
            &lease.run_record(outcome, changed, source, error_kind, crate::clock::now()),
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
        let now = crate::clock::now();
        return write(
            None,
            &mut |transaction: &Transaction<'_>| -> Result<usize, ReferenceError> {
                if !sync_state::renew(transaction, key, now)? {
                    return Err(ReferenceError::Superseded);
                }
                record(transaction, RunOutcome::Unchanged, 0, index_url, None)?;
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
    let fetched = match fetch(kind, index_url, scope, &index_hash, known_hash, known_files).await {
        // Isct-Data has not published this year's file (2025 has no catalog; a
        // new year starts with its calendar). Stored rows stay and the read
        // counts as current until the index changes, so it neither fails nor
        // retries.
        Err(SubscriptionError::NotPublished(_)) => {
            let unpublished = Validator {
                index_url: index_url.to_string(),
                index_hash,
                file_hash: "unpublished".into(),
                rows: 0,
                data_url: index_url.to_string(),
            }
            .encode();
            return write(None, &mut |transaction: &Transaction<'_>| {
                sync_state::commit(
                    transaction,
                    key,
                    Commit {
                        validator: Some(&unpublished),
                        outcome: Outcome::Unavailable,
                        message: None,
                    },
                    crate::clock::now(),
                )?;
                record(transaction, RunOutcome::Unchanged, 0, index_url, None)?;
                Ok(0)
            });
        }
        fetched => fetched?,
    };
    if lease.is_cancelled() {
        return Err(ReferenceError::Cancelled);
    }
    let now = crate::clock::now();
    let mut next = Validator {
        index_url: index_url.to_string(),
        index_hash,
        file_hash: fetched.remote_hash.clone(),
        rows: validator.as_ref().map_or(0, |validator| validator.rows),
        data_url: fetched.data_url.clone(),
    };
    let Some(payload) = fetched.value.as_ref() else {
        // Only the index changed; the stored file is still current.
        if known_hash.is_none() {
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
                    outcome: Outcome::Complete,
                    message: None,
                },
                now,
            )?;
            record(
                transaction,
                RunOutcome::Unchanged,
                0,
                &fetched.data_url,
                None,
            )?;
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
                None,
            )?;
            Ok(changed)
        },
    )
}
/// What a stored reference file was checked against, kept as its
/// `dataset_state.validator`: the index it came from, that index's hash,
/// the file's own hash, how many rows the file had and the file's URL.
#[derive(Clone, Debug, PartialEq)]
struct Validator {
    index_url: String,
    index_hash: String,
    file_hash: String,
    rows: usize,
    data_url: String,
}

impl Validator {
    fn encode(&self) -> String {
        format!(
            "{}:{}:{}@{} {}",
            self.index_hash, self.file_hash, self.rows, self.index_url, self.data_url
        )
    }

    fn parse(raw: &str) -> Option<Self> {
        let (hashes, urls) = raw.split_once('@')?;
        let (index_url, data_url) = urls.split_once(' ')?;
        let mut parts = hashes.splitn(3, ':');
        Some(Self {
            index_hash: parts.next()?.into(),
            file_hash: parts.next()?.into(),
            rows: parts.next()?.parse().ok()?,
            index_url: index_url.into(),
            data_url: data_url.into(),
        })
    }
}

/// The file a reference key was last read from, for the Settings view's
/// link (`DataStore::freshness_from`).
pub(crate) fn source_of(state: &KeyState) -> Option<String> {
    (state.dataset == Dataset::Reference.name())
        .then(|| state.validator.as_deref().and_then(Validator::parse))
        .flatten()
        .map(|validator| validator.data_url)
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
                (COURSES_KIND, Some(year)) => crate::data::known_course_files(connection, year)?,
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

pub(crate) fn reference_key(kind: &str, scope: FileScope) -> Key {
    Key::new(Dataset::Reference, format!("{kind}/{}", scope.segment()))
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
        FileScope::Campus => return crate::data::campus_map_units(connection),
        FileScope::Rooms => return crate::data::room_table_rooms(connection),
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

/// The short `error_kind` code of a failed read; never the message.
fn error_kind(error: &ReferenceError) -> &'static str {
    match error {
        ReferenceError::Network(_) => "network",
        ReferenceError::InvalidInput(_) | ReferenceError::Compatibility(_) => "parse",
        ReferenceError::Storage(_) | ReferenceError::Conflict(_) => "storage",
        ReferenceError::Cancelled => "cancelled",
        ReferenceError::Superseded => "superseded",
    }
}

/// The year a kind's file is chosen by: the admission year for the study
/// guide (`departments`), never falling back to another cohort's
/// (`constraint/subscription-cohort-axes`); the academic year of the term
/// being viewed for everything else.
pub(crate) fn subscription_year(workspace: &Value, kind: &str) -> Option<i32> {
    if kind == "departments" {
        return workspace
            .pointer("/academicProfile/admissionYear")
            .and_then(Value::as_i64)
            .and_then(|year| i32::try_from(year).ok())
            .filter(|year| *year > 0);
    }
    academic_year(workspace)
}

/// The academic year of the term being viewed.
pub(crate) fn academic_year(workspace: &Value) -> Option<i32> {
    workspace["selectedTerm"]
        .as_str()
        .and_then(|term| term.get(..4))
        .and_then(|year| year.parse::<i32>().ok())
        .filter(|year| *year > 0)
}

/// One official dataset the person can follow: its year by
/// `subscription_year`, and whether its subscription is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Subscription {
    pub(crate) kind: &'static str,
    pub(crate) year: Option<i32>,
    pub(crate) enabled: bool,
}

impl Subscription {
    /// The freshness key it reads; `None` when off or without a year.
    pub(crate) fn key(self) -> Option<Key> {
        let year = self.year.filter(|_| self.enabled)?;
        Some(reference_key(self.kind, year_scope(self.kind, year)))
    }
}

/// Every [`REFERENCE_KINDS`] entry, in order, as the settings and every
/// reference refresh choose it.
pub(crate) fn subscriptions(workspace: &Value) -> Vec<Subscription> {
    REFERENCE_KINDS
        .iter()
        .map(|kind| Subscription {
            kind,
            year: subscription_year(workspace, kind),
            enabled: subscription_row(workspace, kind)
                .and_then(|row| row["enabled"].as_bool())
                .unwrap_or(true),
        })
        .collect()
}

/// The settings view of each subscription: its year, switch and addresses.
/// How its file was last read is the sync snapshot's `references` status.
pub(crate) fn subscription_views(workspace: &Value) -> Value {
    let mut views = serde_json::Map::new();
    for subscription in subscriptions(workspace) {
        let kind = subscription.kind;
        let row = subscription_row(workspace, kind);
        let fresh = subscription.year.and_then(|year| {
            workspace["freshness"].get(format!("{}/{kind}/{year}", Dataset::Reference.name()))
        });
        let url = row
            .and_then(|row| row["url"].as_str())
            .filter(|url| url.starts_with("https://"))
            .unwrap_or(PUBLIC_INDEX);
        let data_url = fresh.and_then(|fresh| fresh.get("source")).cloned();
        views.insert(
            kind.into(),
            json!({"year":subscription.year,"enabled":subscription.enabled,"url":url,"dataUrl":data_url}),
        );
    }
    Value::Object(views)
}

fn subscription_row<'a>(workspace: &'a Value, kind: &str) -> Option<&'a Value> {
    workspace["subscriptions"].as_array().and_then(|rows| {
        rows.iter().find(|row| {
            row["kind"].as_str() == Some(kind) && row.get("deletedAt").is_none_or(Value::is_null)
        })
    })
}

#[cfg(test)]
#[path = "tests/reference_refresh.rs"]
mod tests;
