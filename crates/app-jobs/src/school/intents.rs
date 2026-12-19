//! What a shell tells the sync: the app's facts, the page that is open and
//! the refresh someone asked for.
use app_rules::school::site::SchoolSite;
use app_school::session::Network;
use serde::{Deserialize, Serialize};

/// Facts and intents from a shell. None of them decides anything.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncHint"))]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Hint {
    Foreground,
    Background,
    Suspend,
    Resume,
    Network {
        network: Network,
    },
    /// The way to the school changed without the network's kind changing:
    /// a campus VPN tunnel came up. A paused school host may be probed now.
    NetworkPath,
    PowerSaver {
        on: bool,
    },
    /// A page that shows `view` became visible; its keys use the open
    /// threshold (15 min) at Visible/Interactive priority.
    Open {
        view: View,
    },
    /// The refresh button of `scope`: ignores TTL and backoff, keeps
    /// single-flight; a repeat within 30 s joins the first.
    Refresh {
        scope: Scope,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncView"))]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum View {
    Today,
    Assignments,
    Timetable,
    /// One LMS course page (lms.course + lms.assign at Interactive).
    Course {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        lms_course_id: u64,
    },
    /// Course search for an academic year (catalog keys of that year).
    Finder {
        year: u16,
    },
    Grades,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "SyncScope"))]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Scope {
    Everything,
    Site {
        site: SchoolSite,
    },
    Course {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        lms_course_id: u64,
    },
    /// What the timetable grid is drawn from, the keys of `View::Timetable`.
    Timetable,
    References,
    Catalog {
        year: u16,
    },
    LmsHistory {
        year: u16,
        month: u8,
    },
}
