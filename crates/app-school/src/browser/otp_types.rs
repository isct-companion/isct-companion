use serde::{Deserialize, Serialize};

/// The visible enrollment, without any credential material.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SchoolOtpEnrollment {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: u64,
    pub stage: SchoolOtpStage,
    pub owner: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolOtpStage {
    SignIn,
    Checking,
    SettingUp,
    Saving,
    Complete,
    AccountMismatch,
    Incomplete,
    Unknown,
    SaveFailed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum SchoolOtpIntent {
    Stop,
    RetrySave,
}
