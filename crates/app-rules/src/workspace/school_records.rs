//! The school's records no shell contract names, as the store keeps them: what
//! 教務Web lists about the student, and the LMS's courses.
//!
//! A field a page may leave out is optional and left out again; one its reader
//! always gives, as `null` when there is nothing, is written as `null`.
use crate::text::locale::Localized;
use crate::workspace::contracts::{CreditSplit, SourceRef, SyncMeta};
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::str::FromStr;

macro_rules! record {
    ($(#[$extra:meta])* $name:ident { $($body:tt)* }) => {
        $(#[$extra])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name { $($body)* }
    };
}

record!(
    /// Where a school record comes from, and whether the school still lists it.
    SchoolOrigin {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub source: Option<SourceRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub source_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub last_seen_at: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub missing_since: Option<String>,
    }
);

record!(
    /// The state of the course registration as a whole.
    RegistrationState {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub state: String,
        pub raw: String,
        #[serde(default)]
        pub saved_at: Option<String>,
    }
);

record!(
    /// One row of the results. Undergraduate and graduate pages give different
    /// fields, all as printed but `effective_credits`.
    Grade {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub category: Localized,
        pub title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub instructor: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub recommended: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub credits: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub effective_credits: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub result: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub quarter: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub completed: Option<String>,
    }
);

record!(
    /// One cell of the graduation requirement tables.
    RequirementProgress {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub table: u32,
        pub category: String,
        pub label: String,
        pub value: String,
    }
);

record!(
    /// One row of the GPA-by-term table, cell by cell.
    GpaByTerm {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub cells: Vec<String>,
    }
);

record!(
    /// A course the student registered, or declared with the credits it counts
    /// for (`kind` is `declared`). The two pages give different fields.
    Registration {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub offering_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub instructor: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub schedule: Option<Vec<RegistrationSlot>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub requirement: Option<RegistrationRequirement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub course_state: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub declared_only: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub credits: Option<CreditSplit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub unit: Option<String>,
        /// The total the page states for the course's category.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub unit_total: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub quarters: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub effective_credits: Option<f64>,
        /// The quarters (`3Q`) a later page no longer listed the course in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub inactive_quarters: Option<Vec<String>>,
    }
);

record!(
    /// One line of a registered course's times: a weekly slot, or the line as
    /// printed (`raw`) when it is none.
    RegistrationSlot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub quarter: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub day: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub periods: Option<Vec<u64>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub room: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub raw: Option<String>,
    }
);

record!(
    /// The requirement mark of a registered course, or the text it was printed
    /// as (`raw`).
    RegistrationRequirement {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub category: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub mark: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub raw: Option<String>,
    }
);

record!(
    /// A course of the LMS's enrolment list.
    LmsCourseRecord {
        #[serde(flatten)]
        pub meta: SyncMeta,
        #[serde(flatten)]
        pub origin: SchoolOrigin,
        pub lms_id: u64,
        #[serde(default)]
        pub offering_id: Option<String>,
        pub shortname: String,
        pub title: Localized,
        #[serde(default)]
        pub year: Option<i32>,
        pub quarters: Vec<String>,
        pub url: String,
        #[serde(default)]
        pub hidden: bool,
        /// The weekly slots of each quarter (`2026-3Q`) whose grid was read:
        /// none for a grid that does not list the course, an empty list for a
        /// course without weekly slots.
        #[serde(default)]
        pub timetables: BTreeMap<String, Option<Vec<LmsGridSlot>>>,
        #[serde(default)]
        pub sections: Vec<LmsSection>,
    }
);

record!(
    LmsGridSlot {
        /// 1 = Monday.
        pub day: u8,
        /// The first and the last period.
        pub periods: (u8, u8),
    }
);

record!(
    /// One section of an LMS course page. The page gives a number as a number
    /// or as text; a field it leaves out, or gives as something else, is none.
    LmsSection {
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "Option::is_none")]
        pub id: Option<u64>,
        #[serde(default, deserialize_with = "whole", skip_serializing_if = "Option::is_none")]
        pub number: Option<i64>,
        #[serde(default, deserialize_with = "known", skip_serializing_if = "Option::is_none")]
        pub title: Option<String>,
        #[serde(default, deserialize_with = "known", skip_serializing_if = "Option::is_none")]
        pub visible: Option<bool>,
        #[serde(default, deserialize_with = "known", skip_serializing_if = "Option::is_none")]
        pub anchor: Option<String>,
        #[serde(default, deserialize_with = "known", skip_serializing_if = "Option::is_none")]
        pub body_html: Option<String>,
    }
);

fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(given: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(given)?).ok())
}

fn whole<'de, D: Deserializer<'de>, T: DeserializeOwned + FromStr>(
    given: D,
) -> Result<Option<T>, D::Error> {
    Ok(match Value::deserialize(given)? {
        Value::String(text) => text.trim().parse().ok(),
        number => serde_json::from_value(number).ok(),
    })
}
