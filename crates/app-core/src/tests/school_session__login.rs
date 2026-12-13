//! Sign-in against the real schools. Ignored by default: they need real
//! credentials and reach the schools, and each run is one full sign-in, so
//! keep to a few a day per account. They read only these variables and never
//! print or store what they hold:
//!
//! - `ISCT_SCIENCE_ID`, `ISCT_SCIENCE_PASSWORD`, `ISCT_SCIENCE_OTP`
//!   (the `otpauth://` setup link or its base32 secret);
//! - `ISCT_TOKYO_ID`, `ISCT_TOKYO_PASSWORD`, `ISCT_TOKYO_MATRIX`
//!   (70 letters, spaces and newlines allowed).
//!
//! `cargo test -p app-core --lib school_session::login -- --ignored --nocapture`
//!
//! The one case that runs by default is the OTP window rule, which needs no
//! school.
use super::*;
use crate::{
    net::Http,
    ports::{SecretError, SecretVault},
    school_auth::{SchoolAuthProfile, SchoolAuthService},
    school_session::{Operation, SchoolSessions, Site},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

// By Extic's `Date`, a window with less than OTP_MARGIN left by the latest
// reading of its clock is skipped, and the next one is waited for until even
// the earliest reading has reached it: a code is never sent early. Without
// a `Date`, this device's clock and the wider OTP_MARGIN_LOCAL decide. A
// window's code goes out once per account, across sign-ins.
#[test]
fn the_otp_window_follows_extics_clock_and_is_never_sent_early() {
    let windows = |from: u64| -> Vec<OtpWindow> {
        (0..4)
            .map(|step| OtpWindow {
                from: from + step * 30,
                code: step.to_string(),
            })
            .collect()
    };
    // Extic is 2 s ahead: local 1_000_020 reads 1_000_022 to 1_000_024; the
    // window from 1_000_000 has 6 s left by the latest, enough.
    let clock = ServerClock {
        server: 1_000_012,
        local: 1_000_010,
    };
    let timing = OtpTiming::at(1_000_020, Some(clock));
    let (window, period, wait) = timing.pick(windows(1_000_000), None).unwrap();
    assert_eq!((window.code.as_str(), period, wait), ("0", 30, 0));
    // Four seconds later 2 s are left by the latest reading: the next
    // window, waited for from the earliest one (1_000_026 -> 1_000_030).
    let timing = OtpTiming::at(1_000_024, Some(clock));
    let (window, _, wait) = timing.pick(windows(1_000_000), None).unwrap();
    assert_eq!((window.code.as_str(), wait), ("1", 4));
    // No `Date`: 6 s left is under the local margin.
    let timing = OtpTiming::at(1_000_024, None);
    let (window, _, wait) = timing.pick(windows(1_000_000), None).unwrap();
    assert_eq!((window.code.as_str(), wait), ("1", 6));
    // A window whose code an earlier sign-in of the account submitted is
    // never sent again, even with time left: the next one is waited for.
    let timing = OtpTiming::at(1_000_020, Some(clock));
    let (window, _, wait) = timing.pick(windows(1_000_000), Some(1_000_000)).unwrap();
    assert_eq!((window.code.as_str(), wait), ("1", 8));
}

// After Extic answers a code with 401 (d/11e7qb), the retry sends the first
// window after the last one this device submitted, never that one again,
// and runs only when waiting for it plus the post's margin fits in what is
// left of the sign-in's deadline; otherwise the 401 is the verdict.
#[test]
fn a_refused_code_is_retried_once_with_a_new_window_when_the_deadline_allows() {
    let windows = |from: u64| -> Vec<OtpWindow> {
        (0..4)
            .map(|step| OtpWindow {
                from: from + step * 30,
                code: step.to_string(),
            })
            .collect()
    };
    let clock = ServerClock {
        server: 1_000_005,
        local: 1_000_005,
    };
    // Extic reads 1_000_005 to 1_000_007; the refused code was window 0.
    let timing = OtpTiming::at(1_000_005, Some(clock));
    let left = std::time::Duration::from_secs(40);
    let (window, wait) = plan_retry(timing, windows(1_000_000), 1_000_000, left).unwrap();
    assert_eq!((window.from, wait), (1_000_030, 25));
    // Less left than the wait plus OTP_MARGIN: no retry.
    let tight = std::time::Duration::from_secs(25) + OTP_MARGIN - std::time::Duration::from_secs(1);
    assert!(plan_retry(timing, windows(1_000_000), 1_000_000, tight).is_none());
    // Just enough.
    let exact = std::time::Duration::from_secs(25) + OTP_MARGIN;
    assert!(plan_retry(timing, windows(1_000_000), 1_000_000, exact).is_some());
    // Window 1 was used already (another sign-in of this device): window 2.
    let (window, wait) = plan_retry(timing, windows(1_000_000), 1_000_030, left * 2).unwrap();
    assert_eq!((window.from, wait), (1_000_060, 55));
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn science_credentials() -> SchoolCredentials {
    SchoolCredentials {
        username: required("ISCT_SCIENCE_ID"),
        password: required("ISCT_SCIENCE_PASSWORD"),
        otp_secret: required("ISCT_SCIENCE_OTP"),
        matrix: String::new(),
    }
}

fn tokyo_credentials() -> SchoolCredentials {
    let matrix: String = required("ISCT_TOKYO_MATRIX")
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|letter| letter.to_ascii_uppercase())
        .collect();
    SchoolCredentials {
        username: required("ISCT_TOKYO_ID"),
        password: required("ISCT_TOKYO_PASSWORD"),
        otp_secret: String::new(),
        matrix,
    }
}

#[derive(Default)]
struct MemoryVault(Mutex<HashMap<String, String>>);

impl SecretVault for MemoryVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(account.into(), secret.into());
        Ok(())
    }
    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

fn install_logger() {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            if record.target().starts_with("app_core::school_session") {
                eprintln!("{}", record.args());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: Stderr = Stderr;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
}

/// One page read on a site, as a read operation.
struct Page(&'static str);

impl Operation for Page {
    type Output = String;
    type Error = NetError;

    fn attempt(
        &mut self,
        attempt: crate::school_session::Attempt,
    ) -> crate::net::BoxFuture<'_, Result<String, NetError>> {
        Box::pin(async move {
            let url = Url::parse(self.0).map_err(|_| NetError::Invalid("url".into()))?;
            let host = Host::of(&url).ok_or_else(|| NetError::Invalid("host".into()))?;
            let response = attempt.send(crate::net::NetRequest::get(host, url)).await?;
            match response.status {
                200 => response.text(),
                300..=399 => Err(NetError::SignInRequired),
                status => Err(NetError::Http(status)),
            }
        })
    }
}

/// Connects the account the way Settings does and reads one page of its
/// site from a site session built from the identity snapshot: the whole
/// path, one sign-in.
async fn connect_and_read(
    profile: SchoolAuthProfile,
    credentials: SchoolCredentials,
    site: Site,
    page: &'static str,
) -> String {
    install_logger();
    let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
    let credentials = auth.resolve(profile, credentials).unwrap();
    let sessions = SchoolSessions::new(Some(Http::new().unwrap()), auth.clone());
    let outcome = sessions
        .connect(profile, credentials.clone())
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        crate::school_session::SchoolConnectOutcome::Connected { .. }
    ));
    assert_eq!(
        auth.load(profile).unwrap(),
        Some(credentials),
        "the school's acceptance saves the credentials"
    );
    let permit = sessions.permit(profile).unwrap();
    let deadline = tokio::time::Instant::now() + crate::plan::KEY_DEADLINE;
    sessions
        .run(site, &permit, deadline, &mut Page(page))
        .await
        .unwrap_or_else(|error| panic!("{site:?} did not read: {error:?}"))
}

#[tokio::test]
#[ignore = "needs a real Science Tokyo account in ISCT_SCIENCE_*"]
async fn science_signs_in_over_http_and_its_lms_session_reads_the_dashboard() {
    let html = connect_and_read(
        SchoolAuthProfile::Science,
        science_credentials(),
        Site::Lms,
        LMS_HOME,
    )
    .await;
    assert!(
        html.contains("login/logout.php"),
        "the LMS answered as a guest"
    );
}

#[tokio::test]
#[ignore = "needs a real Tokyo Tech account in ISCT_TOKYO_*"]
async fn tokyo_tech_signs_in_over_http_and_its_kyomu_session_reads_the_student_top() {
    let html = connect_and_read(
        SchoolAuthProfile::TokyoTech,
        tokyo_credentials(),
        Site::Kyomu,
        "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/",
    )
    .await;
    assert!(
        !html.contains("Template=userpass_key"),
        "教務Web showed the agreement"
    );
}

#[tokio::test]
#[ignore = "submits one deliberately wrong password; needs ISCT_SCIENCE_*"]
async fn science_refuses_a_wrong_password_without_a_second_attempt() {
    install_logger();
    let mut credentials = science_credentials();
    credentials.password.push('x');
    let submitted = std::sync::atomic::AtomicBool::new(false);
    let used = std::sync::atomic::AtomicU64::new(0);
    let code = Code {
        used: &used,
        deadline: tokio::time::Instant::now() + crate::school_session::SIGN_IN_DEADLINE,
        waiting: &|_| {},
    };
    let end = science(&Http::new().unwrap(), &credentials, &submitted, code).await;
    assert!(
        matches!(end, LoginEnd::Rejected(Kind::InvalidCredentials, _)),
        "{end:?}"
    );
}

#[tokio::test]
#[ignore = "submits one deliberately wrong Matrix answer; needs ISCT_TOKYO_*"]
async fn tokyo_tech_refuses_a_wrong_matrix_without_a_second_attempt() {
    install_logger();
    let mut credentials = tokyo_credentials();
    // Every letter wrong, whichever cells are asked.
    credentials.matrix = credentials
        .matrix
        .chars()
        .map(|letter| if letter == 'A' { 'B' } else { 'A' })
        .collect();
    let submitted = std::sync::atomic::AtomicBool::new(false);
    let end = tokyo(&Http::new().unwrap(), &credentials, &submitted).await;
    assert!(
        matches!(end, LoginEnd::Rejected(Kind::InvalidMatrix, _)),
        "{end:?}"
    );
}
