//! The list of 教務Web pages the app reads and the addresses each is at.

/// 教務Web's host.
pub const HOST: &str = "kyomu0.gakumu.titech.ac.jp";

/// The 教務Web course-search page (科目申告 → 開講科目検索).
pub const KYOMU_SEARCH_PATH: &str =
    "/Titech/Student/%E7%A7%91%E7%9B%AE%E7%94%B3%E5%91%8A/PID1_0_1.aspx";

const SHINKOKU: &str = "/Titech/Student/%E7%A7%91%E7%9B%AE%E7%94%B3%E5%91%8A/";
const SEISEKI: &str = "/Titech/Student/%E6%88%90%E7%B8%BE%E9%96%B2%E8%A6%A7/";

/// The student top, whose side menu links the pages this account has.
pub const STUDENT_TOP: &str = "https://kyomu0.gakumu.titech.ac.jp/Titech/Student/";

/// A 教務Web page the app reads: its kind and every address 教務Web
/// publishes it at. The school gives each programme its own copy of some
/// pages (the 学士 grades are `PID2_0`, the 修士 ones `PID2_2`) and sends an
/// account away from a copy that is not its own, so a read asks the
/// account's student menu which one it has. The list is
/// closed: no other address is ever fetched, and each one's reader was
/// checked against a real page.
pub struct Page {
    pub kind: &'static str,
    /// Directory and file names, in the order a menu that links more than
    /// one is read in.
    pub dir: &'static str,
    files: &'static [&'static str],
    /// Linked from the student menu. The profile is not; it is one page
    /// for every programme.
    pub in_menu: bool,
}

impl Page {
    pub fn paths(&self) -> impl Iterator<Item = String> + '_ {
        self.files.iter().map(|file| format!("{}{file}", self.dir))
    }
}

/// The six pages, in menu order.
pub const PAGES: [Page; 6] = [
    Page {
        kind: "gpa",
        dir: SEISEKI,
        files: &["PID2_7.aspx"],
        in_menu: true,
    },
    Page {
        kind: "registrations",
        dir: SHINKOKU,
        files: &["PID1_0.aspx"],
        in_menu: true,
    },
    Page {
        kind: "declared",
        dir: SHINKOKU,
        // 科目から: 学士, then 修士 (issue #64).
        files: &["PID1_1.aspx", "PID1_2.aspx"],
        in_menu: true,
    },
    Page {
        kind: "profile",
        dir: "/Titech/Student/%E5%AD%A6%E7%94%9F%E6%83%85%E5%A0%B1/",
        files: &["PID4_2.aspx"],
        in_menu: false,
    },
    Page {
        kind: "grades",
        dir: SEISEKI,
        // 成績一覧: 学士, then 修士 (issue #64).
        files: &["PID2_0.aspx", "PID2_2.aspx"],
        in_menu: true,
    },
    Page {
        kind: "requirements",
        dir: SEISEKI,
        files: &["PID2_6.aspx"],
        in_menu: true,
    },
];

pub fn page(kind: &str) -> Option<&'static Page> {
    PAGES.iter().find(|page| page.kind == kind)
}

/// The page kind an approved path belongs to (case-insensitive, like the
/// school's IIS).
pub fn expected_kind(path: &str) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|page| {
            page.paths()
                .any(|approved| path.eq_ignore_ascii_case(&approved))
        })
        .map(|page| page.kind)
}

/// The first address of one of the six pages: the one a sync key is named
/// after. What a read fetches is the account's own.
pub fn page_url(kind: &str) -> Option<String> {
    page(kind)
        .and_then(|page| page.paths().next())
        .map(|path| format!("https://{HOST}{path}"))
}

#[cfg(test)]
#[path = "../../tests/school__kyomu__pages.rs"]
mod tests;
