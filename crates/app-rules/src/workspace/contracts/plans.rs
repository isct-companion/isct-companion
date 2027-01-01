//! What the person puts on their calendar: weekly events, planned courses and
//! days set apart.
use super::{Named, OrNewer, SyncMeta};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

named!(
    PlanState {
        Candidate = "candidate",
        Planned = "planned",
    }
);

named!(
    /// What a day the person set apart is.
    ExceptionType {
        NoClass = "no-class",
        Holiday = "holiday",
        Break = "break",
        /// Another weekday's classes meet.
        Replacement = "replacement",
    }
);

contract!(PersonalEvent {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"event\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    pub title: String, pub room: String,
    /// 1 = Monday … 7 = Sunday; the event repeats on these days every week
    /// of its quarter. A copy synced from an older app may hold a one-date
    /// event without days, which then never occurs.
    #[serde(default)] pub days: Vec<u8>,
    pub start_time: String, pub end_time: String,
    /// `#rrggbb`; Core gives a new event a palette colour when none is chosen.
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub color: Option<String>,
});

contract!(PlanItem {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    #[cfg_attr(feature = "ts", ts(type = "\"plan-item\""))] pub kind: String,
    #[cfg_attr(feature = "ts", ts(type = "`${number}-${Quarter}`"))] pub term_id: String,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub offering_id: Option<String>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub course_id: Option<String>,
    #[cfg_attr(feature = "ts", ts(type = "\"candidate\" | \"planned\""))] pub state: OrNewer<PlanState>,
});

contract!(CalendarException {
    #[serde(flatten)] #[cfg_attr(feature = "ts", ts(flatten))] pub meta: SyncMeta,
    pub date: String,
    #[serde(rename = "type")] #[cfg_attr(feature = "ts", ts(type = "\"no-class\" | \"holiday\" | \"replacement\" | \"break\""))] pub exception_type: OrNewer<ExceptionType>,
    #[serde(default)] #[cfg_attr(feature = "ts", ts(optional))] pub replacement_day: Option<u8>, pub label: String,
});
