//! The LMS's links and files in the form the app stores, and HTML made of them.
use app_rules::school::lms::{is_lms_origin, LMS_PATH, LMS_WWWROOT};
use serde_json::Value;
use url::Url;

/// The cmid in an activity link (`/mod/<name>/view.php?id=<cmid>`).
pub(crate) fn view_url_cmid(raw: &str) -> Option<u64> {
    let url = Url::parse(raw).ok().filter(is_lms_origin)?;
    let rest = url.path().strip_prefix(LMS_PATH)?.strip_prefix("mod/")?;
    let (_, file) = rest.split_once('/')?;
    if file != "view.php" {
        return None;
    }
    url.query_pairs()
        .find(|(key, _)| key == "id")
        .and_then(|(_, value)| value.parse().ok())
}

/// A REST file URL in the form the app stores: `pluginfile.php` instead of
/// `webservice/pluginfile.php` and no credential, so the link stays valid
/// whichever transport later downloads it. `None` off the LMS origin.
pub(crate) fn plain_file_url(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok().filter(is_lms_origin)?;
    let path = url
        .path()
        .replacen("/webservice/pluginfile.php/", "/pluginfile.php/", 1);
    url.set_path(&path);
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| !matches!(key.as_ref(), "token" | "wstoken"))
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    Some(url.into())
}

/// Teacher HTML from REST, with web-service file links in the stored form.
pub(crate) fn plain_html(html: &str) -> String {
    html.replace(
        &format!("{LMS_WWWROOT}/webservice/pluginfile.php/"),
        &format!("{LMS_WWWROOT}/pluginfile.php/"),
    )
}

pub(super) fn non_empty_html(html: Option<&str>) -> Option<String> {
    html.map(str::trim)
        .filter(|html| !html.is_empty())
        .map(plain_html)
}

pub(crate) fn escape_html(raw: &str, out: &mut String) {
    for character in raw.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
}

/// Links to an intro's attachments (`introattachments`, `introfiles`).
pub(crate) fn attachment_links(files: Option<&Value>) -> String {
    let mut out = String::new();
    for file in files.and_then(Value::as_array).into_iter().flatten() {
        let Some(url) = file
            .get("fileurl")
            .and_then(Value::as_str)
            .and_then(plain_file_url)
        else {
            continue;
        };
        out.push_str("<a href=\"");
        escape_html(&url, &mut out);
        out.push_str("\">");
        escape_html(file.get("filename").and_then(Value::as_str).unwrap_or(""), &mut out);
        out.push_str("</a>");
    }
    out
}

#[cfg(test)]
#[path = "../tests/school__moodle__links.rs"]
mod tests;
