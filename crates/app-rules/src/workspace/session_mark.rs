//! What a class session is.
use crate::error::RuleError;
use crate::workspace::or_newer::Named;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// What one session is, as `MarkSession` sets it: a normal class, an exam, a
/// quiz (小テスト) or cancelled (休講).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "operations", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SessionMark {
    Class,
    Exam,
    Quiz,
    Cancelled,
}

impl SessionMark {
    /// The value `MarkSession` and the stored record take.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Exam => "exam",
            Self::Quiz => "quiz",
            Self::Cancelled => "cancelled",
        }
    }
}

impl Named for SessionMark {
    fn name(self) -> &'static str {
        self.as_str()
    }
}

impl std::str::FromStr for SessionMark {
    type Err = RuleError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        use serde::de::value::{Error, StrDeserializer};
        Self::deserialize(StrDeserializer::<Error>::new(value)).map_err(|_| {
            RuleError::InvalidInput(
                "Mark a session as an exam, a quiz, cancelled or a normal class.".into(),
            )
        })
    }
}
