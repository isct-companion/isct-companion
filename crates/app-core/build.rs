//! The tests over files kept outside the repository (pages and answers saved
//! from a real account, the published campus map and room table) compile only when their
//! directory or file is given (`capture-gate`); a page missing from a
//! directory fails its test.
//!
//! A build with `isctcomp` also gives it the app's version.
fn main() {
    use capture_gate::{dir, file, value};

    dir("kyomu_captures", "KYOMU_CAPTURES");
    file("kyomu_search_en_capture", "KYOMU_SEARCH_EN_HTML");
    dir("moodle_ws_captures", "MOODLE_WS_CAPTURES");
    value("moodle_course_id", "MOODLE_COURSE_ID");
    dir("moodle_envelope_captures", "MOODLE_ENVELOPE_CAPTURES");
    file("campus_map_export", "ISCT_CAMPUS_MAP_EXPORT");
    file("rooms_export", "ISCT_ROOMS_EXPORT");

    if std::env::var_os("CARGO_FEATURE_CLI").is_some() {
        app_version();
    }
}

/// `isctcomp --version` is the app's version: the one the desktop scripts
/// build the app with, which a debug bundle's copy shares, else the
/// repository's, for one compiled by hand.
fn app_version() {
    println!("cargo::rerun-if-env-changed=ISCT_APP_VERSION");
    println!("cargo::rerun-if-changed=../../package.json");
    let version = match std::env::var("ISCT_APP_VERSION") {
        Ok(version) if !version.is_empty() => version,
        _ => {
            let package = std::fs::read_to_string("../../package.json")
                .expect("the repository's package.json gives the app's version");
            let package: serde_json::Value =
                serde_json::from_str(&package).expect("package.json is JSON");
            package["version"]
                .as_str()
                .expect("package.json names a version")
                .to_owned()
        }
    };
    println!("cargo::rustc-env=ISCT_APP_VERSION={version}");
}
