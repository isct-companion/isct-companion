//! Each site's SSO: from the identity's cookies to the site's own signed-in
//! page, with no password.
use super::{
    super::{
        login::{self, GETACCESS_START, KYOMU_ENTRY, KYOMU_STUDENT, LMS_HOME},
        walk::{is_lms_policy, Page, Step, Walk, WalkError},
        Inner, Snapshot,
    },
    Instance, Site,
};
use crate::{
    hosts::{Host, NetError},
    pages::{
        kyomu::form,
        login::{self as pages, ResourceList, SciencePage, TokyoPage},
        maintenance_notice,
    },
    session::auth::SchoolAuthProfile,
};
use app_rules::school::kyomu::KYOMU_SEARCH_PATH;
use std::sync::{Arc, Mutex, PoisonError};
use url::Url;

/// How a verification's SSO ended.
pub(in crate::session) enum Walked {
    /// It reached the site: the snapshot with what the school set on the way.
    Ready(Snapshot),
    /// It reached the identity provider's sign-in page.
    SignIn,
    Failed,
}

pub(super) enum Sso {
    Ready,
    /// The SSO reached the identity provider's sign-in page.
    SignIn,
    Failed(NetError),
}

pub(in crate::session) enum SsoError {
    SignIn,
    Walk(WalkError),
}

impl From<WalkError> for SsoError {
    fn from(error: WalkError) -> Self {
        Self::Walk(error)
    }
}

/// The LMS's SSO: the dashboard, through Extic and the SAML hand-off. Only
/// the dashboard with the log-out action proves the session: the first LMS
/// answer already sets a guest `MoodleSession`. `Some` is a maintenance
/// notice.
pub(in crate::session) async fn lms_sso(walk: &Walk<'_>) -> Result<Option<String>, SsoError> {
    let home = Url::parse(LMS_HOME).map_err(|_| WalkError::Off("bad LMS address"))?;
    let mut page = walk.get(home, None).await?;
    for _ in 0..4 {
        if let Some(notice) = maintenance_notice(&page.url, &page.html) {
            return Ok(Some(notice));
        }
        match pages::science(&page.html, page.url.as_str()) {
            SciencePage::Saml(form) => page = login::saml(walk, &form, &page).await?,
            SciencePage::Credentials(_) | SciencePage::Totp(_) | SciencePage::EmailOtp => {
                return Err(SsoError::SignIn)
            }
            SciencePage::Other => break,
        }
    }
    if let Some(notice) = maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    // The session holds, and a new sign-in would stop at the same page:
    // no verdict until the person agrees. Checked first, as the sign-in
    // does (`login::science_flow`).
    if is_lms_policy(&page.url) {
        return Err(WalkError::Off("the LMS asks to agree to its site policies").into());
    }
    if Host::of(&page.url) == Some(Host::Moodle) && page.html.contains("login/logout.php") {
        return Ok(None);
    }
    if Host::of(&page.url) == Some(Host::ScienceAccount) {
        return Err(SsoError::SignIn);
    }
    Err(WalkError::Off("the LMS did not open its dashboard").into())
}

/// The Tokyo Tech identity's check (`approach/getaccess-cert-page-redirect`): GetAccess's resource list
/// opened with it. `Some` is a maintenance notice.
pub(in crate::session) async fn getaccess_sso(walk: &Walk<'_>) -> Result<Option<String>, SsoError> {
    let list = Url::parse(GETACCESS_START).map_err(|_| WalkError::Off("bad GetAccess address"))?;
    let page = walk.get(list, None).await?;
    if let Some(notice) = maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    match pages::resource_list(&page.html, page.url.as_str()) {
        ResourceList::SignedIn => Ok(None),
        ResourceList::SignedOut => Err(SsoError::SignIn),
        ResourceList::Unknown => {
            Err(WalkError::Off("GetAccess did not show the portal menu").into())
        }
    }
}

/// 教務Web's SSO: its sign-in entry, through GetAccess, to the student top.
/// The English instance then posts the header's switch to English, so every
/// later page of that server session is English. `Some` is a maintenance
/// notice.
async fn kyomu_sso(walk: &Walk<'_>, english: bool) -> Result<Option<String>, SsoError> {
    let entry = Url::parse(KYOMU_ENTRY).map_err(|_| WalkError::Off("bad 教務Web address"))?;
    let page = walk.get(entry, None).await?;
    if let Some(notice) = maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    if Host::of(&page.url) != Some(Host::Kyomu) || !page.url.path().starts_with(KYOMU_STUDENT) {
        return match pages::resource_list(&page.html, page.url.as_str()) {
            ResourceList::SignedOut => Err(SsoError::SignIn),
            // The portal menu: the identity holds and 教務Web did not take
            // it, which is 教務Web's failure, not the account's (approach/getaccess-cert-page-redirect).
            ResourceList::SignedIn => {
                Err(WalkError::Off("教務Web sent the sign-in to the portal menu").into())
            }
            ResourceList::Unknown => match pages::tokyo(&page.html, page.url.as_str()) {
                TokyoPage::Other
                    if matches!(
                        Host::of(&page.url),
                        Some(Host::Kyomu | Host::GetAccess | Host::GetAccessRouter)
                    ) =>
                {
                    Err(WalkError::Off("教務Web did not open the student top").into())
                }
                _ => Err(SsoError::SignIn),
            },
        };
    }
    if english {
        return to_english(walk, &page).await;
    }
    Ok(None)
}

/// Posts the course search page's language link, the switch the English
/// catalog reads were proven on. The student top offers the same link, but
/// switching there left the search page in Japanese (every English
/// department read refused its columns).
async fn to_english(walk: &Walk<'_>, page: &Page) -> Result<Option<String>, SsoError> {
    let search = page
        .url
        .join(KYOMU_SEARCH_PATH)
        .map_err(|_| WalkError::Off("bad 教務Web search address"))?;
    let page = walk.get(search, Some(page.url.clone())).await?;
    if let Some(notice) = maintenance_notice(&page.url, &page.html) {
        return Ok(Some(notice));
    }
    let (url, html) = (page.url, page.html);
    let fields = form::language_postback(&html, form::TO_ENGLISH)
        .ok_or(WalkError::Off("the 教務Web language links changed"))?;
    log::info!(target: "app_school::session", "step: 教務Web in English");
    match walk.post(&url, &fields, &url, false).await? {
        Step::Page(page) => Ok(maintenance_notice(&page.url, &page.html)),
        Step::Redirect(to) if Host::of(&to) == Some(Host::Kyomu) => {
            let page = walk.get(to, Some(url)).await?;
            Ok(maintenance_notice(&page.url, &page.html))
        }
        Step::Redirect(_) => Err(SsoError::SignIn),
    }
}

impl Inner {
    /// One SSO of `profile`'s account from a new jar holding `snapshot`
    /// (the LMS for Science Tokyo, GetAccess's resource list for Tokyo Tech:
    /// `approach/getaccess-cert-page-redirect`), keeping the identity cookies the school sets on the way: a
    /// verification
    /// (`identity::verify`). Nothing of it is installed as a site instance.
    pub(in crate::session) async fn check_sso(
        &self,
        profile: SchoolAuthProfile,
        snapshot: &Snapshot,
    ) -> Walked {
        let jar = Mutex::new(snapshot.jar());
        let captured = Mutex::new(snapshot.cookies.clone());
        let hosts: &[Host] = match profile {
            SchoolAuthProfile::Science => &[Host::ScienceAccount],
            SchoolAuthProfile::TokyoTech => &[Host::GetAccess, Host::GetAccessRouter],
        };
        let walk = Walk::new(self.transport.as_ref(), &jar).capturing(hosts, &captured);
        // Tokyo Tech's identity is GetAccess's to judge (approach/getaccess-cert-page-redirect): a
        // maintenance page there pauses no site of the account.
        let (site, ended) = match profile {
            SchoolAuthProfile::Science => (Some(Site::Lms), lms_sso(&walk).await),
            SchoolAuthProfile::TokyoTech => (None, getaccess_sso(&walk).await),
        };
        match ended {
            Ok(None) => {
                let lines = captured
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner);
                Walked::Ready(Snapshot::from_responses(lines, app_infra::clock::now()))
            }
            Err(SsoError::SignIn) => Walked::SignIn,
            Ok(Some(notice)) => {
                if let Some(site) = site {
                    self.under_maintenance(site, notice);
                }
                Walked::Failed
            }
            // The network, an unknown page: no verdict.
            Err(SsoError::Walk(_)) => Walked::Failed,
        }
    }

    pub(super) async fn sso(&self, site: Site, instance: &Arc<Instance>) -> Sso {
        let walk = Walk::new(self.transport.as_ref(), instance.as_ref());
        let ended = match site {
            Site::Lms => lms_sso(&walk).await,
            Site::Kyomu => kyomu_sso(&walk, false).await,
            Site::KyomuEnglish => kyomu_sso(&walk, true).await,
        };
        if matches!(ended, Ok(None) | Err(SsoError::SignIn)) {
            self.recovered(site);
        }
        match ended {
            Ok(Some(notice)) => Sso::Failed(self.under_maintenance(site, notice)),
            Ok(None) => Sso::Ready,
            Err(SsoError::SignIn) => Sso::SignIn,
            Err(SsoError::Walk(WalkError::Net(error))) => Sso::Failed(error),
            Err(SsoError::Walk(WalkError::Http(status))) => Sso::Failed(NetError::Http(status)),
            Err(SsoError::Walk(WalkError::RateLimited(_))) => Sso::Failed(NetError::Http(429)),
            Err(SsoError::Walk(WalkError::Off(what))) => {
                log::warn!(target: "app_school::session", "{site:?} SSO: {what}");
                Sso::Failed(NetError::Invalid(what.into()))
            }
        }
    }
}
