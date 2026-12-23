//! An agent helping the person set a school account up: which step of the
//! app's own form it asked for, and how far the person got there. The form
//! holds what is typed and scanned; only the facts below leave it, none of
//! which can carry a secret, a username or an image.
use serde::{Deserialize, Serialize};

/// A step of the account form in Settings. A name says its account: the OTP
/// is Science Tokyo's, the Matrix Tokyo Tech's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum SetupStep {
    /// The Science Tokyo account (LMS): username, password and one-time code.
    ScienceAccount,
    /// The camera window that reads the OTP setup's QR code.
    OtpScan,
    /// Where the person picks an image of the QR code or pastes the setup.
    OtpImport,
    /// The Tokyo Tech account (教務Web): username, password and Matrix card.
    TokyoTechAccount,
    /// The camera window that reads the Matrix card.
    MatrixScan,
    /// The school's page, where the app replaces the school's OTP setup.
    #[cfg_attr(feature = "agent", schemars(skip))]
    OtpReset,
}

/// Where the OTP setup in the form stands.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum OtpEntry {
    /// Nothing new is entered.
    #[default]
    Empty,
    Scanning,
    /// An image is being read.
    Reading,
    /// The QR code holds several accounts: the person picks the school's.
    ChooseAccount,
    /// What was given is no OTP setup.
    Unreadable,
    /// Read, and used at the next Connect.
    Ready,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "agent", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
pub enum MatrixStage {
    /// Nothing is being scanned.
    #[default]
    Idle,
    /// The camera window is open.
    Scanning,
    /// The card was seen, or an image given; its letters are being read.
    Processing,
}

/// The new Matrix in the form.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct MatrixEntry {
    pub stage: MatrixStage,
    /// Cells read so far while scanning, and cells filled in otherwise.
    pub cells: u8,
    /// The cells whose letter the scan is unsure of, counted from A1 along
    /// the rows.
    pub unsure: Vec<u8>,
}

/// What the form of one account holds, as facts.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SetupProgress {
    pub username: bool,
    pub password: bool,
    pub otp: OtpEntry,
    pub matrix: MatrixEntry,
}
