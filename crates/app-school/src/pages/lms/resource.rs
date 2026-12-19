//! Which file, folder or link a Moodle activity page leads to. The downloader
//! owns HTTP and disk I/O.
use app_rules::school::lms::{is_lms_origin, is_plugin_file_url, ResolvedFile, ResolvedResource};
use scraper::{Html, Selector};
use url::Url;

/// Parses a Moodle module page into a resource description. The downloader
/// owns HTTP and disk I/O; this function only understands bounded HTML.
pub(crate) fn parse_resource_page(
    html: &str,
    response_url: &Url,
    module: &str,
) -> ResolvedResource {
    if !is_lms_origin(response_url) {
        return ResolvedResource::Unresolved;
    }
    let page = Html::parse_document(html);
    let plugin_file = |raw: &str| response_url.join(raw).ok().filter(is_plugin_file_url);
    if module == "folder" {
        let Ok(selector) = Selector::parse(".foldertree a[href*='/pluginfile.php/']") else {
            return ResolvedResource::Unresolved;
        };
        let files = page
            .select(&selector)
            .filter_map(|link| {
                let url = plugin_file(link.value().attr("href")?)?;
                let name = link.text().collect::<String>().trim().to_string();
                let fallback = url
                    .path_segments()
                    .and_then(Iterator::last)
                    .unwrap_or("file")
                    .to_string();
                Some(ResolvedFile {
                    name: if name.is_empty() { fallback } else { name },
                    url: url.into(),
                })
            })
            .collect::<Vec<_>>();
        return if files.is_empty() {
            ResolvedResource::Unresolved
        } else {
            ResolvedResource::Folder { files }
        };
    }
    if module == "url" {
        let Ok(selector) = Selector::parse("#region-main a[href^='https://']") else {
            return ResolvedResource::Unresolved;
        };
        let Some(url) = page
            .select(&selector)
            .find_map(|link| response_url.join(link.value().attr("href")?).ok())
        else {
            return ResolvedResource::Unresolved;
        };
        if let Some(file) = plugin_file(url.as_str()) {
            return ResolvedResource::File { url: file.into() };
        }
        return ResolvedResource::External { url: url.into() };
    }
    for selector in [
        ".resourcecontent img[src]",
        ".resourcecontent object[data]",
        ".resourcecontent iframe[src]",
        ".resourcecontent video source[src], .resourcecontent audio source[src]",
        ".resourceworkaround a[href]",
        ".resourcecontent a[href]",
    ] {
        let Ok(selector) = Selector::parse(selector) else {
            continue;
        };
        if let Some(url) = page.select(&selector).find_map(|element| {
            element
                .value()
                .attr("src")
                .or_else(|| element.value().attr("data"))
                .or_else(|| element.value().attr("href"))
                .and_then(plugin_file)
        }) {
            return ResolvedResource::File { url: url.into() };
        }
    }
    let Ok(selector) = Selector::parse(
        "[href*='pluginfile.php'], [src*='pluginfile.php'], [data*='pluginfile.php']",
    ) else {
        return ResolvedResource::Unresolved;
    };
    if let Some(url) = page.select(&selector).find_map(|element| {
        element
            .value()
            .attr("href")
            .or_else(|| element.value().attr("src"))
            .or_else(|| element.value().attr("data"))
            .and_then(plugin_file)
    }) {
        return ResolvedResource::File { url: url.into() };
    }
    ResolvedResource::Unresolved
}

#[cfg(all(test, lms_module_captures))]
#[path = "../../tests/school__pages__lms__resource.rs"]
mod tests;
