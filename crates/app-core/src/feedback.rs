//! The feedback form, opened in the system browser from Settings on every
//! platform.
//!
//! The app opens `forms.isctcomp.app/feedback`, a link the maintainers'
//! service resolves to the Google Form behind it, with this build's version
//! and device in its query: which form that is, and which of its questions
//! `version` and `device` fill, is set there (isct-data-ops, the 表单 pages;
//! isct-companion-homepage `workers/forms`). The form can be replaced or its
//! questions changed without a release. The slug `feedback` stays once
//! released builds open it.
//!
//! Builds up to 1.4.2 open the Google Form's own address with its `entry.` ids
//! (1396003434 for the version, 2128236758 for the device): keep that form and
//! those two questions while such builds are in use.

use url::form_urlencoded;

const FORM: &str = "https://forms.isctcomp.app/feedback";

/// The feedback link with this build's version and device filled in.
pub fn form_url(version: &str, device: &str) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("version", version)
        .append_pair("device", device)
        .finish();
    format!("{FORM}?{query}")
}
