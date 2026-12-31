//! Which file, folder or link a Moodle activity page leads to. The downloader
//! owns HTTP and disk I/O.
use super::{select_all, text_of};
use app_rules::school::lms::{is_lms_origin, is_plugin_file_url, ResolvedFile, ResolvedResource};
use scraper::{ElementRef, Html};
use url::Url;

/// Where a resource page shows or links its file, in the order it is looked
/// for.
const FILE_PLACES: [&str; 6] = [
    ".resourcecontent img[src]",
    ".resourcecontent object[data]",
    ".resourcecontent iframe[src]",
    ".resourcecontent video source[src], .resourcecontent audio source[src]",
    ".resourceworkaround a[href]",
    ".resourcecontent a[href]",
];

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
    let root = page.root_element();
    let found = match module {
        "folder" => folder(root, response_url),
        "url" => link(root, response_url),
        _ => file(root, response_url),
    };
    found.unwrap_or(ResolvedResource::Unresolved)
}

fn folder(root: ElementRef<'_>, page: &Url) -> Option<ResolvedResource> {
    let files: Vec<ResolvedFile> = select_all(root, ".foldertree a[href*='/pluginfile.php/']")
        .into_iter()
        .filter_map(|link| {
            let url = plugin_file(page, link.value().attr("href")?)?;
            let name = text_of(link).trim().to_string();
            let fallback = url.path_segments().and_then(Iterator::last);
            Some(ResolvedFile {
                name: if name.is_empty() {
                    fallback.unwrap_or("file").to_string()
                } else {
                    name
                },
                url: url.into(),
            })
        })
        .collect();
    (!files.is_empty()).then_some(ResolvedResource::Folder { files })
}

/// A URL module's address, which may be a file of the LMS.
fn link(root: ElementRef<'_>, page: &Url) -> Option<ResolvedResource> {
    let url = select_all(root, "#region-main a[href^='https://']")
        .into_iter()
        .find_map(|link| page.join(link.value().attr("href")?).ok())?;
    Some(match plugin_file(page, url.as_str()) {
        Some(file) => ResolvedResource::File { url: file.into() },
        None => ResolvedResource::External { url: url.into() },
    })
}

fn file(root: ElementRef<'_>, page: &Url) -> Option<ResolvedResource> {
    let address = |element: ElementRef<'_>, attributes: [&str; 3]| {
        let value = element.value();
        let raw = attributes.iter().find_map(|name| value.attr(name))?;
        plugin_file(page, raw)
    };
    let shown = FILE_PLACES
        .iter()
        .flat_map(|place| select_all(root, place))
        .find_map(|element| address(element, ["src", "data", "href"]));
    let url = shown.or_else(|| {
        select_all(
            root,
            "[href*='pluginfile.php'], [src*='pluginfile.php'], [data*='pluginfile.php']",
        )
        .into_iter()
        .find_map(|element| address(element, ["href", "src", "data"]))
    })?;
    Some(ResolvedResource::File { url: url.into() })
}

fn plugin_file(page: &Url, raw: &str) -> Option<Url> {
    page.join(raw).ok().filter(is_plugin_file_url)
}

#[cfg(all(test, lms_module_captures))]
#[path = "../../tests/school__pages__lms__resource.rs"]
mod tests;
