//! Where the app sends the person outside itself: the project's own pages, one
//! list for every shell's About page, and the feedback form. Nothing here
//! opens a page or reads the person's data.

pub mod feedback;

use serde::Deserialize;

/// A page the About page opens in the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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
    /// The website's page of the public data exams and calendars come from.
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
            Self::Privacy => "https://isctcomp.app/privacy/".into(),
            Self::Data => "https://isctcomp.app/data/".into(),
            Self::Sponsor => "https://isctcomp.app/sponsor/".into(),
        }
    }
}
