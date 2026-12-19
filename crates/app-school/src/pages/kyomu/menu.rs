//! Which address of each student page an account has, by its student menu.
use crate::pages::SchoolParseError;
use app_rules::school::kyomu::{page, Page, HOST, PAGES};
use url::Url;

/// What the student menu (`#ctl00_sideMenu1_pnlStudent`) links to on
/// 教務Web, as paths. Only where the links point is read: their ids and
/// words differ between programmes (成績一覧 is `HyperLink39` for a 学士
/// account, `HyperLink8` for a 修士 one), the addresses of each page do not
/// leave [`PAGES`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Menu {
    paths: Vec<String>,
}

impl Menu {
    /// The menu of the page at `url`. A page without one is not a student
    /// page of a signed-in account, or the menu's markup changed.
    pub(crate) fn read(url: &str, html: &str) -> Result<Self, SchoolParseError> {
        let base = Url::parse(url).map_err(|_| "the student menu's address is invalid")?;
        let document = scraper::Html::parse_document(html);
        let panel = scraper::Selector::parse("#ctl00_sideMenu1_pnlStudent")
            .map_err(|_| "bad student menu selector")?;
        let links = scraper::Selector::parse("a[href]").map_err(|_| "bad student menu selector")?;
        let panel = document
            .select(&panel)
            .next()
            .ok_or("教務Web's student menu is missing")?;
        let paths = panel
            .select(&links)
            .filter_map(|link| base.join(link.value().attr("href")?.trim()).ok())
            .filter(|url| url.host_str() == Some(HOST))
            .map(|url| url.path().to_string())
            .collect();
        Ok(Self { paths })
    }

    fn links(&self, path: &str) -> bool {
        self.paths
            .iter()
            .any(|linked| linked.eq_ignore_ascii_case(path))
    }

    /// The address of `kind` this account has: the first of its addresses
    /// the menu links. A menu linking none of them is an error that names
    /// the menu's other links in the page's directory, so a programme with
    /// an address of its own shows it in the log instead of being guessed.
    pub(crate) fn url(&self, kind: &str) -> Result<String, SchoolParseError> {
        let page = page(kind).ok_or("unknown 教務Web page")?;
        let found = match page.in_menu {
            false => page.paths().next(),
            true => page.paths().find(|path| self.links(path)),
        };
        if let Some(path) = found {
            return Ok(format!("https://{HOST}{path}"));
        }
        let known: Vec<String> = PAGES.iter().flat_map(Page::paths).collect();
        let mut others: Vec<&str> = self
            .paths
            .iter()
            .filter(|path| {
                path.to_ascii_lowercase()
                    .starts_with(&page.dir.to_ascii_lowercase())
                    && !known.iter().any(|known| known.eq_ignore_ascii_case(path))
            })
            .map(String::as_str)
            .collect();
        others.sort_unstable();
        others.dedup();
        others.truncate(8);
        Err(format!(
            "教務Web's student menu links no known address of the {kind} page (other links there: {})",
            if others.is_empty() { "none".into() } else { others.join(", ") }
        )
        .into())
    }
}
