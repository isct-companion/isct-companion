//! A moment a label names (its `{{time}}`), as every shell shows it
//! (sign-in-copy-final.md, "Time"): within `RELATIVE_WITHIN` of it a
//! relative form ("in 4 min", "in 25 s", the key's `.in` variant with
//! `{{in}}`), before that a clock form ("at 17:05", `.at` with `{{at}}`).
//! Core decides from when the relative form applies (`relative_from`); a
//! shell's display clock only compares the time with it and counts down
//! (every second under a minute, every minute otherwise).

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// How long before a moment its label turns relative.
pub const RELATIVE_WITHIN: Duration = Duration::hours(1);

/// A moment and from when its label reads as relative.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct LabelTime {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub at: DateTime<Utc>,
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub relative_from: DateTime<Utc>,
}

impl LabelTime {
    pub fn of(at: DateTime<Utc>) -> Self {
        Self {
            at,
            relative_from: at - RELATIVE_WITHIN,
        }
    }
}

/// How a label's key takes its `LabelTime`.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum TimeForm {
    /// The key names no time.
    #[default]
    None,
    /// The key has `.in` (`{{in}}`) and `.at` (`{{at}}`) variants
    /// (`LabelTime`).
    Moment,
    /// The key counts seconds down to the time (`{{seconds}}`).
    Seconds,
}

#[cfg(feature = "ts")]
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![LabelTime::decl(cfg), TimeForm::decl(cfg)]
}
