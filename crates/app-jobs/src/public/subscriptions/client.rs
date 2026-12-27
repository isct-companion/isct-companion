use app_local::{
    ingest::subscriptions::{
        AcademicCalendar, ClassSchedules, CourseManifest, CourseManifestFile, Departments,
        ExamFeedKind, ImportantDates, PublishedExamFeed, SubjectRegistry, SubscriptionError,
    },
    store::{versioned::content_hash, KnownCourseFiles},
};
use app_rules::rooms::RoomTableFile;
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

#[derive(Clone, Debug)]
pub(crate) struct ReferenceFetch<T> {
    pub value: Option<T>,
    pub(crate) data_url: String,
    pub(crate) remote_hash: String,
}

impl<T> ReferenceFetch<T> {
    fn from_source(url: Url, source: &IndexedSource, value: Option<T>) -> Self {
        Self {
            value,
            data_url: url.to_string(),
            remote_hash: source.hash.clone(),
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
fn manifest_hash(sources: &[IndexedSource]) -> Result<String, SubscriptionError> {
    content_hash(&Value::Array(
        sources
            .iter()
            .map(|source| json!({ "source": source.source, "hash": source.hash }))
            .collect(),
    ))
    .map_err(SubscriptionError::from)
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
    pub(crate) async fn probe_index_source(
        &self,
        index_url: &str,
    ) -> Result<String, SubscriptionError> {
        let (_, _, hash) = self.fetch_index(index_url, None).await?;
        Ok(hash)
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

    async fn fetch_index(
        &self,
        index_url: &str,
        expected_hash: Option<&str>,
    ) -> Result<(Url, SubscriptionIndex, String), SubscriptionError> {
        let base = https_url(index_url)?;
        let raw = self.get(base.clone(), MAX_INDEX_BYTES).await?;
        let actual = data_encoding::HEXLOWER.encode(&Sha256::digest(raw.as_bytes()));
        if let Some(expected) = expected_hash {
            if actual != expected.to_ascii_lowercase() {
                return Err("index.json changed while the refresh was running".into());
            }
        }
        let index = serde_json::from_str(&raw)
            .map_err(|error| format!("invalid subscription index: {error}"))?;
        Ok((base, index, actual))
    }

    async fn download_indexed<T: serde::de::DeserializeOwned>(
        &self,
        url: Url,
        source: &IndexedSource,
    ) -> Result<T, SubscriptionError> {
        let raw = self.get(url, MAX_DATA_BYTES).await?;
        Ok(serde_json::from_value(verified_json(&raw, &source.hash)?)?)
    }

    async fn fetch_indexed<T: serde::de::DeserializeOwned>(
        &self,
        base: &Url,
        source: &IndexedSource,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<T>, SubscriptionError> {
        let url = source_url(base, source)?;
        let value = if known_hash == Some(source.hash.as_str()) {
            None
        } else {
            Some(self.download_indexed(url.clone(), source).await?)
        };
        Ok(ReferenceFetch::from_source(url, source, value))
    }

    pub(crate) async fn fetch_calendar(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<AcademicCalendar>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = &index.academic_year(year)?.academic_calendar;
        self.fetch_indexed(&base, source, known_hash).await
    }
    pub(crate) async fn fetch_departments(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<Departments>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = index
            .admission_years
            .get(&year.to_string())
            .and_then(|entry| entry.departments_v2.as_ref())
            .ok_or(SubscriptionError::NotPublished("the study guide"))?;
        self.fetch_indexed(&base, source, known_hash).await
    }
    pub(crate) async fn fetch_important_dates(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<ImportantDates>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = index
            .academic_year(year)?
            .important_dates
            .as_ref()
            .ok_or(SubscriptionError::NotPublished("the important dates file"))?;
        self.fetch_indexed(&base, source, known_hash).await
    }

    /// A year without published class schedules yields an empty feed, so
    /// rows of a withdrawn file are marked missing instead of lingering.
    pub(crate) async fn fetch_class_schedules(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<ClassSchedules>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let Some(source) = index.academic_year(year)?.class_schedules.as_ref() else {
            let remote_hash = content_hash(&json!({"classSchedules": null, "year": year}))?;
            return Ok(ReferenceFetch {
                value: (known_hash != Some(remote_hash.as_str())).then(|| ClassSchedules {
                    schema_version: 1,
                    academic_year: year,
                    timezone: "Asia/Tokyo".into(),
                    source: Vec::new(),
                    entries: Vec::new(),
                }),
                data_url: index_url.to_string(),
                remote_hash,
            });
        };
        self.fetch_indexed(&base, source, known_hash).await
    }

    /// The campus map of format 3: its `.gz` bytes, checked against the
    /// index hash (which covers those bytes) and unpacked and parsed before
    /// anything is stored. An index without format 3, a bad hash or a file
    /// of another format fails the read and keeps the stored copy.
    #[cfg(feature = "campus-map")]
    pub(crate) async fn fetch_campus_map(
        &self,
        index_url: &str,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<app_rules::campus_map::CampusMapFile>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = index
            .campus_map
            .get(&app_rules::freshness::reference::CAMPUS_MAP_FORMAT.to_string())
            .ok_or("the required campus map format is not published in this index")?;
        let url = source_url(&base, source)?;
        if known_hash == Some(source.hash.as_str()) {
            return Ok(ReferenceFetch::from_source(url, source, None));
        }
        let bytes = self
            .get_bytes(
                url.clone(),
                app_rules::campus_map::MAX_COMPRESSED_BYTES,
                "application/gzip",
            )
            .await?;
        let actual = data_encoding::HEXLOWER.encode(&Sha256::digest(&bytes));
        if actual != source.hash.to_ascii_lowercase() {
            return Err("the campus map does not match the hash declared by index.json".into());
        }
        let file = app_rules::campus_map::CampusMapFile::read(bytes, source.hash.clone())
            .map_err(|error| SubscriptionError::Validation(error.to_string()))?;
        Ok(ReferenceFetch::from_source(url, source, Some(file)))
    }

    /// The subject registry of format 1.
    pub(crate) async fn fetch_subjects(
        &self,
        index_url: &str,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<SubjectRegistry>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = index
            .subjects
            .get("1")
            .ok_or("the subject registry of format 1 is not published in this index")?;
        self.fetch_indexed(&base, source, known_hash).await
    }
    pub(crate) async fn fetch_rooms(
        &self,
        index_url: &str,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<RoomTableFile>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let source = index
            .rooms
            .get(&app_rules::rooms::FORMAT_VERSION.to_string())
            .ok_or("room table unavailable")?;
        self.fetch_indexed(&base, source, known_hash).await
    }

    /// The list of a year's syllabus files (`syllabus/{year}/files.json`),
    /// each with its hash.
    pub(crate) async fn fetch_syllabus_list(
        &self,
        index_url: &str,
        year: i32,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<Value>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, None).await?;
        let list = format!("syllabus/{year}/files.json");
        let source = index
            .academic_year(year)?
            .syllabus
            .iter()
            .find(|source| source.source == list)
            .ok_or(SubscriptionError::NotPublished("the syllabus list"))?;
        self.fetch_indexed(&base, source, known_hash).await
    }

    /// One syllabus file, by its path beside the index and the hash the list
    /// gives it.
    pub(crate) async fn fetch_syllabus_file(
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
        self.download_indexed(url, &source).await
    }

    /// The year's course catalog. Its hash covers the list of files and
    /// their hashes; when that changed, only files whose hash differs from
    /// the stored copy (`known_files`) are downloaded. A year without
    /// courses in the index has none to read.
    pub(crate) async fn fetch_courses(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
        known_files: &KnownCourseFiles,
    ) -> Result<ReferenceFetch<CourseManifest>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let sources = &index.academic_year(year)?.courses;
        if sources.is_empty() {
            return Err(SubscriptionError::NotPublished("the course catalog"));
        }
        let remote_hash = manifest_hash(sources)?;
        let fetch = |value| ReferenceFetch {
            value,
            data_url: index_url.to_string(),
            remote_hash: remote_hash.clone(),
        };
        if known_hash == Some(remote_hash.as_str()) {
            return Ok(fetch(None));
        }
        let mut files = Vec::new();
        for source in sources {
            let stored = known_files
                .get(&source.source)
                .filter(|(hash, _)| *hash == source.hash);
            let file = match stored {
                Some(_) => None,
                None => {
                    let url = source_url(&base, source)?;
                    Some(self.download_indexed(url, source).await?)
                }
            };
            files.push(CourseManifestFile {
                source: source.source.clone(),
                hash: source.hash.clone(),
                stored_rows: stored.map_or(0, |(_, rows)| *rows),
                file,
            });
        }
        Ok(fetch(Some(CourseManifest {
            academic_year: year,
            files,
        })))
    }

    pub(crate) async fn fetch_exams(
        &self,
        index_url: &str,
        year: i32,
        expected_index_hash: Option<&str>,
        known_hash: Option<&str>,
    ) -> Result<ReferenceFetch<Vec<PublishedExamFeed>>, SubscriptionError> {
        let (base, index, _) = self.fetch_index(index_url, expected_index_hash).await?;
        let entry = index.academic_year(year)?;
        // Class rows share the exam subscription; with none published the
        // combined hash equals the exams-only hash older apps stored.
        let selected: Vec<_> = entry
            .exams
            .iter()
            .map(|source| (ExamFeedKind::Exams, source))
            .chain(
                entry
                    .exam_week_classes
                    .iter()
                    .map(|source| (ExamFeedKind::ExamWeekClasses, source)),
            )
            .collect();
        let sources: Vec<_> = selected
            .iter()
            .map(|(_, source)| (*source).clone())
            .collect();
        let remote_hash = manifest_hash(&sources)?;
        if known_hash == Some(remote_hash.as_str()) {
            return Ok(ReferenceFetch {
                value: None,
                data_url: index_url.to_string(),
                remote_hash,
            });
        }
        let mut feeds = Vec::new();
        for (kind, source) in selected {
            let (level, quarter) = exam_scope(&source.source, year, kind).ok_or_else(|| {
                format!("invalid exam path in subscription index: {}", source.source)
            })?;
            let url = source_url(&base, source)?;
            let feed = self.download_indexed(url.clone(), source).await?;
            feeds.push(PublishedExamFeed {
                kind,
                level,
                quarter,
                url: url.to_string(),
                feed,
            });
        }
        Ok(ReferenceFetch {
            value: Some(feeds),
            data_url: index_url.to_string(),
            remote_hash,
        })
    }
}

#[cfg(test)]
#[path = "../../tests/jobs__public__subscriptions__client.rs"]
mod tests;
