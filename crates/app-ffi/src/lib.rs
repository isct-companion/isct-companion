//! Native application boundary. Business decisions remain in app-core.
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
mod about;
#[cfg(target_os = "android")]
mod android_tls;
mod campus_print;
mod campus_wifi;
pub use campus_wifi::{
    campus_wifi_copy_key, CampusWifiOutcome, NativeAndroidWifi, NativeWifiJoin, NativeWifiProgress,
    WifiReply,
};
mod clock;
mod course_reviews;
mod credential_import;
mod diagnostics;
mod error;
mod exam_share;
mod hand_in;
mod json;
pub mod types {
    include!(concat!(env!("OUT_DIR"), "/contracts.rs"));
}
pub use about::{project_link_url, ProjectLink};
pub use campus_print::{
    campus_print_image_layout, campus_print_is_pdf, campus_print_selection,
    campus_printer_capabilities, CampusPrintColor, CampusPrintDocument, CampusPrintImageLayout,
    CampusPrintJob, CampusPrintMedia, CampusPrintMessage, CampusPrintProgress, CampusPrintReport,
    CampusPrintSelection, CampusPrintSides, CampusPrinterCapabilities, CampusPrinterState,
    NativePrintSource,
};
pub use clock::{clock_offset_ms, wake_delay_ms};
pub use credential_import::{import_otp, parse_matrix_text, OtpImportAccount};
pub use diagnostics::{export_application_logs, feedback_form_url};
pub use error::{error_copy_key, CoreFailure, SdkError};
pub use json::JsonValue;
pub use types::ErrorCode;

mod events;
mod matrix;
mod operation;
pub mod ports;
mod reminders;
pub use reminders::NativeReminderPort;
mod reset;
mod saved_secrets;
pub use saved_secrets::{copied_secret_seconds, NativeOwnerCheck, OwnerCheckAnswer};
mod session;
pub use events::{Event, StreamUpdate, Subscription};
pub use matrix::{
    MatrixCameraFrame, MatrixCameraPhase, MatrixCameraSession, MatrixCameraState, MatrixCell,
    MatrixConfidence, MatrixPoint,
};
pub use operation::{Operation, OperationResult, OperationStatus, ScheduleSnapshot};
pub use session::{
    decode_school_session, decode_school_web_page, decode_sync_snapshot, Capabilities, Session,
    SessionConfig,
};
mod services;
pub use services::lms_blocks;

#[cfg(test)]
#[path = "tests/crate.rs"]
mod tests;

mod widgets;
pub use widgets::{NativeWidgets, WidgetRoute};
