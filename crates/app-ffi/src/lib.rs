//! Core for the two phone apps: its types and services as Swift and Kotlin see
//! them, and the ports the apps implement. Business decisions stay in
//! app-core. Each module adds its subject's methods to [`Session`].
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable
    )
)]
uniffi::setup_scaffolding!();
// The demo scene runs only in the demo SDK: Core's `demo` feature must come
// through this crate's own, which the iOS demo build checks against its
// configuration.
const _: () = assert!(
    app_core::DEMO == cfg!(feature = "demo"),
    "app-core's `demo` feature must match app-ffi's"
);

// What the calls carry.
mod error;
mod json;
/// Core's wire types, mirrored by `build.rs`.
pub mod types {
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}

// Functions that need no session.
mod about;
mod clock;
mod credential_import;
mod diagnostics;

// The session, and the work it runs in Core.
#[cfg(target_os = "android")]
mod android_tls;
mod events;
mod operation;
pub mod ports;
mod session;

// The services.
mod app_update;
#[cfg(feature = "campus-map")]
mod campus_map;
mod campus_print;
mod campus_wifi;
mod cloud;
mod credential_backup;
mod exam_share;
mod hand_in;
mod materials;
mod matrix;
mod reminders;
mod reset;
mod saved_secrets;
mod school_account;
mod school_page;
mod sync;
mod widgets;
mod workspace;

pub use about::{project_link_url, ProjectLink};
pub use campus_print::{
    campus_print_image_layout, campus_print_is_pdf, campus_print_selection,
    campus_printer_capabilities, CampusPrintColor, CampusPrintDocument, CampusPrintImageLayout,
    CampusPrintJob, CampusPrintMedia, CampusPrintMessage, CampusPrintProgress, CampusPrintReport,
    CampusPrintSelection, CampusPrintSides, CampusPrinterCapabilities, CampusPrinterState,
    NativePrintSource,
};
pub use campus_wifi::{
    campus_wifi_copy_key, CampusWifiOutcome, NativeAndroidWifi, NativeWifiJoin, NativeWifiProgress,
    WifiReply,
};
pub use clock::{clock_offset_ms, wake_delay_ms};
pub use credential_backup::{credential_password_length, CredentialPasswordLength};
pub use credential_import::{import_otp, parse_matrix_text, OtpImportAccount};
pub use diagnostics::{export_application_logs, feedback_form_url};
pub use error::{error_copy_key, CoreFailure, SdkError};
pub use events::{CoreEvent, StreamUpdate, Subscription};
pub use hand_in::{PreparedHandIn, SharedFile, UploadMessages, UploadReceipt};
pub use json::JsonValue;
pub use materials::lms_blocks;
pub use matrix::{
    MatrixCameraFrame, MatrixCameraPhase, MatrixCameraSession, MatrixCameraState, MatrixCell,
    MatrixConfidence, MatrixPoint,
};
pub use operation::{Operation, OperationResult, OperationStatus};
pub use reminders::NativeReminderPort;
pub use reset::{ResetRequest, ResetSummary};
pub use saved_secrets::{copied_secret_seconds, NativeOwnerCheck, OwnerCheckAnswer};
pub use school_page::SchoolFile;
pub use session::{Capabilities, Session, SessionConfig};
pub use types::ErrorCode;
pub use widgets::{NativeWidgets, WidgetRoute};
pub use workspace::ScheduleSnapshot;

#[cfg(test)]
#[path = "tests/crate.rs"]
mod tests;
