//! An offering of the course catalog.
use super::{CreditSplit, InstructionLanguage, Quarter, SyncMeta};
use crate::text::locale::Localized;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// One line of an offering's schedule, as the syllabus prints it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ScheduleEntry {
    Weekly {
        day: u8,
        periods: (u8, u8),
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room: Option<Localized>,
    },
    Intensive(UntimedEntry),
    Seminar(UntimedEntry),
    Internship(UntimedEntry),
    OnDemand(UntimedEntry),
    Tba(UntimedEntry),
    RegistrationOnly(UntimedEntry),
}

/// What the syllabus says of an arrangement that is not weekly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UntimedEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<(u8, u8)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Localized>,
    /// The arrangement in the syllabus' words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The class kinds of an offering, and how it is given (`face-to-face`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfferingFormat {
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
}

contract!(ClassFormat { pub kinds: Vec<String>, });

/// An offering of the catalog. A field an earlier version did not store is
/// optional.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offering {
    #[serde(flatten)]
    pub meta: SyncMeta,
    pub year: i32,
    pub quarters: Vec<Quarter>,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_code: Option<String>,
    /// The offering units that list it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<Vec<String>>,
    pub title: Localized,
    pub instructors: Vec<Localized>,
    pub instruction_language: InstructionLanguage,
    pub format: OfferingFormat,
    pub credits: CreditSplit,
    pub schedule: Vec<ScheduleEntry>,
    pub intensive: bool,
    pub syllabus_url: String,
    /// Whether the school has written its syllabus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syllabus_written: Option<bool>,
    /// The course file that lists it (`undergraduate-7`): none for an offering
    /// an earlier version read from 教務.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_since: Option<String>,
}
