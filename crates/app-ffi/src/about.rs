//! The project's pages the About page opens; Core keeps the addresses.

use app_core::about::ProjectLink as CoreLink;

/// A page the About page opens in the browser (Core's `ProjectLink`).
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum ProjectLink {
    Website,
    Source,
    License,
    Notice,
    Privacy,
    Data,
    Sponsor,
}

/// The page's address.
#[uniffi::export]
pub fn project_link_url(link: ProjectLink) -> String {
    match link {
        ProjectLink::Website => CoreLink::Website,
        ProjectLink::Source => CoreLink::Source,
        ProjectLink::License => CoreLink::License,
        ProjectLink::Notice => CoreLink::Notice,
        ProjectLink::Privacy => CoreLink::Privacy,
        ProjectLink::Data => CoreLink::Data,
        ProjectLink::Sponsor => CoreLink::Sponsor,
    }
    .url()
}
