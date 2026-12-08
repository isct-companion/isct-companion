//! The project's own pages, which every shell's About page links to: one list,
//! so a page that moves changes here once and every app follows.

use serde::Deserialize;

/// A page the About page opens in the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectLink {
    /// isctcomp.app.
    Website,
    /// The source repository.
    Source,
    /// The GNU GPL text the app is released under.
    License,
    /// The additional terms under the GPL and the notices that go with it.
    Notice,
    /// The privacy policy.
    Privacy,
    /// Isct-Data, the public repository exams and calendars come from.
    Data,
    /// Ways to support the project.
    Sponsor,
}

const REPOSITORY: &str = "https://github.com/isct-companion/isct-companion";

impl ProjectLink {
    /// The page's address. Released apps open these for years, so a page that
    /// moves keeps a redirect at its old address.
    pub fn url(self) -> String {
        match self {
            Self::Website => "https://isctcomp.app/".into(),
            Self::Source => REPOSITORY.into(),
            Self::License => format!("{REPOSITORY}/blob/main/LICENSE"),
            Self::Notice => format!("{REPOSITORY}/blob/main/docs/legal/NOTICE.md"),
            Self::Privacy => format!("{REPOSITORY}/blob/main/docs/legal/PRIVACY.md"),
            Self::Data => "https://github.com/isct-companion/Isct-Data".into(),
            Self::Sponsor => "https://isctcomp.app/sponsor/".into(),
        }
    }
}
