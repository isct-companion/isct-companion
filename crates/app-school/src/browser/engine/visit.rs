//! What a view or popup remembers of where it is and where it was going, and
//! where a page of a sign-in's trip has got to.

use super::*;
use crate::browser::policy::reopen_url;
use app_infra::web_view::signs_out;

/// The last page of a view's or popup's visit that the App's Reload opens
/// again.
#[derive(Clone, Debug, Default)]
pub(super) struct Visit {
    /// The last school page that arrived, however it was reached, as
    /// `reopen_url` keeps it: the page itself, without its fragment or what
    /// would act or leak. Reload opens it with a GET, so a page a form
    /// produced is reopened by its address and the form is never sent
    /// again. Memory only: the restore record on disk is narrower.
    last: Option<Url>,
    /// Where the view is going, until a page arrives: the page an App link,
    /// the person or the page itself asked for. With `last` this is the
    /// view's own page, which a sign-in on the way comes back to (`landed`).
    asked: Option<Url>,
    /// The view follows a link through the identity provider, whose end Core
    /// does not know: the page it ends on is the one asked for.
    through: bool,
    /// The automatic recovery was used, up to this generation of the
    /// account's identity: the person's own navigation, an App action or a
    /// newer identity (they signed in again in Settings) allows another.
    spent: Option<u64>,
    /// The person brought this sign-in page about, or wants it: no automatic
    /// recovery until a school page arrives or they act again.
    hold: bool,
    /// The person chose "Sign in manually" here: until `hold` ends, no panel
    /// covers the sign-in pages they go through.
    pub(super) by_hand: bool,
    /// The page is a sign-in page and the account's saved credentials may
    /// sign it in: the manual way out when the automatic one got stuck.
    pub(super) offer: bool,
    /// The LMS activity whose work the page on screen hands in.
    handing_in: Option<u64>,
    /// A page of the identity provider's trip arrived since the last site
    /// page: the next school page is a sign-in's landing.
    hopped: bool,
    /// The person is asked to sign in here: a sign-in page arrived since the
    /// last site page or the last navigation Core sent.
    signing_in: bool,
}

/// A page of the trip through the identity provider or a sign-in route:
/// the next site page that arrives after one is a sign-in's landing, whose
/// identity Core reads back.
pub(super) fn is_hop(url: &Url) -> bool {
    (on_provider(url) && !is_portal_page(url)) || is_login_url(url)
}

/// Whether `url`, in a view of `site`, is a school page past every sign-in:
/// no page of the trip, of no outside site, where the view was going.
pub(super) fn signed_in_page(site: SchoolSite, url: &Url) -> bool {
    !is_hop(url)
        && !outside_school(url.as_str())
        && Landing::of(site, url) == Some(Landing::Arrived)
}

fn on_provider(url: &Url) -> bool {
    url.host_str()
        .and_then(SchoolAuthProfile::for_auth_host)
        .is_some()
}

/// The identity provider also hosts these two ordinary portal pages, where a
/// trip ends in any site's view.
fn is_portal_page(url: &Url) -> bool {
    [SchoolSite::SciencePortal, SchoolSite::TokyoPortal]
        .iter()
        .filter_map(|site| Url::parse(site.start_url()).ok())
        .any(|entry| entry.origin() == url.origin() && entry.path() == url.path())
}

/// What a page that arrived means for its view or popup.
pub(super) enum Arrival {
    /// It ended a sign-in on another page than the view's own, which opens
    /// instead.
    Elsewhere { own: Url },
    Here {
        /// It ended a sign-in the school accepted.
        signed_in: bool,
        /// The LMS activity whose hand-in page the view left.
        left_hand_in: Option<u64>,
    },
}

impl Visit {
    /// The page `url` arrived in a view of `site`.
    pub(super) fn arrive(&mut self, site: SchoolSite, url: &Url) -> Arrival {
        if let Some(own) = self.landed(site, url) {
            return Arrival::Elsewhere { own };
        }
        Arrival::Here {
            signed_in: self.signs_in(site, url),
            left_hand_in: self.arrived(url),
        }
    }

    /// The view or popup asks to navigate; a rule table allowed it.
    pub(super) fn requested(&mut self, request: &NavigationRequest) {
        if !request.main_frame {
            return;
        }
        let url = &request.url;
        let submits_sign_in =
            matches!(request.kind, NavigationKind::FormSubmit) && is_sign_in_page(url);
        if submits_sign_in {
            self.hold();
            return;
        }
        if matches!(request.kind, NavigationKind::BackForward) || signs_out(url) {
            self.leave();
            return;
        }
        let link = matches!(request.kind, NavigationKind::Link);
        // A sign-in page's script goes on with the gesture that sent the
        // form: only a link there is the person's.
        if link || !self.signing_in {
            if (request.user_gesture || link) && !is_sign_in_page(url) {
                self.allow();
            }
            self.goes(url, matches!(request.kind, NavigationKind::FormSubmit));
        }
    }

    /// The view sets out for `url`. A redirect to the sign-in on the way
    /// changes nothing. A site's own login route and a form's answer are no
    /// page to come back to: the page on screen is.
    fn goes(&mut self, url: &Url, form: bool) {
        let hop = is_hop(url);
        if hop && self.asked.is_some() {
            return;
        }
        if hop && on_provider(url) && !is_sign_in_page(url) {
            self.through = true;
        } else if hop || form {
            self.asked = self.last.clone();
        } else {
            self.ask(url);
        }
    }

    /// Whether `url`, about to arrive in a view of `site`, ends a sign-in the
    /// school accepted: the first page after the trip through the identity
    /// provider, on a school site. One the person left the trip for (an
    /// outside link on the sign-in page) says nothing of the session.
    fn signs_in(&self, site: SchoolSite, url: &Url) -> bool {
        self.hopped && signed_in_page(site, url)
    }

    /// The page to open instead of `url`, which ends a sign-in in a view of
    /// `site`: the view's own (`reopen`), wherever the school sent it. All
    /// views of an account share the identity provider's one session, which
    /// also holds where a sign-in returns to, so a view that loads meanwhile
    /// takes that over (`p4jdj5`). Core's own navigation is never sent back,
    /// so nothing loops.
    fn landed(&mut self, site: SchoolSite, url: &Url) -> Option<Url> {
        if !self.signing_in || self.through || !self.signs_in(site, url) {
            return None;
        }
        let own = self
            .reopen(site)
            .filter(|own| reopen_url(url.as_str()).as_ref() != Some(own))?;
        self.offer = false;
        Some(own)
    }

    /// Core sends the view somewhere itself: no sign-in of the person's ends
    /// there.
    pub(super) fn sent(&mut self) {
        self.signing_in = false;
    }

    /// What the view was going to turned out to be a file: it stays on its
    /// page.
    pub(super) fn stayed(&mut self) {
        self.asked = None;
        self.through = false;
    }

    /// Where the view is going: what a sign-in on the way comes back to. One
    /// Core cannot open again ends wherever it ends.
    pub(super) fn ask(&mut self, url: &Url) {
        self.asked = reopen_url(url.as_str());
        self.through = self.asked.is_none();
    }

    /// The person's action: another automatic recovery may run.
    pub(super) fn allow(&mut self) {
        self.spent = None;
        self.hold = false;
        self.by_hand = false;
    }

    pub(super) fn hold(&mut self) {
        self.hold = true;
    }

    /// The person left where the view was going (Back, a sign-out).
    pub(super) fn leave(&mut self) {
        self.hold();
        self.stayed();
    }

    /// The recovery runs, or ended, with the identity of `generation`.
    pub(super) fn spend(&mut self, generation: u64) {
        self.spent = Some(generation);
    }

    pub(super) fn held(&self) -> bool {
        self.hold
    }

    pub(super) fn spent(&self) -> bool {
        self.spent.is_some()
    }

    /// Whether the automatic recovery may run while the account's identity is
    /// `generation`, with a page to return to.
    pub(super) fn recovers(&self, generation: u64) -> bool {
        self.spent != Some(generation)
            && !self.hold
            && (self.last.is_some() || self.asked.is_some())
    }

    /// A main-frame page arrived. The identity provider's pages and sign-in
    /// routes leave the visit as it was. Answers the LMS activity whose
    /// hand-in page it left: what the person did there may have changed it.
    fn arrived(&mut self, url: &Url) -> Option<u64> {
        self.offer = false;
        self.hopped = is_hop(url);
        self.signing_in |= is_sign_in_page(url);
        if self.hopped {
            return None;
        }
        self.signing_in = false;
        self.hold = false;
        self.by_hand = false;
        self.stayed();
        if let Some(last) = reopen_url(url.as_str()) {
            self.last = Some(last);
        }
        let now = crate::browser::submission::handing_in(url);
        std::mem::replace(&mut self.handing_in, now).filter(|left| Some(*left) != now)
    }

    /// The view's own page, which the App's Reload and a finished sign-in
    /// open: the one it is going to, or else the last recorded. While none is
    /// (the view opened on the sign-in page, or only on pages that are no
    /// school site's), it is `site`'s start page: the one address
    /// known to open with a GET, where the engine's own reload might send a
    /// form again.
    pub(super) fn reopen(&self, site: SchoolSite) -> Option<Url> {
        self.asked
            .clone()
            .or_else(|| self.last.clone())
            .or_else(|| Url::parse(site.start_url()).ok())
    }
}

/// Where a page of an operation's navigation arrived.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Landing {
    /// The identity provider's sign-in page.
    SignIn,
    /// The site's own sign-in page: its session ended, and its entry page
    /// signs in with the account (`signed_out_site`).
    SignedOut,
    /// Anywhere else but the provider's hand-off pages.
    Arrived,
    Failed,
}

impl Landing {
    /// Where `url` is for a view of `site`; `None` on a hand-off page.
    pub(super) fn of(site: SchoolSite, url: &Url) -> Option<Self> {
        if is_identity_login(url) {
            return Some(Self::SignIn);
        }
        if signed_out_site(url) == Some(site) {
            return Some(Self::SignedOut);
        }
        // The provider's own site (the Science Tokyo portal on Extic) and
        // the portal pages it hosts are destinations; its other pages are
        // the trip, the portal's own hand-off included.
        if on_provider(url)
            && !is_portal_page(url)
            && (SchoolSite::for_url(url.as_str()) != Some(site) || is_login_url(url))
        {
            return None;
        }
        Some(Self::Arrived)
    }
}
