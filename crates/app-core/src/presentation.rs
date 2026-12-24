//! What Core, or something outside the window, asks the app to bring forward.
//! A shell shows it wherever it keeps that; a new place is one variant here
//! and one case there.
use crate::{account_setup::SetupStep, widgets::WidgetRoute};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Presentation {
    /// What a home screen widget was clicked on.
    Widget { route: WidgetRoute },
    /// A step of the account form in Settings.
    AccountStep { step: SetupStep },
    /// The school's page, where the app replaces the school's OTP setup.
    OtpReset,
}
