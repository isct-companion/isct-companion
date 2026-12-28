use crate::session::{
    auth::{SchoolAuthService, SchoolCredentials},
    SchoolSessions,
};
use app_infra::vault::SecretVault;
use std::sync::Arc;

pub(crate) fn sessions_over(vault: impl SecretVault + 'static) -> SchoolSessions {
    SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault)))
}

#[cfg(any(
    kyomu_captures,
    lms_module_captures,
    moodle_envelope_captures,
    all(feature = "campus-vpn", vpn_captures)
))]
pub(crate) fn capture(dir: &str, name: &str) -> Vec<u8> {
    let path = std::path::Path::new(dir).join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[cfg(any(
    kyomu_captures,
    lms_module_captures,
    moodle_envelope_captures,
    all(feature = "campus-vpn", vpn_captures)
))]
pub(crate) fn text(dir: &str, name: &str) -> String {
    String::from_utf8(capture(dir, name)).unwrap_or_else(|_| panic!("{dir}/{name} is not UTF-8"))
}

pub(crate) fn tokyo_credentials() -> SchoolCredentials {
    SchoolCredentials {
        username: "tokyo".into(),
        password: "password".into(),
        otp_secret: String::new(),
        matrix: "A".repeat(70),
    }
}

pub(crate) fn science_credentials(username: &str, password: &str) -> SchoolCredentials {
    SchoolCredentials {
        username: username.into(),
        password: password.into(),
        otp_secret: "JBSWY3DPEHPK3PXP".into(),
        matrix: String::new(),
    }
}
