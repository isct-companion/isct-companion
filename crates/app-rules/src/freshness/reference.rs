//! The keys of Isct-Data's files, `{kind}/{year}` for a file chosen by a year
//! and `{kind}/v{version}` for one the whole campus shares: which of them the person
//! follows, and from which index.
use crate::freshness::{Dataset, Key, KeyState};
use crate::rooms;
use serde_json::{json, Value};

/// The campus map's file format, and its key's segment.
#[cfg(feature = "campus-map")]
pub const CAMPUS_MAP_FORMAT: u32 = 3;

/// The public Isct-Data index every reference subscription starts from.
pub const PUBLIC_INDEX: &str = "https://data.isctcomp.app/index.json";
/// Where builds up to 1.4.2 read it, and what they stored with a
/// subscription. It is read as [`PUBLIC_INDEX`] each time, not rewritten once:
/// a synced device still on such a build can store it again.
const FORMER_PUBLIC_INDEX: &str =
    "https://raw.githubusercontent.com/isct-companion/Isct-Data/main/index.json";

/// Every reference dataset kind a subscription can follow.
pub const REFERENCE_KINDS: [&str; 5] = [
    "calendar",
    "departments",
    "important-dates",
    "exams",
    "class-schedules",
];

/// The campus map's kind. It is no subscription: Core always follows it
/// from the public index, and it is not among [`REFERENCE_KINDS`].
#[cfg(feature = "campus-map")]
pub(crate) const CAMPUS_MAP_KIND: &str = "campus-map";

/// The year's course catalog (`courses/{year}`), the finder's offerings.
/// Like the campus map it is no subscription: Core follows it from the
/// public index for the academic year being viewed (`d/8j3ytx`).
pub const COURSES_KIND: &str = "courses";

/// The subject registry (`subjects/v1`), from the public index
/// (`d/ty6xqz`).
pub const SUBJECTS_KIND: &str = "subjects";

pub(crate) const ROOMS_KIND: &str = "rooms";

/// What a reference file is chosen by: the second part of its key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileScope {
    /// The academic year of the term being viewed.
    AcademicYear(i32),
    /// The person's admission year: the study guide.
    AdmissionYear(i32),
    /// The whole campus, one file per map format version.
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
            Self::Campus => format!("v{CAMPUS_MAP_FORMAT}"),
            Self::Subjects => "v1".into(),
            Self::Rooms => format!("v{}", rooms::FORMAT_VERSION),
        }
    }

    pub fn year(self) -> Option<i32> {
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
pub fn year_scope(kind: &str, year: i32) -> FileScope {
    if kind == "departments" {
        FileScope::AdmissionYear(year)
    } else {
        FileScope::AcademicYear(year)
    }
}

/// A reference key's kind and scope; `None` for a key no reader knows.
pub fn parse_key(key: &str) -> Option<(String, FileScope)> {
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
pub fn raised(key: &Key) -> bool {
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

/// The reference files the person follows: every enabled kind for its
/// year (`subscription_year`), from its subscription's index; and from the
/// public index, always, the subject registry, the course catalog of the
/// academic year being viewed and the campus map.
pub fn followed(workspace: &Value) -> Vec<(String, FileScope, String)> {
    let followed = subscriptions(workspace)
        .into_iter()
        .filter_map(|subscription| {
            let key = subscription.key()?;
            let (_, scope) = parse_key(&key.key)?;
            let index_url = subscription_index(subscription_row(workspace, subscription.kind));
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

/// Read old or malformed synced rows as the public index. New edits must
/// pass `normalized_index` before reaching storage.
pub fn subscription_index(row: Option<&Value>) -> String {
    row.and_then(|row| row["url"].as_str())
        .and_then(normalized_index)
        .unwrap_or_else(|| PUBLIC_INDEX.to_string())
}

/// An HTTPS index URL without credentials or fragment.
pub fn normalized_index(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_fragment(None);
    Some(if url.as_str() == FORMER_PUBLIC_INDEX {
        PUBLIC_INDEX.to_owned()
    } else {
        url.into()
    })
}

/// The public part of a validated index or file address. Query strings
/// belong to the request, never to diagnostics or restore descriptions.
pub fn visible_url(url: &str) -> &str {
    url.split_once(['?', '#']).map_or(url, |(base, _)| base)
}

/// What a stored reference file was checked against, kept as its
/// `dataset_state.validator`: the index it came from, that index's hash,
/// the file's own hash, how many rows the file had and the file's URL.
#[derive(Clone, Debug, PartialEq)]
pub struct Validator {
    pub index_url: String,
    pub index_hash: String,
    pub file_hash: String,
    pub rows: usize,
    pub data_url: String,
}

impl Validator {
    pub fn encode(&self) -> String {
        format!(
            "{}:{}:{}@{} {}",
            self.index_hash, self.file_hash, self.rows, self.index_url, self.data_url
        )
    }

    pub fn parse(raw: &str) -> Option<Self> {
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
/// link (`freshness::records`).
pub(crate) fn source_of(state: &KeyState) -> Option<String> {
    (state.dataset == Dataset::Reference.name())
        .then(|| state.validator.as_deref().and_then(Validator::parse))
        .flatten()
        .map(|validator| validator.data_url)
}

pub fn reference_key(kind: &str, scope: FileScope) -> Key {
    Key::new(Dataset::Reference, format!("{kind}/{}", scope.segment()))
}

/// The year a kind's file is chosen by: the admission year for the study
/// guide (`departments`), never falling back to another cohort's
/// (`approach/subscription-polling`); the academic year of the term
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
pub struct Subscription {
    pub kind: &'static str,
    pub year: Option<i32>,
    pub enabled: bool,
}

impl Subscription {
    /// The freshness key it reads; `None` when off or without a year.
    pub fn key(self) -> Option<Key> {
        let year = self.year.filter(|_| self.enabled)?;
        Some(reference_key(self.kind, year_scope(self.kind, year)))
    }
}

/// Every [`REFERENCE_KINDS`] entry, in order, as the settings and every
/// reference refresh choose it.
pub fn subscriptions(workspace: &Value) -> Vec<Subscription> {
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
pub fn subscription_views(workspace: &Value) -> Value {
    let mut views = serde_json::Map::new();
    for subscription in subscriptions(workspace) {
        let kind = subscription.kind;
        let fresh = subscription.year.and_then(|year| {
            workspace["freshness"].get(format!("{}/{kind}/{year}", Dataset::Reference.name()))
        });
        let url = subscription_index(subscription_row(workspace, kind));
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
