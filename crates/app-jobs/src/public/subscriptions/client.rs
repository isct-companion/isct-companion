//! Isct-Data over HTTPS: the index, and the files it lists, each checked
//! against the hash the index declares for it.
use app_local::{
    ingest::subscriptions::{
        AcademicCalendar, ClassSchedules, CourseManifest, CourseManifestFile, Departments,
        ExamFeedKind, ImportantDates, PublishedExamFeed, SubjectRegistry, SubscriptionError,
    },
    store::{versioned::content_hash, KnownCourseFiles},
};
use app_rules::rooms::RoomTableFile;
#[cfg(feature = "campus-map")]
use app_rules::{
    campus_map::{CampusMapFile, MAX_COMPRESSED_BYTES},
    freshness::reference::CAMPUS_MAP_FORMAT,
};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const MAX_INDEX_BYTES: usize = 128 * 1024;
const MAX_DATA_BYTES: usize = 4 * 1024 * 1024;

// Index entries ignore keys they do not know, so publishing a new dataset
// kind does not break apps that predate it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcademicYearEntry {
    academic_calendar: IndexedSource,
    #[serde(default)]
    exams: Vec<IndexedSource>,
    #[serde(default)]
    exam_week_classes: Vec<IndexedSource>,
    #[serde(default)]
    important_dates: Option<IndexedSource>,
    #[serde(default)]
    class_schedules: Option<IndexedSource>,
    /// The year's course catalog, one file per group of offering units.
    #[serde(default)]
    courses: Vec<IndexedSource>,
    /// The year's structured syllabi: the list of their files, and the
    /// search files this app does not read.
    #[serde(default)]
    syllabus: Vec<IndexedSource>,
}

/// One admission year. Its `departments` entry (format 1) is for apps that
/// predate format 2; this app reads only `departmentsV2` (`approach/subscription-polling`).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdmissionYearEntry {
    #[serde(default)]
    departments_v2: Option<IndexedSource>,
}

#[derive(Clone, Debug, Deserialize)]
struct IndexedSource {
    source: String,
    hash: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubscriptionIndex {
    /// Every index has it: a document without it is not an index, which must
    /// not read as a year not published yet.
    academic_years: BTreeMap<String, AcademicYearEntry>,
    #[serde(default)]
    admission_years: BTreeMap<String, AdmissionYearEntry>,
    /// The subject registry by format version; this app reads only `"1"`.
    #[serde(default)]
    subjects: BTreeMap<String, IndexedSource>,
    #[serde(default)]
    rooms: BTreeMap<String, IndexedSource>,
    /// The campus map by format version; this app reads only `"3"`.
    #[cfg(feature = "campus-map")]
    #[serde(default)]
    campus_map: BTreeMap<String, IndexedSource>,
}

impl SubscriptionIndex {
    fn academic_year(&self, year: i32) -> Result<&AcademicYearEntry, SubscriptionError> {
        self.academic_years
            .get(&year.to_string())
            .ok_or(SubscriptionError::NotPublished("the academic year"))
    }
}

/// What an index lists under a key: the file, or `None` in `value` when it
/// still has the hash the caller knows.
#[derive(Clone, Debug)]
pub(crate) struct Fetched<T> {
    pub value: Option<T>,
    pub(crate) data_url: String,
    pub(crate) remote_hash: String,
}

impl<T> Fetched<T> {
    fn of(source: &IndexedSource, url: Url, value: Option<T>) -> Self {
        Self {
            value,
            data_url: url.into(),
            remote_hash: source.hash.clone(),
        }
    }

    pub(crate) fn map<U>(self, convert: impl FnOnce(T) -> U) -> Fetched<U> {
        Fetched {
            value: self.value.map(convert),
            data_url: self.data_url,
            remote_hash: self.remote_hash,
        }
    }
}

fn network_error(error: reqwest::Error) -> SubscriptionError {
    SubscriptionError::Network(error.to_string())
}

fn source_url(base: &Url, source: &IndexedSource) -> Result<Url, SubscriptionError> {
    https_url(
        base.join(&source.source)
            .map_err(|_| "invalid subscription source path")?
            .as_str(),
    )
}

/// One hash for a list of files (a year's exams, its course files): it
/// changes when a file is added, removed or changed.
fn manifest_hash<'a>(
    sources: impl IntoIterator<Item = &'a IndexedSource>,
) -> Result<String, SubscriptionError> {
    let sources = sources
        .into_iter()
        .map(|source| json!({ "source": source.source, "hash": source.hash }));
    Ok(content_hash(&Value::Array(sources.collect()))?)
}

fn sha256_hex(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

fn verified_json(raw: &str, expected: &str) -> Result<Value, SubscriptionError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|error| format!("invalid subscription JSON: {error}"))?;
    let actual = content_hash(&value)?;
    if actual != expected.to_ascii_lowercase() {
        return Err("subscription data does not match the hash declared by index.json".into());
    }
    Ok(value)
}

fn https_url(raw: &str) -> Result<Url, SubscriptionError> {
    let url = Url::parse(raw).map_err(|_| format!("invalid HTTPS URL: {raw}"))?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err(format!("invalid HTTPS URL: {raw}").into());
    }
    Ok(url)
}

fn exam_scope(path: &str, year: i32, kind: ExamFeedKind) -> Option<(String, String)> {
    let parts: Vec<_> = path.split('/').collect();
    if parts.len() != 3
        || parts[0] != kind.directory()
        || !matches!(parts[1], "undergraduate" | "graduate")
    {
        return None;
    }
    let stem = parts[2].strip_suffix(".json")?;
    let (raw_year, quarter) = stem.split_once('-')?;
    if raw_year.parse::<i32>().ok()? != year || !matches!(quarter, "1q" | "2q" | "3q" | "4q") {
        return None;
    }
    Some((parts[1].to_string(), quarter.to_string()))
}

pub(crate) struct SubscriptionClient {
    client: Client,
}

impl SubscriptionClient {
    pub(crate) fn new() -> Result<Self, SubscriptionError> {
        let client = app_infra::http::client_builder()
            .timeout(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()
            .map_err(network_error)?;
        Ok(Self { client })
    }

    /// Reads the single repository entry point. Its raw hash is
    /// used to skip dataset requests when no metadata changed.
    pub(crate) async fn index_hash(&self, index_url: &str) -> Result<String, SubscriptionError> {
        Ok(self.open_index(index_url, None).await?.hash)
    }

    async fn get(&self, url: Url, limit: usize) -> Result<String, SubscriptionError> {
        let bytes = self.get_bytes(url, limit, "application/json").await?;
        String::from_utf8(bytes).map_err(|_| "subscription response is not UTF-8".into())
    }

    /// The response body as bytes, at most `limit` of them, over HTTPS only.
    async fn get_bytes(
        &self,
        url: Url,
        limit: usize,
        accept: &str,
    ) -> Result<Vec<u8>, SubscriptionError> {
        let mut response = self
            .client
            .get(url.clone())
            .header("Accept", accept)
            .send()
            .await
            .map_err(network_error)?;
        if !response.status().is_success() {
            return Err(SubscriptionError::Network(format!(
                "subscription GET failed: {}",
                response.status()
            )));
        }
        if response.url().scheme() != "https" {
            return Err("subscription redirect left HTTPS".into());
        }
        if let Some(length) = response.content_length() {
            if length as usize > limit {
                return Err("subscription response exceeds the size limit".into());
            }
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network_error)? {
            if bytes.len().saturating_add(chunk.len()) > limit {
                return Err("subscription response exceeds the size limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    /// Reads the index at `index_url`. One other than `expected_hash` was
    /// published while the refresh ran, and is refused.
    pub(crate) async fn open_index<'a>(
        &'a self,
        index_url: &'a str,
        expected_hash: Option<&str>,
    ) -> Result<OpenIndex<'a>, SubscriptionError> {
        let base = https_url(index_url)?;
        let raw = self.get(base.clone(), MAX_INDEX_BYTES).await?;
        let hash = sha256_hex(raw.as_bytes());
        if expected_hash.is_some_and(|expected| hash != expected.to_ascii_lowercase()) {
            return Err("index.json changed while the refresh was running".into());
        }
        let entries = serde_json::from_str(&raw)
            .map_err(|error| format!("invalid subscription index: {error}"))?;
        Ok(OpenIndex {
            client: self,
            index_url,
            base,
            hash,
            entries,
        })
    }

    async fn download<T: serde::de::DeserializeOwned>(
        &self,
        url: Url,
        source: &IndexedSource,
    ) -> Result<T, SubscriptionError> {
        let raw = self.get(url, MAX_DATA_BYTES).await?;
        Ok(serde_json::from_value(verified_json(&raw, &source.hash)?)?)
    }

    /// One syllabus file, by its path beside the index and the hash the list
    /// gives it.
    pub(crate) async fn syllabus_file(
        &self,
        index_url: &str,
        source: &str,
        hash: &str,
    ) -> Result<Value, SubscriptionError> {
        let source = IndexedSource {
            source: source.into(),
            hash: hash.into(),
        };
        let url = source_url(&https_url(index_url)?, &source)?;
        self.download(url, &source).await
    }
}

/// An index as one read found it, and the files it lists. Each file is read
/// unless it still has the hash the caller knows.
pub(crate) struct OpenIndex<'a> {
    client: &'a SubscriptionClient,
    index_url: &'a str,
    base: Url,
    hash: String,
    entries: SubscriptionIndex,
}

impl OpenIndex<'_> {
    async fn file<T: serde::de::DeserializeOwned>(
        &self,
        source: &IndexedSource,
        known_hash: Option<&str>,
    ) -> Result<Fetched<T>, SubscriptionError> {
        let url = source_url(&self.base, source)?;
        let value = if known_hash == Some(source.hash.as_str()) {
            None
        } else {
            Some(self.client.download(url.clone(), source).await?)
        };
        Ok(Fetched::of(source, url, value))
    }

    /// What several files, or none, make together, under a hash of its own.
    fn joined<T>(&self, remote_hash: String, value: Option<T>) -> Fetched<T> {
        Fetched {
            value,
            data_url: self.index_url.to_string(),
            remote_hash,
        }
    }

    pub(crate) async fn calendar(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<AcademicCalendar>, SubscriptionError> {
        let source = &self.entries.academic_year(year)?.academic_calendar;
        self.file(source, known_hash).await
    }

    pub(crate) async fn departments(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<Departments>, SubscriptionError> {
        let source = self
            .entries
            .admission_years
            .get(&year.to_string())
            .and_then(|entry| entry.departments_v2.as_ref())
            .ok_or(SubscriptionError::NotPublished("the study guide"))?;
        self.file(source, known_hash).await
    }

    pub(crate) async fn important_dates(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<ImportantDates>, SubscriptionError> {
        let source = self
            .entries
            .academic_year(year)?
            .important_dates
            .as_ref()
            .ok_or(SubscriptionError::NotPublished("the important dates file"))?;
        self.file(source, known_hash).await
    }

    /// A year without published class schedules yields an empty feed, so
    /// rows of a withdrawn file are marked missing instead of lingering.
    pub(crate) async fn class_schedules(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<ClassSchedules>, SubscriptionError> {
        if let Some(source) = &self.entries.academic_year(year)?.class_schedules {
            return self.file(source, known_hash).await;
        }
        let remote_hash = content_hash(&json!({"classSchedules": null, "year": year}))?;
        let nothing = ClassSchedules {
            schema_version: 1,
            academic_year: year,
            timezone: "Asia/Tokyo".into(),
            source: Vec::new(),
            entries: Vec::new(),
        };
        let changed = known_hash != Some(remote_hash.as_str());
        Ok(self.joined(remote_hash, changed.then_some(nothing)))
    }

    /// The campus map of format 3: its `.gz` bytes, checked against the
    /// index hash (which covers those bytes) and unpacked and parsed before
    /// anything is stored. An index without format 3, a bad hash or a file
    /// of another format fails the read and keeps the stored copy.
    #[cfg(feature = "campus-map")]
    pub(crate) async fn campus_map(
        &self,
        known_hash: Option<&str>,
    ) -> Result<Fetched<CampusMapFile>, SubscriptionError> {
        let source = self
            .entries
            .campus_map
            .get(&CAMPUS_MAP_FORMAT.to_string())
            .ok_or("the required campus map format is not published in this index")?;
        let url = source_url(&self.base, source)?;
        if known_hash == Some(source.hash.as_str()) {
            return Ok(Fetched::of(source, url, None));
        }
        let bytes = self
            .client
            .get_bytes(url.clone(), MAX_COMPRESSED_BYTES, "application/gzip")
            .await?;
        if sha256_hex(&bytes) != source.hash.to_ascii_lowercase() {
            return Err("the campus map does not match the hash declared by index.json".into());
        }
        let file = CampusMapFile::read(bytes, source.hash.clone())
            .map_err(|error| SubscriptionError::Validation(error.to_string()))?;
        Ok(Fetched::of(source, url, Some(file)))
    }

    /// The subject registry of format 1.
    pub(crate) async fn subjects(
        &self,
        known_hash: Option<&str>,
    ) -> Result<Fetched<SubjectRegistry>, SubscriptionError> {
        let source = self
            .entries
            .subjects
            .get("1")
            .ok_or("the subject registry of format 1 is not published in this index")?;
        self.file(source, known_hash).await
    }

    pub(crate) async fn rooms(
        &self,
        known_hash: Option<&str>,
    ) -> Result<Fetched<RoomTableFile>, SubscriptionError> {
        let source = self
            .entries
            .rooms
            .get(&app_rules::rooms::FORMAT_VERSION.to_string())
            .ok_or("room table unavailable")?;
        self.file(source, known_hash).await
    }

    /// The list of a year's syllabus files (`syllabus/{year}/files.json`),
    /// each with its hash.
    pub(crate) async fn syllabus_list(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<Value>, SubscriptionError> {
        let list = format!("syllabus/{year}/files.json");
        let source = self
            .entries
            .academic_year(year)?
            .syllabus
            .iter()
            .find(|source| source.source == list)
            .ok_or(SubscriptionError::NotPublished("the syllabus list"))?;
        self.file(source, known_hash).await
    }

    /// The year's course catalog. Its hash covers the list of files and
    /// their hashes; when that changed, only files whose hash differs from
    /// the stored copy (`known_files`) are downloaded. A year without
    /// courses in the index has none to read.
    pub(crate) async fn courses(
        &self,
        year: i32,
        known_hash: Option<&str>,
        known_files: &KnownCourseFiles,
    ) -> Result<Fetched<CourseManifest>, SubscriptionError> {
        let sources = &self.entries.academic_year(year)?.courses;
        if sources.is_empty() {
            return Err(SubscriptionError::NotPublished("the course catalog"));
        }
        let remote_hash = manifest_hash(sources)?;
        if known_hash == Some(remote_hash.as_str()) {
            return Ok(self.joined(remote_hash, None));
        }

        let mut files = Vec::new();
        for source in sources {
            let stored = known_files
                .get(&source.source)
                .filter(|(hash, _)| *hash == source.hash);
            let file = match stored {
                Some(_) => None,
                None => {
                    let url = source_url(&self.base, source)?;
                    Some(self.client.download(url, source).await?)
                }
            };
            files.push(CourseManifestFile {
                source: source.source.clone(),
                hash: source.hash.clone(),
                stored_rows: stored.map_or(0, |(_, rows)| *rows),
                file,
            });
        }
        let manifest = CourseManifest { academic_year: year, files };
        Ok(self.joined(remote_hash, Some(manifest)))
    }

    /// The year's exam feeds. Class rows share the exam subscription; with
    /// none published the combined hash equals the exams-only hash older apps
    /// stored.
    pub(crate) async fn exams(
        &self,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<Fetched<Vec<PublishedExamFeed>>, SubscriptionError> {
        let entry = self.entries.academic_year(year)?;
        let remote_hash = manifest_hash(entry.exams.iter().chain(&entry.exam_week_classes))?;
        if known_hash == Some(remote_hash.as_str()) {
            return Ok(self.joined(remote_hash, None));
        }

        let mut feeds = Vec::new();
        for (kind, sources) in [
            (ExamFeedKind::Exams, &entry.exams),
            (ExamFeedKind::ExamWeekClasses, &entry.exam_week_classes),
        ] {
            for source in sources {
                feeds.push(self.exam_feed(year, kind, source).await?);
            }
        }
        Ok(self.joined(remote_hash, Some(feeds)))
    }

    async fn exam_feed(
        &self,
        year: i32,
        kind: ExamFeedKind,
        source: &IndexedSource,
    ) -> Result<PublishedExamFeed, SubscriptionError> {
        let (level, quarter) = exam_scope(&source.source, year, kind)
            .ok_or_else(|| format!("invalid exam path in subscription index: {}", source.source))?;
        let url = source_url(&self.base, source)?;
        let feed = self.client.download(url.clone(), source).await?;
        Ok(PublishedExamFeed {
            kind,
            level,
            quarter,
            url: url.into(),
            feed,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/jobs__public__subscriptions__client.rs"]
mod tests;
