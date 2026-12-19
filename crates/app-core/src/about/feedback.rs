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
//! The app's UI language goes along as `lang` (`en`, `ja`, `zh`): the service
//! opens the form with Google's own buttons and messages in that language. The
//! questions are as the form writes them (in all three languages).
//!
//! A report of wrong data (a calendar, an exam, a study guide) goes to the same
//! form with `type=data`, which the service fills into the form's kind
//! question once ops maps it; until then the service drops it and the form
//! opens as for any feedback.
//!
//! Builds up to 1.4.2 open the Google Form's own address with its `entry.` ids
//! (1396003434 for the version, 2128236758 for the device): keep that form and
//! those two questions while such builds are in use.

use serde::Deserialize;
use url::form_urlencoded;

const FORM: &str = "https://forms.isctcomp.app/feedback";

/// The app languages the service passes on to Google Forms.
const LANGUAGES: [&str; 3] = ["en", "ja", "zh"];

/// What the person opens the form to write about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topic {
    /// A bug or a suggestion.
    General,
    /// Wrong or missing public data.
    Data,
}

/// The feedback link for `topic` with this build's version and device filled
/// in, and the app's UI `language` (a tag such as `zh` or `zh-Hans`; one the
/// service does not know is left out, and the browser's language applies).
pub fn form_url(topic: Topic, version: &str, device: &str, language: &str) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    if topic == Topic::Data {
        query.append_pair("type", "data");
    }
    query
        .append_pair("version", version)
        .append_pair("device", device);
    let primary = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if LANGUAGES.contains(&primary.as_str()) {
        query.append_pair("lang", &primary);
    }
    format!("{FORM}?{}", query.finish())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "../tests/about__feedback.rs"]
mod tests;
