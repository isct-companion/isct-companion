//! The LMS (Moodle) client: one interface over two transports, every request
//! on the LMS site session's attempt (`session::Attempt`).
//!
//! [`rest::TokenTransport`] is the primary path: the official mobile web
//! service with a token obtained by a cookie-authenticated `launch.php`. Its
//! calls carry the token alone, so they need no site session: only a
//! cookie request (a launch for a new token, the fallback, the timetable
//! grids, files) gets one, and may go through SSO or a sign-in.
//! [`ajax::CookieTransport`] is the fallback: AJAX `service.php` with the
//! dashboard's sesskey, plus Rust HTML parsing of course and activity pages.
//! Which one a key reads with is decided per key (`reader::Via`), from its
//! credential path and what is known of the token (`TokenFact`).
//! A session found gone ends the attempt as `SignInRequired`; recovering it
//! and reading again is `session::run`'s, never this client's.
//! Both take only [`MoodleFunction`]s, a closed read-only list. The token
//! path reads the custom timetable through the generic dashboard-block API;
//! the cookie fallback also reads the block's other quarters. LMS writes
//! (assignment submissions) are a separate closed list in `submission`,
//! sent only for the submission service.
//!
//! Secrets: the token, `privatetoken`, passport, sesskey and cookies are never
//! logged, formatted into errors or stored outside the OS vault. Requests
//! carry the token in the form body, so no URL holds it.
//!
//! What a transport read crosses one trust boundary per key, the `validate_*`
//! of its subject (`enrolment`, `calendar`, `outline`, `coursework`): checked
//! and bounded, it becomes the record `app_rules::school::lms` defines, or the
//! whole key is rejected.
mod ajax;
mod body_budget;
mod calendar;
mod client;
mod coursework;
mod enrolment;
mod envelope;
mod error;
mod fields;
mod forum;
mod functions;
mod launch;
mod links;
mod outline;
mod reader;
mod rest;
mod site_info;
pub mod submission;
mod timetable;
mod token;

#[cfg(feature = "test-support")]
pub(crate) use self::{
    calendar::DeadlineEvent,
    enrolment::validate_enrolment,
    outline::{validate_course, CourseOutline},
};
pub use calendar::months_to_read;
pub use client::MoodleClient;
pub use error::{KeyError, MoodleError};
pub use functions::{source, token_functions, MoodleFunction};
pub use reader::{LmsReader, Via};
pub use submission::HandInUploads;
#[cfg(feature = "agent")]
pub use submission::LmsSubmissions;
pub use token::TokenFact;

#[cfg(all(test, moodle_ws_captures))]
#[path = "../tests/school__moodle__captured.rs"]
mod captured_tests;

#[cfg(all(moodle_ws_captures, any(test, feature = "test-support")))]
#[allow(clippy::panic, clippy::unwrap_used)] // Missing or invalid captures fail the tests.
#[path = "../tests/moodle_capture.rs"]
pub mod capture;
