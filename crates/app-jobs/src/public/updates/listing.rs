//! What each platform's listing offers: the newer version, where that
//! platform installs it, and what its release notes say changed.
use super::{AppRelease, AppUpdateError};
#[cfg(any(test, not(feature = "demo")))]
use serde_json::Value;

/// Where each platform's newest installable version is listed. Each listing
/// has one writer and is complete when it appears (decision `approach/mobile-updates-and-sideload`).
#[cfg(any(test, all(not(feature = "demo"), target_os = "android")))]
pub(super) const DOWNLOADS: &str = "https://github.com/isct-companion/isct-companion/releases/download/";

/// The API Worker serves the signed manifest the desktop release workflow
/// writes once its bundles are attached; the native updater reads the same
/// manifest to install, and the bundles themselves stay on GitHub.
#[cfg(any(test, not(any(target_os = "ios", target_os = "android"))))]
pub const DESKTOP_LISTING: &str = "https://api.isctcomp.app/version/desktop";

/// The API Worker serves the version the Android release workflow writes
/// once its signed APK is attached; the APK itself stays on GitHub.
#[cfg(all(not(feature = "demo"), target_os = "android"))]
const ANDROID_LISTING: &str = "https://api.isctcomp.app/version/android";

/// The API Worker serves the version App Store Connect reports ready for
/// distribution. iPhone and iPad share it.
#[cfg(all(not(feature = "demo"), target_os = "ios"))]
const IOS_LISTING: &str = "https://api.isctcomp.app/version/ios";

#[cfg(any(test, all(not(feature = "demo"), target_os = "ios")))]
pub(super) const APP_STORE: &str = "https://apps.apple.com/";

#[cfg(any(
    test,
    all(
        not(feature = "demo"),
        not(any(target_os = "ios", target_os = "android"))
    )
))]
const RELEASES_PAGE: &str = "https://github.com/isct-companion/isct-companion/releases/";

/// The release notes every platform's update prompt shows: the API Worker
/// serves `docs/releases/<version>.md` at the release's tag, which the release
/// checks require and the GitHub release body is written from.
#[cfg(any(test, not(feature = "demo")))]
pub(super) const RELEASE_NOTES: &str = "https://api.isctcomp.app/release-notes";
/// The longest notes file Core reads.
#[cfg(not(feature = "demo"))]
const NOTES_LIMIT: usize = 64 * 1024;

#[cfg(feature = "demo")]
pub(super) async fn fetch(
    _running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    Ok(None)
}

#[cfg(not(feature = "demo"))]
pub(super) async fn fetch(
    running: &str,
    _source: Option<String>,
) -> Result<Option<AppRelease>, AppUpdateError> {
    #[cfg(target_os = "ios")]
    let (url, select) = (IOS_LISTING, |listing: &Value, running: &str| {
        mobile_release(listing, running, APP_STORE)
    });
    #[cfg(target_os = "android")]
    let (url, select) = (ANDROID_LISTING, |listing: &Value, running: &str| {
        mobile_release(listing, running, DOWNLOADS)
    });
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let (url, select) = (_source.as_deref().unwrap_or(DESKTOP_LISTING), desktop_release);
    let listing = read_json(url).await?;
    let Some(mut release) = select(&listing, running)? else {
        return Ok(None);
    };
    release.notes = fetch_release_notes(&release.version).await;
    Ok(Some(release))
}

/// The listed version when it is newer than `running`. A listing without
/// a version was not read, so it cannot say the running one is current.
#[cfg(any(test, not(feature = "demo")))]
fn listed<'a>(listing: &'a Value, running: &str) -> Result<Option<&'a str>, AppUpdateError> {
    let version = listing
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| AppUpdateError::Network("The listing names no version.".into()))?;
    Ok(newer_release(running, version)?.then(|| version.trim_start_matches('v')))
}

/// The desktop manifest's version, offered with its release page. The signed
/// bundle it names is the native updater's to fetch and check.
#[cfg(any(
    test,
    all(
        not(feature = "demo"),
        not(any(target_os = "ios", target_os = "android"))
    )
))]
pub(crate) fn desktop_release(
    listing: &Value,
    running: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    Ok(listed(listing, running)?.map(|version| AppRelease {
        version: version.to_owned(),
        url: format!("{RELEASES_PAGE}tag/v{version}"),
        notes: Vec::new(),
    }))
}

/// A phone's listing names where to get the version: the APK on this
/// repository's releases, or the App Store page. Anywhere else is not offered.
#[cfg(any(
    test,
    all(not(feature = "demo"), any(target_os = "ios", target_os = "android"))
))]
pub(crate) fn mobile_release(
    listing: &Value,
    running: &str,
    source: &str,
) -> Result<Option<AppRelease>, AppUpdateError> {
    let Some(version) = listed(listing, running)? else {
        return Ok(None);
    };
    Ok(listing
        .get("url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with(source))
        .map(|url| AppRelease {
            version: version.to_owned(),
            url: url.to_owned(),
            notes: Vec::new(),
        }))
}

/// The changes a release's notes list, one per item: each `- ` line starts
/// one, and an indented line continues the item above. Anything else (a
/// heading, a blank line) is not a change.
pub fn release_notes(markdown: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut open = false;
    for line in markdown.lines() {
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            items.push(item.trim().to_owned());
            open = true;
        } else if open && line.starts_with(char::is_whitespace) && !line.trim().is_empty() {
            if let Some(last) = items.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    items.retain(|item| !item.is_empty());
    items
}

/// Where the notes of `version` are: only a plain release (`1.4.2`) has a
/// tag and a notes file, so nothing else names a path.
#[cfg(any(test, not(feature = "demo")))]
pub(super) fn notes_url(version: &str) -> Option<String> {
    let version = semver::Version::parse(version.trim_start_matches('v')).ok()?;
    (version.pre.is_empty() && version.build.is_empty())
        .then(|| format!("{RELEASE_NOTES}/{version}.md"))
}

/// What changed in `version`, for the update prompt. Notes that cannot be
/// read leave the prompt without them: they never hold the update back.
#[cfg(not(feature = "demo"))]
async fn fetch_release_notes(version: &str) -> Vec<String> {
    let Some(url) = notes_url(version) else {
        return Vec::new();
    };
    let read = async {
        let response = app_infra::http::client_builder()
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(app_infra::http::USER_AGENT)
            .build()
            .ok()?
            .get(&url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let bytes = app_infra::http::read_response_limited(response, NOTES_LIMIT)
            .await
            .ok()?;
        String::from_utf8(bytes).ok()
    };
    read.await
        .map(|markdown| release_notes(&markdown))
        .unwrap_or_default()
}

/// A listing. One that is not there yet (404) is a failed read like any
/// other: the release may be published before its listing is.
#[cfg(not(feature = "demo"))]
async fn read_json(url: &str) -> Result<Value, AppUpdateError> {
    let network = |error: reqwest::Error| AppUpdateError::Network(error.to_string());
    let response = app_infra::http::client_builder()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(app_infra::http::USER_AGENT)
        .build()
        .map_err(network)?
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(network)?;
    response
        .error_for_status()
        .map_err(network)?
        .json()
        .await
        .map_err(network)
}

pub(crate) fn newer_release(current: &str, available: &str) -> Result<bool, AppUpdateError> {
    let mut current = semver::Version::parse(current.trim_start_matches('v'))?;
    // A development build (`1.1.3-dev.<stamp>`) is built after the release it
    // names, so it compares as that release rather than sorting below it.
    let pre = current.pre.as_str();
    if let Some(dev) = pre.split('.').position(|id| id == "dev") {
        let base = pre.split('.').take(dev).collect::<Vec<_>>().join(".");
        current.pre = semver::Prerelease::new(&base)?;
    }
    Ok(semver::Version::parse(available.trim_start_matches('v'))? > current)
}
