//! One course's structured syllabus, read when its page opens. Isct-Data
//! publishes a year's syllabi as about 1,200 small files, so no background
//! duty follows them: opening a course downloads the one file that holds it,
//! and the copy on this device answers until the published hash changes. The
//! list of hashes is checked at most once a day, the index before it
//! (`approach/subscription-polling`).
use super::references::ReferenceError;
use super::subscriptions::SubscriptionClient;
use app_local::ingest::subscriptions::SubscriptionError;
use app_local::store::{DataError, DataStore, SyllabusFile};
use app_rules::{
    freshness::reference::PUBLIC_INDEX,
    text::locale::ContentLanguage,
    views::syllabus::{syllabus, CourseSyllabus},
};
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;

/// How long the list of a year's files is used without asking again.
const LIST_TTL: Duration = Duration::hours(24);

/// The digits of an offering id that name its file, after its year's folder.
const FILE_DIGITS: usize = 8;

/// The syllabus of an offering in `language`. The catalog on this device says
/// which are unwritten; one it does not know of, or whose copy is not out yet,
/// is left to the school's page. Without the network, the last copy on this
/// device answers; there being none is the failure.
pub async fn read(
    store: &DataStore,
    offering: &str,
    language: ContentLanguage,
) -> Result<CourseSyllabus, ReferenceError> {
    if store.syllabus_unwritten(offering)? {
        return Ok(CourseSyllabus::Unwritten);
    }
    let now = app_infra::clock::now();
    let Some(file) = file(store, PUBLIC_INDEX, offering, now).await? else {
        return Ok(CourseSyllabus::SchoolPage);
    };
    let view = syllabus(&file, offering, language.code()).map_err(DataError::from)?;
    Ok(view.map_or(CourseSyllabus::SchoolPage, |view| {
        CourseSyllabus::Structured {
            syllabus: Box::new(view),
        }
    }))
}

/// The published file that holds an offering.
async fn file(
    store: &DataStore,
    index_url: &str,
    offering: &str,
    now: DateTime<Utc>,
) -> Result<Option<Value>, ReferenceError> {
    let (Some(year), Some(name)) = (
        offering.get(..4).and_then(|year| year.parse::<i32>().ok()),
        offering.get(..FILE_DIGITS),
    ) else {
        return Ok(None);
    };
    let source = format!("syllabus/{year}/courses/{name}.json");
    let client = SubscriptionClient::new()?;
    let mut list = List::read(store, &client, index_url, year, now, false).await?;
    loop {
        let Some(hash) = list.hash(name) else {
            return Ok(None);
        };
        let stored = store.syllabus_file(&source)?;
        if let Some(stored) = stored.as_ref().filter(|stored| stored.hash == hash) {
            return Ok(Some(stored.data.clone()));
        }
        match client.fetch_syllabus_file(index_url, &source, &hash).await {
            Ok(data) => {
                let file = SyllabusFile {
                    hash,
                    checked_at: now,
                    data,
                };
                store.put_syllabus_file(&source, &file)?;
                return Ok(Some(file.data));
            }
            // The file was published again since the list was read.
            Err(SubscriptionError::Validation(_)) if !list.checked_now => {
                list = List::read(store, &client, index_url, year, now, true).await?;
                if !list.checked_now {
                    return Ok(stored.map(|stored| stored.data));
                }
            }
            Err(error) => {
                return match stored {
                    Some(stored) => Ok(Some(stored.data)),
                    None => Err(error.into()),
                }
            }
        }
    }
}

/// A year's files and their hashes; empty for a year without syllabi.
struct List {
    data: Value,
    /// Read from the index during this call.
    checked_now: bool,
}

impl List {
    /// The stored list while it is fresh, unless `again`; else the published
    /// one, or the stored one when that cannot be read.
    async fn read(
        store: &DataStore,
        client: &SubscriptionClient,
        index_url: &str,
        year: i32,
        now: DateTime<Utc>,
        again: bool,
    ) -> Result<Self, ReferenceError> {
        let source = format!("syllabus/{year}/files.json");
        let stored = store.syllabus_file(&source)?;
        if let Some(stored) = stored
            .as_ref()
            .filter(|stored| !again && now - stored.checked_at < LIST_TTL)
        {
            return Ok(Self {
                data: stored.data.clone(),
                checked_now: false,
            });
        }
        let known = stored.as_ref().map(|stored| stored.hash.as_str());
        let (hash, data) = match client.fetch_syllabus_list(index_url, year, known).await {
            Ok(fetched) => (fetched.remote_hash, fetched.value),
            Err(SubscriptionError::NotPublished(_)) => (
                "unpublished".into(),
                Some(Value::Object(Default::default())),
            ),
            Err(error) => {
                return match stored {
                    Some(stored) => Ok(Self {
                        data: stored.data,
                        checked_now: false,
                    }),
                    None => Err(error.into()),
                }
            }
        };
        let data = data
            .or(stored.map(|stored| stored.data))
            .unwrap_or_default();
        let file = SyllabusFile {
            hash,
            checked_at: now,
            data,
        };
        store.put_syllabus_file(&source, &file)?;
        Ok(Self {
            data: file.data,
            checked_now: true,
        })
    }

    fn hash(&self, name: &str) -> Option<String> {
        self.data["files"][name].as_str().map(str::to_owned)
    }
}

#[cfg(test)]
#[path = "../tests/jobs__public__syllabus.rs"]
mod tests;
