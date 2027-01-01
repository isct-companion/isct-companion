//! Reference files: what the person follows, when a file is due, and the
//! executor that reads one leased reference key: `{kind}/{year}` for a file
//! chosen by a year, `campus-map/v3` for the map, or `subjects/v1` for the
//! subject registry.

use super::subscriptions::{Fetched, SubscriptionClient};
use crate::engine::Lease;
use crate::school::{CommitTo, KeyEnd, Landed, Unlanded};
use app_local::{
    ingest::subscriptions::{
        self, has_stored_rows, AcademicCalendar, ClassSchedules, CourseManifest, Departments,
        ImportantDates, PublishedExamFeed, SubjectRegistry, SubscriptionError,
    },
    store::{
        sync_state::{self, Commit},
        Connection, DataError, KnownCourseFiles, Transaction, WorkspaceChangeSource,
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
    /// The blocking storage worker stopped before finishing.
    #[error("{0}")]
    Stopped(String),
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
            ReferenceError::Stopped(_) => ErrorCode::Stopped,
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

/// A reference file as Core read it, ready to replace its rows.
#[derive(Clone, Debug)]
enum ReferenceFile {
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

impl ReferenceFile {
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
            .index_hash(index_url)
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
    now: DateTime<Utc>,
) -> Result<(Due, Option<DateTime<Utc>>), DataError> {
    let stored = StoredFile::read(connection, key, kind, scope)?;
    let ttl = if kind == "departments" {
        Some(DEPARTMENTS_TTL)
    } else {
        freshness::ttl(key, Term::Current)
    };
    let due = match freshness::due(stored.state.as_ref(), ttl, now) {
        Due::Fresh if stored.validator(PUBLIC_INDEX).is_none() => Due::Stale,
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
    read_from_index(lease, PUBLIC_INDEX, probes).await
}

/// [`read_reference`] from a given index: tests pin a published release.
pub(crate) async fn read_from_index(
    lease: &Lease,
    index_url: &str,
    probes: &IndexProbes,
) -> KeyEnd {
    let index_url = index_url.to_string();
    let Some((kind, scope)) = parse_key(&lease.key.key) else {
        return KeyEnd::failed(ReadFailure::Unsupported, index_url, "not an official data key");
    };
    let read = FileRead {
        lease,
        kind: &kind,
        scope,
        index_url: &index_url,
    };
    match read.run(probes).await {
        Ok(changed) => KeyEnd::Done { changed },
        Err(ReferenceError::Cancelled) => KeyEnd::Cancelled { source: index_url },
        Err(ReferenceError::Superseded) => KeyEnd::Stale,
        Err(error) => KeyEnd::failed(error_kind(&error), index_url, error),
    }
}

impl From<Unlanded<ReferenceError>> for ReferenceError {
    fn from(unlanded: Unlanded<ReferenceError>) -> Self {
        match unlanded {
            Unlanded::Stale => Self::Superseded,
            Unlanded::Failed(error) => error,
            Unlanded::Stopped(error) => Self::Stopped(error.to_string()),
        }
    }
}

/// The read of one leased key's file, `kind` for `scope`, from the index at
/// `index_url`. Its freshness, validator and failures are the sync engine's
/// (`dataset_state`); the person's subscription row only says whether the
/// kind is on (slotledger xwza19).
struct FileRead<'a> {
    lease: &'a Lease,
    kind: &'a str,
    scope: FileScope,
    index_url: &'a str,
}

impl FileRead<'_> {
    async fn run(&self, probes: &IndexProbes) -> Result<usize, ReferenceError> {
        let stored = self.stored().await?;
        let result = self.refresh(&stored, probes).await;
        // A cancel explains a failed read; one that landed stays landed.
        if result.is_err() && self.lease.is_cancelled() {
            return Err(ReferenceError::Cancelled);
        }
        result
    }

    async fn stored(&self) -> Result<StoredFile, ReferenceError> {
        let store = self.lease.store.clone();
        let key = self.lease.key.clone();
        let (kind, scope) = (self.kind.to_string(), self.scope);
        let read = tokio::task::spawn_blocking(move || {
            store.read(|connection| StoredFile::read(connection, &key, &kind, scope))
        });
        let stored = read
            .await
            .map_err(|error| ReferenceError::Stopped(error.to_string()))?;
        Ok(stored?)
    }

    /// Brings the stored file up to date. A matching validator only renews
    /// freshness when the file's rows are stored; a fetched file replaces its
    /// rows and is marked fresh in one transaction.
    async fn refresh(
        &self,
        stored: &StoredFile,
        probes: &IndexProbes,
    ) -> Result<usize, ReferenceError> {
        let index_hash = probes.hash(self.index_url).await?;
        self.check_cancelled()?;
        let known = stored.validator(self.index_url);
        if known
            .as_ref()
            .is_some_and(|known| known.index_hash == index_hash)
        {
            return self.renew().await;
        }

        let fetched = match self.fetch(&index_hash, known.as_ref(), stored).await {
            // 2025 has no course catalog, and a new year starts with its
            // calendar. Stored rows stay, and nothing is read again until the
            // index changes.
            Err(SubscriptionError::NotPublished(_)) => None,
            fetched => Some(fetched?),
        };
        self.check_cancelled()?;

        let mut next = Validator {
            index_url: self.index_url.to_string(),
            index_hash,
            file_hash: "unpublished".into(),
            rows: known.as_ref().map_or(0, |known| known.rows),
            data_url: self.index_url.to_string(),
        };
        let Some(fetched) = fetched else {
            return self.keep_rows(next, Outcome::Unavailable).await;
        };
        next.file_hash = fetched.remote_hash;
        next.data_url = fetched.data_url;
        match fetched.value {
            Some(file) => self.replace_rows(file, next).await,
            None if known.is_some() => self.keep_rows(next, Outcome::Complete).await,
            None => {
                Err(ReferenceError::InvalidInput("The reference source returned no data.".into()))
            }
        }
    }

    /// Downloads the file unless it still has the hash of the `known` one.
    async fn fetch(
        &self,
        index_hash: &str,
        known: Option<&Validator>,
        stored: &StoredFile,
    ) -> Result<Fetched<ReferenceFile>, SubscriptionError> {
        let client = SubscriptionClient::new()?;
        let index = client.open_index(self.index_url, Some(index_hash)).await?;
        let hash = known.map(|known| known.file_hash.as_str());
        Ok(match self.scope {
            FileScope::Rooms => index.rooms(hash).await?.map(ReferenceFile::Rooms),
            FileScope::Subjects => index.subjects(hash).await?.map(ReferenceFile::Subjects),
            #[cfg(feature = "campus-map")]
            FileScope::Campus => index.campus_map(hash).await?.map(ReferenceFile::CampusMap),
            FileScope::AdmissionYear(year) => index
                .departments(year, hash)
                .await?
                .map(ReferenceFile::Departments),
            FileScope::AcademicYear(year) => match self.kind {
                "calendar" => index
                    .calendar(year, hash)
                    .await?
                    .map(ReferenceFile::Calendar),
                "important-dates" => index
                    .important_dates(year, hash)
                    .await?
                    .map(ReferenceFile::ImportantDates),
                "exams" => index.exams(year, hash).await?.map(ReferenceFile::Exams),
                "class-schedules" => index
                    .class_schedules(year, hash)
                    .await?
                    .map(ReferenceFile::ClassSchedules),
                COURSES_KIND => {
                    // Files of a stored copy that is no longer trusted are
                    // read again.
                    let no_files = KnownCourseFiles::new();
                    let files = known.map_or(&no_files, |_| &stored.files);
                    index
                        .courses(year, hash, files)
                        .await?
                        .map(ReferenceFile::Courses)
                }
                _ => {
                    return Err(SubscriptionError::Validation(
                        "unsupported subscription type".into(),
                    ))
                }
            },
        })
    }

    /// The index has not changed since the file was read.
    async fn renew(&self) -> Result<usize, ReferenceError> {
        let now = app_infra::clock::now();
        let source = self.index_url.to_string();
        let landed = self
            .lease
            .land(self.commit_to(None), move |transaction, run| {
                if !sync_state::renew(transaction, &run.key, now)? {
                    return Err(ReferenceError::Superseded);
                }
                Ok(Landed {
                    outcome: RunOutcome::Unchanged,
                    changed: 0,
                    source,
                })
            });
        Ok(landed.await?)
    }

    /// Only the index changed, or the year has no file: what is stored is
    /// still current.
    async fn keep_rows(&self, next: Validator, outcome: Outcome) -> Result<usize, ReferenceError> {
        let now = app_infra::clock::now();
        let (kind, scope) = (self.kind.to_string(), self.scope);
        let landed = self
            .lease
            .land(self.commit_to(None), move |transaction, run| {
                if next.rows > 0 && !has_stored_rows(transaction, &kind, scope)? {
                    return Err(ReferenceError::Storage(
                        "Stored reference rows disappeared during the refresh.".into(),
                    ));
                }
                mark_read(transaction, &run.key, &next, outcome, now)?;
                Ok(Landed {
                    outcome: RunOutcome::Unchanged,
                    changed: 0,
                    source: next.data_url,
                })
            });
        Ok(landed.await?)
    }

    async fn replace_rows(
        &self,
        file: ReferenceFile,
        mut next: Validator,
    ) -> Result<usize, ReferenceError> {
        let now = app_infra::clock::now();
        next.rows = file.rows();
        let target = self.commit_to(Some(WorkspaceChangeSource::ReferencePull));
        let landed = self.lease.land(target, move |transaction, run| {
            let changed = file.apply(transaction)?;
            mark_read(transaction, &run.key, &next, Outcome::Complete, now)?;
            Ok(Landed {
                outcome: RunOutcome::Complete,
                changed,
                source: next.data_url,
            })
        });
        Ok(landed.await?)
    }

    /// A course file is a commit to its year's catalog, which shells hear
    /// as its own change.
    fn commit_to(&self, source: Option<WorkspaceChangeSource>) -> CommitTo {
        let year = self.scope.year().and_then(|year| u16::try_from(year).ok());
        match year {
            Some(year) if self.kind == COURSES_KIND => CommitTo::Catalog(year),
            _ => CommitTo::Workspace(source),
        }
    }

    fn check_cancelled(&self) -> Result<(), ReferenceError> {
        if self.lease.is_cancelled() {
            return Err(ReferenceError::Cancelled);
        }
        Ok(())
    }
}

/// Marks a key's file as read now, checked against `validator`.
fn mark_read(
    transaction: &Transaction<'_>,
    key: &Key,
    validator: &Validator,
    outcome: Outcome,
    now: DateTime<Utc>,
) -> Result<(), DataError> {
    let commit = Commit {
        validator: Some(&validator.encode()),
        outcome,
        message: None,
    };
    sync_state::commit(transaction, key, commit, now)
}

/// What is stored for one reference key when a read starts.
struct StoredFile {
    state: Option<KeyState>,
    /// Whether live rows the file published are stored.
    has_rows: bool,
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
            has_rows: has_stored_rows(connection, kind, scope)?,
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
                validator.index_url == index_url && (validator.rows == 0 || self.has_rows)
            })
    }
}

fn error_kind(error: &ReferenceError) -> ReadFailure {
    match error {
        ReferenceError::Network(_) => ReadFailure::Network,
        ReferenceError::InvalidInput(_) | ReferenceError::Compatibility(_) => ReadFailure::Parse,
        ReferenceError::Storage(_) | ReferenceError::Conflict(_) => ReadFailure::Storage,
        ReferenceError::Cancelled => ReadFailure::Cancelled,
        ReferenceError::Superseded => ReadFailure::Superseded,
        ReferenceError::Stopped(_) => ReadFailure::Stopped,
    }
}

#[cfg(test)]
#[path = "../tests/jobs__public__references.rs"]
mod tests;
