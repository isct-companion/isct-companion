//! The feedback form: a Google Form for bug reports and suggestions, opened in
//! the system browser from Settings on every platform.
//!
//! The app opens `forms.isctcomp.app/feedback`, a link registered in
//! isct-data-ops. That link decides which form sits behind it and which
//! questions `version` and `device` fill in, so the form or its questions can
//! change without a release. Respondents sign in to Google (the form collects
//! verified email addresses), so every response names its sender.
//!
//! Builds up to 1.4.2 open the form's own address and fill entries
//! 1396003434 and 2128236758; keep that form and those two questions while
//! those builds are in use.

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
