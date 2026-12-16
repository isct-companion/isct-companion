//! Web operations: the one way Core signs a school view in, as a browser
//! would treat a sign-in: open the page first, and act only when the page
//! lands on the identity provider's sign-in page.
//!
//! An operation starts from an App link that opens a new target (`Go`, a
//! `Return` taken as one, a view's first page), from the App's Reload while
//! the page in front is a known sign-in page, or from that page reaching the
//! view or popup on screen by itself (`Landed`). The last runs once per
//! `Visit::spent`: only the person's own navigation or an App action allows
//! another, so a page that keeps going back to the sign-in page cannot keep
//! sending the password. It does not run after the person's Back, their own
//! sign-out, a form they submit on the sign-in page, an unsigned entry or
//! "Cancel, I'll sign in myself" (`Visit::hold`).
//!
//! A Reload's operation, like the App's Reload anywhere else, opens the last
//! school page of the visit with a GET (`Visit`), on every platform: no
//! form is ever sent again.
//!
//! An operation carries its id, its view (or the popup in front), the account
//! and storage generations it began in, and one deadline. A new navigation of
//! the view, closing it, or a sign-out or reset supersede it; repeated
//! Reloads join it. It sends the password at most once: getting the identity
//! ready may sign in, and then it never signs in again; only when a verified
//! identity was written and the page still lands on the sign-in page does it
//! sign in, write and open the target once more. The network, maintenance
//! and the store's failures never send a password. While it recovers the view
//! is covered and the person may cancel. The platform answers a write well
//! within `WEB_STORE_LIMIT`; one that did not is a failure of the store, and
//! the sessions' queue keeps everything behind it in order.

use super::*;
use crate::school_session::{SchoolSessionState, WebStop, WEB_OPERATION_DEADLINE};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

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
    by_hand: bool,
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

impl Visit {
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
        if matches!(request.kind, NavigationKind::BackForward) || is_logout_url(url) {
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
    pub(super) fn signs_in(&self, site: SchoolSite, url: &Url) -> bool {
        self.hopped && signed_in_page(site, url)
    }

    /// The page to open instead of `url`, which ends a sign-in in a view of
    /// `site`: the view's own (`reopen`), wherever the school sent it. All
    /// views of an account share the identity provider's one session, which
    /// also holds where a sign-in returns to, so a view that loads meanwhile
    /// takes that over (`p4jdj5`). Core's own navigation is never sent back,
    /// so nothing loops.
    pub(super) fn landed(&mut self, site: SchoolSite, url: &Url) -> Option<Url> {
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
    pub(super) fn arrived(&mut self, url: &Url) -> Option<u64> {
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
        let now = super::super::submission::handing_in(url);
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
        // the trip.
        if on_provider(url)
            && !is_portal_page(url)
            && SchoolSite::for_url(url.as_str()) != Some(site)
        {
            return None;
        }
        Some(Self::Arrived)
    }
}

/// The operation running for a view.
pub(super) struct WebOp {
    id: u64,
    /// The view or popup it navigates.
    pub(super) browser: BrowserId,
    cancel: CancellationToken,
    /// The navigation it sent, whose pages it waits for.
    action: Option<ActionId>,
    landed: mpsc::UnboundedSender<Landing>,
    /// It covers the view now.
    pub(super) covering: bool,
}

impl WebOp {
    pub(super) fn cancel(&self) {
        self.cancel.cancel();
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }
}

/// What starts an operation.
pub(super) enum Start {
    /// An App link to this target.
    Go(Url),
    /// The App's Reload on a sign-in page: it opens the visit's last page
    /// (`Visit::reopen`).
    Reload,
    /// The page on screen reached the sign-in page by itself; opens the same
    /// page as Reload.
    Landed,
}

struct Plan {
    id: u64,
    site: SchoolSite,
    browser: BrowserId,
    profile: SchoolAuthProfile,
    account: u64,
    storage: u64,
    /// Where it opens, with a GET, once the identity is written.
    target: Url,
    /// An App link: it opens the target first, and recovers only if that
    /// lands on the sign-in page.
    open_first: bool,
    /// Its cancel: a write it queued that has not reached the platform yet
    /// is dropped once it is cancelled.
    cancel: CancellationToken,
    /// The person's own Reload or sign-in button: it may go through a pause
    /// after a failure, and writes the identity even while they sign in by
    /// hand in another view (`shared::by_hand`).
    explicit: bool,
}

fn problem(stop: WebStop) -> Option<SchoolWebProblem> {
    match stop {
        WebStop::Unreachable => Some(SchoolWebProblem::Unreachable),
        WebStop::Rejected => Some(SchoolWebProblem::Rejected),
        WebStop::NeedsWeb | WebStop::NotConfigured => Some(SchoolWebProblem::StillSignIn),
        WebStop::Storage => Some(SchoolWebProblem::Storage),
        // Superseded, or nothing Core could write: nothing to say.
        WebStop::Stale | WebStop::Unsupported => None,
    }
}

impl SchoolWebProblem {
    /// The panel that says it; a `hold` nobody goes through says why and
    /// until when instead, and offers no action.
    pub(super) fn panel(self, hold: Option<&Hold>) -> SchoolWebAccess {
        let (problem, title, action) = match (hold, self) {
            (Some(hold), _) if hold.problem.kind == SchoolSignInProblemKind::RateLimited => {
                (Self::Unreachable, "web.signIn.rateLimited", None)
            }
            (Some(_), _) => (Self::Unreachable, "web.signIn.failurePause", None),
            (_, Self::Unreachable) => {
                (self, "web.signIn.unreachable", Some(SchoolWebAction::Retry))
            }
            (_, Self::Rejected) => (
                self,
                "web.signIn.rejected",
                Some(SchoolWebAction::UpdatePassword),
            ),
            (_, Self::Storage) => (self, "web.signIn.storage", None),
            (_, Self::StillSignIn) => (self, "web.signIn.stillSignIn", None),
        };
        SchoolWebAccess::Problem {
            problem,
            title: title.into(),
            time: hold.map(|hold| hold.until),
            action,
        }
    }
}

impl ViewState {
    pub(super) fn signing_in(&self) -> bool {
        self.op.as_ref().is_some_and(|op| op.covering)
    }

    /// Whether Core keeps the view out of sight now: signing it in, or what
    /// the last operation left to say, whose panel takes the page's place
    /// until the person signs in manually (`cancel_sign_in`) or another page
    /// arrives (`hhdakh`).
    pub(super) fn wants_cover(&self) -> bool {
        self.signing_in() || self.problem.is_some()
    }
}

impl Inner {
    /// Starts an operation for `site`'s view, superseding the one running.
    pub(super) fn start(
        self: &Arc<Self>,
        site: SchoolSite,
        browser: BrowserId,
        profile: SchoolAuthProfile,
        start: Start,
    ) {
        let id = self.next_action.fetch_add(1, Ordering::Relaxed);
        let cancel = CancellationToken::new();
        let (landed, receiver) = mpsc::unbounded_channel();
        let open_first = matches!(start, Start::Go(_));
        let explicit = matches!(start, Start::Reload);
        // A recovery stays covered until its page arrives; an App link shows
        // its page unless that page asks for a sign-in.
        let covering = !open_first;
        let generation = self.sessions.identity_generation(profile);
        let planned = self.state.with(|state| {
            let visit = state.visit_mut(browser)?;
            if !matches!(start, Start::Landed) {
                visit.allow();
            }
            if covering {
                visit.spend(generation);
            }
            let target = match start {
                Start::Go(url) => url,
                Start::Reload | Start::Landed => visit.reopen(site)?,
            };
            let view = state.views.get_mut(&site)?;
            view.problem = None;
            let previous = view.op.replace(WebOp {
                id,
                browser,
                cancel: cancel.clone(),
                action: None,
                landed,
                covering,
            });
            Some((target, previous))
        });
        let Some((target, previous)) = planned else {
            return;
        };
        if let Some(previous) = previous {
            previous.cancel();
        }
        log::info!(target: "app_core::school_browser", "web operation {id} started site={site:?} open_first={open_first}");
        let plan = Plan {
            id,
            site,
            browser,
            profile,
            account: self.sessions.account_generation(profile),
            storage: self.sessions.web_storage(),
            target,
            open_first,
            explicit,
            cancel: cancel.clone(),
        };
        self.sync_cover(site);
        self.publish_page(site);
        let inner = self.clone();
        let _entered = self.runtime.enter();
        let started = self.tasks.spawn(async move {
            inner.run(plan, receiver, cancel).await;
        });
        if !started {
            self.finish(site, id, None);
        }
    }

    async fn run(
        self: Arc<Self>,
        plan: Plan,
        mut landed: mpsc::UnboundedReceiver<Landing>,
        cancel: CancellationToken,
    ) {
        let ended = tokio::select! {
            biased;
            _ = cancel.cancelled() => Some(None),
            _ = self.tasks.closed() => Some(None),
            ended = tokio::time::timeout(WEB_OPERATION_DEADLINE, self.operate(&plan, &mut landed)) => ended.ok(),
        };
        let problem = match ended {
            Some(problem) => problem,
            // Out of time: a view still covered never got its sign-in.
            None => self
                .state
                .with(|state| {
                    state
                        .views
                        .get(&plan.site)
                        .and_then(|view| view.op.as_ref())
                        .is_some_and(|op| op.id == plan.id && op.covering)
                })
                .then_some(SchoolWebProblem::Unreachable),
        };
        self.finish(plan.site, plan.id, problem);
    }

    async fn operate(
        self: &Arc<Self>,
        plan: &Plan,
        landed: &mut mpsc::UnboundedReceiver<Landing>,
    ) -> Option<SchoolWebProblem> {
        // ① An App link: its page, with what Core can write without asking the
        // school first (`write_first`). Most pages end here.
        if plan.open_first {
            #[cfg_attr(not(feature = "web-cookie-records"), allow(unused_variables))]
            let unverified = self.write_first(plan).await;
            if !self.still(plan) {
                return None;
            }
            match self.open_and_land(plan, landed).await? {
                Landing::SignIn => {}
                Landing::SignedOut => return self.still_signed_out(plan),
                Landing::Arrived | Landing::Failed => return None,
            }
            // The identity it wrote led to the identity provider's sign-in
            // page: that identity is no identity, and step ② signs in at once.
            // A site's own sign-in page (above) proves nothing of it.
            #[cfg(feature = "web-cookie-records")]
            if let Ok(Some(generation)) = unverified {
                self.sessions.cold_refused(plan.profile, generation).await;
            }
            // Nothing saved to sign in with: the page is the person's.
            if !self.configured(plan) {
                return None;
            }
            self.take_over(plan);
        }
        // The person signs in by hand in another view of the account: the
        // shared session is theirs until that view lands or leaves; no
        // identity is got or written for it but by their own action.
        if self.held(plan) {
            log::info!(target: "app_core::school_browser", "web operation {} leaves the page: a sign-in by hand runs in another view", plan.id);
            return None;
        }
        // ② The identity: as it is, verified, or signed in (the one chance).
        let ready = match self.sessions.prepare_web(plan.profile, plan.explicit).await {
            Ok(ready) => ready,
            Err(stop) => return problem(stop),
        };
        if !self.still(plan) {
            return None;
        }
        // ③ Into the web view, through the one exit, and the target again.
        let identity = match self.write(plan, ready.identity).await {
            Ok(identity) => identity,
            Err(stop) => return problem(stop),
        };
        if !self.still(plan) {
            return None;
        }
        match self.open_and_land(plan, landed).await? {
            Landing::SignIn => {}
            Landing::SignedOut => return self.still_signed_out(plan),
            Landing::Arrived | Landing::Failed => return None,
        }
        // ④ The page asks for a sign-in although the identity was written.
        if ready.signed_in {
            return Some(SchoolWebProblem::StillSignIn);
        }
        log::info!(target: "app_core::school_browser", "web operation {} signing in: the page refused the verified identity", plan.id);
        let identity = match self
            .sessions
            .sign_in_web(plan.profile, identity, plan.explicit)
            .await
        {
            Ok(identity) => identity,
            Err(stop) => return problem(stop),
        };
        if !self.still(plan) {
            return None;
        }
        if let Err(stop) = self.write(plan, identity).await {
            return problem(stop);
        }
        if !self.still(plan) {
            return None;
        }
        match self.open_and_land(plan, landed).await? {
            Landing::SignIn => Some(SchoolWebProblem::StillSignIn),
            Landing::SignedOut => self.still_signed_out(plan),
            Landing::Arrived | Landing::Failed => None,
        }
    }

    /// Whether the account has something saved to sign in with.
    fn configured(&self, plan: &Plan) -> bool {
        self.sessions.snapshot().profile(plan.profile).state != SchoolSessionState::NotConfigured
    }

    /// An App link's page asked for a sign-in: from here the operation is
    /// the visit's one automatic recovery, out of the person's sight.
    fn take_over(&self, plan: &Plan) {
        let generation = self.sessions.identity_generation(plan.profile);
        self.state.with(|state| {
            if let Some(visit) = state.visit_mut(plan.browser) {
                visit.spend(generation);
            }
        });
        self.cover(plan, true);
    }

    /// What to say when the site stays on its own sign-in page: nothing
    /// without an account, whose page it then is.
    fn still_signed_out(&self, plan: &Plan) -> Option<SchoolWebProblem> {
        self.configured(plan)
            .then_some(SchoolWebProblem::StillSignIn)
    }

    /// Opens the target and answers where it arrives. A target that ends on
    /// the site's own sign-in page goes through the site's entry page, which
    /// signs in with the account, and is then opened again; the entry page
    /// landing on the identity provider answers `SignIn` like any target.
    async fn open_and_land(
        &self,
        plan: &Plan,
        landed: &mut mpsc::UnboundedReceiver<Landing>,
    ) -> Option<Landing> {
        let landing = self.open_url(plan, &plan.target, landed).await?;
        let entry = Url::parse(plan.site.start_url()).ok()?;
        if landing != Landing::SignedOut || plan.target == entry || !self.configured(plan) {
            return Some(landing);
        }
        self.take_over(plan);
        let entered = self.open_url(plan, &entry, landed).await?;
        if entered != Landing::Arrived || is_sign_in_page(&plan.target) {
            return Some(entered);
        }
        self.open_url(plan, &plan.target, landed).await
    }

    /// Opens `url` and waits for where it arrives. `None`: it could not be
    /// sent. A landing still queued from before says nothing about this
    /// navigation.
    async fn open_url(
        &self,
        plan: &Plan,
        url: &Url,
        landed: &mut mpsc::UnboundedReceiver<Landing>,
    ) -> Option<Landing> {
        while landed.try_recv().is_ok() {}
        self.send(plan, url.clone())?;
        Some(landed.recv().await.unwrap_or(Landing::Failed))
    }

    /// Writes `identity`, or the verified generation that replaced it while
    /// the write waited for its turn, and returns the generation written.
    async fn write(self: &Arc<Self>, plan: &Plan, mut identity: u64) -> Result<u64, WebStop> {
        for _ in 0..2 {
            if self.held(plan) {
                return Err(WebStop::Stale);
            }
            let queued = self
                .sessions
                .seed(plan.profile, identity, plan.cancel.clone())?;
            match queued.landed().await {
                Ok(()) => {
                    self.reopen_stuck(plan.profile, Some(plan.browser));
                    return Ok(identity);
                }
                Err(WebStop::Stale) => match self.sessions.fresh(plan.profile) {
                    Some(newer) if newer != identity => identity = newer,
                    _ => return Err(WebStop::Stale),
                },
                Err(stop) => return Err(stop),
            }
        }
        Err(WebStop::Stale)
    }

    /// Whether operation `plan` may not write an identity now: the person
    /// signs in by hand in another view of the account, and the operation is
    /// not their own Reload.
    fn held(&self, plan: &Plan) -> bool {
        !plan.explicit && self.signing_in_by_hand(plan.profile, Some(plan.browser))
    }

    /// What an App link's page is given before it opens: a cold view the
    /// saved identity, any other a freshly verified one. The answer
    /// is the generation it wrote unverified, which the provider's sign-in
    /// page then proves invalid; a fresh one sent there is written again
    /// before a password goes out.
    async fn write_first(self: &Arc<Self>, plan: &Plan) -> Result<Option<u64>, WebStop> {
        // Claimed before the write: in a view opening meanwhile the store
        // is no longer empty, and an unverified identity could replace a
        // sign-in of this one.
        #[cfg(feature = "web-cookie-records")]
        if self.state.with(|state| state.warm.insert(plan.profile)) {
            let fresh = self.sessions.fresh(plan.profile);
            let written = self.write_cold(plan).await;
            if written.is_err() {
                self.state.with(|state| state.warm.remove(&plan.profile));
            }
            return Ok(written?.filter(|generation| fresh != Some(*generation)));
        }
        if let Some(identity) = self.sessions.fresh(plan.profile) {
            self.write(plan, identity).await?;
        }
        Ok(None)
    }

    #[cfg(feature = "web-cookie-records")]
    async fn write_cold(self: &Arc<Self>, plan: &Plan) -> Result<Option<u64>, WebStop> {
        if self.held(plan) {
            return Err(WebStop::Stale);
        }
        let queued = self
            .sessions
            .seed_cold(plan.profile, plan.cancel.clone())
            .await?;
        let Some((write, identity)) = queued else {
            return Ok(None);
        };
        write.landed().await?;
        self.reopen_stuck(plan.profile, Some(plan.browser));
        Ok(Some(identity))
    }

    /// Whether the operation still stands: its view kept it, and neither
    /// the account nor the store changed.
    fn still(&self, plan: &Plan) -> bool {
        !self.tasks.is_closed()
            && self.sessions.account_generation(plan.profile) == plan.account
            && self.sessions.web_storage() == plan.storage
            && self.state.with(|state| {
                state.alive(plan.browser)
                    && state
                        .views
                        .get(&plan.site)
                        .and_then(|view| view.op.as_ref())
                        .is_some_and(|op| op.id == plan.id)
            })
    }

    fn send(&self, plan: &Plan, url: Url) -> Option<()> {
        log::info!(target: "app_core::school_browser", "web operation {} opens host={} path={}", plan.id, url.host_str().unwrap_or("-"), bare_path(&url));
        self.navigate_for(plan.browser, url, Some(plan.id))
    }

    /// Navigates `browser`, for its view's operation `op` when one waits for
    /// the landing: that landing is this navigation's from now on.
    pub(super) fn navigate_for(&self, browser: BrowserId, url: Url, op: Option<u64>) -> Option<()> {
        let action = self
            .dispatch_for(browser, BrowserAction::Navigate(url), op)
            .ok()?;
        self.state.with(|state| {
            if let Some(op) = state
                .views
                .get_mut(&browser.site)
                .and_then(|view| view.op.as_mut())
                .filter(|running| Some(running.id) == op)
            {
                op.action = Some(action);
            }
        });
        Some(())
    }

    fn cover(&self, plan: &Plan, covering: bool) {
        let changed = self.state.with(|state| {
            let op = state
                .views
                .get_mut(&plan.site)?
                .op
                .as_mut()
                .filter(|op| op.id == plan.id)?;
            (op.covering != covering).then(|| op.covering = covering)
        });
        if changed.is_some() {
            self.sync_cover(plan.site);
            self.publish_page(plan.site);
        }
    }

    /// Ends operation `id` of `site`'s view, leaving `problem` on the view.
    fn finish(&self, site: SchoolSite, id: u64, problem: Option<SchoolWebProblem>) {
        let generation =
            site_profile(site).map(|profile| self.sessions.identity_generation(profile));
        let ended = self.state.with(|state| {
            let view = state.views.get_mut(&site)?;
            if view.op.as_ref()?.id != id {
                return None;
            }
            let op = view.op.take()?;
            view.problem = problem;
            // The identity it got itself is no newer one.
            let visit = state.visit_mut(op.browser).filter(|visit| visit.spent());
            if let (Some(visit), Some(generation)) = (visit, generation) {
                visit.spend(generation);
            }
            Some(())
        });
        if ended.is_some() {
            log::info!(target: "app_core::school_browser", "web operation {id} ended site={site:?} problem={problem:?}");
            self.sync_cover(site);
            self.publish_page(site);
            #[cfg(feature = "isolated-sign-in")]
            {
                self.page_moved();
                self.hand_over(site);
            }
        }
    }

    /// Tells the host to cover or give back `site`'s view, as its operation
    /// wants it.
    pub(super) fn sync_cover(&self, site: SchoolSite) {
        let change = self.state.with(|state| {
            let view = state.views.get_mut(&site)?;
            let wanted = view.wants_cover();
            (view.covered != wanted).then(|| {
                view.covered = wanted;
                (view.id, wanted)
            })
        });
        if let Some((view, covered)) = change {
            if let Err(error) = self.browser.cover(view, covered) {
                log::warn!(target: "app_core::school_browser", "{:?} view not covered={covered}: {error}", view.site);
            }
        }
    }

    /// `browser` shows the sign-in page: whether saved credentials can sign
    /// it in, and, on screen and with no operation running, the automatic
    /// recovery or why there is none.
    pub(super) fn sign_in_page(self: &Arc<Self>, browser: BrowserId) {
        let site = browser.site;
        if site == SchoolSite::SciencePortal
            && self
                .state
                .with(|state| state.otp.as_ref().is_some_and(otp::Enrollment::active))
        {
            return;
        }
        let Some(profile) = site_profile(site).filter(|_| self.sessions.seeds_web()) else {
            return;
        };
        let session = self.sessions.snapshot().profile(profile).clone();
        let saved = !session.sign_out_pending;
        let signs_in = saved
            && matches!(
                session.state,
                SchoolSessionState::Normal | SchoolSessionState::SigningIn
            );
        let offer = signs_in || (saved && session.state == SchoolSessionState::Unavailable);
        let problem = match session.state {
            SchoolSessionState::Refused => Some(SchoolWebProblem::Rejected),
            SchoolSessionState::NeedsWeb => Some(SchoolWebProblem::StillSignIn),
            SchoolSessionState::Unavailable => Some(SchoolWebProblem::Unreachable),
            _ => None,
        };
        let generation = self.sessions.identity_generation(profile);
        let recover = self.state.with(|state| {
            let shown = state.shown(browser);
            let idle = state.views.get(&site).is_some_and(|view| view.op.is_none());
            let visit = state.visit_mut(browser)?;
            visit.offer = offer;
            let recover = idle && shown && signs_in && visit.recovers(generation);
            if idle && !visit.by_hand {
                state.views.get_mut(&site)?.problem = problem;
            }
            Some(recover)
        });
        match recover {
            Some(true) => self.start(site, browser, profile, Start::Landed),
            Some(false) => {
                self.publish_page(site);
                #[cfg(feature = "isolated-sign-in")]
                self.hand_over(site);
            }
            None => {}
        }
    }

    /// A page of `browser`'s navigation `cause` arrived, or its load failed:
    /// the operation waiting for it hears it.
    pub(super) fn landed(&self, browser: BrowserId, cause: Option<ActionId>, landing: Landing) {
        self.state.with(|state| {
            let Some(op) = state
                .views
                .get(&browser.site)
                .and_then(|view| view.op.as_ref())
            else {
                return;
            };
            // A page script's form (a SAML hand-off) has no cause; another
            // navigation already superseded the operation.
            if op.browser == browser
                && op.action.is_some()
                && (cause.is_none() || cause == op.action)
            {
                let _ = op.landed.send(landing);
            }
        });
    }
}

impl SchoolBrowserEngine {
    /// The person's "Sign in manually" on the panel over `site`'s view: an
    /// operation signing it in stops, or what the last one left to say goes,
    /// and the page in front is theirs to sign in on (the visit holds the
    /// automatic recovery back), in a view apart where the shell has one
    /// (`sign_in`).
    pub fn cancel_sign_in(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        #[cfg(feature = "isolated-sign-in")]
        if self.0.state.with(|state| state.hand(site).is_some()) {
            return Ok(false);
        }
        Ok(self.stop_sign_in(site, true))
    }

    /// Stops what Core does or says about signing `site`'s view in; `apart`
    /// opens the account's sign-in by hand in its place.
    pub(super) fn stop_sign_in(&self, site: SchoolSite, apart: bool) -> bool {
        let stopped = self.0.state.with(|state| {
            let view = state.views.get_mut(&site)?;
            let problem = view.problem;
            let (browser, cancel) = match view.op.as_ref() {
                Some(op) => (op.browser, Some(op.cancel.clone())),
                None => {
                    view.problem.take()?;
                    (view.popups.last().map_or(view.id, |popup| popup.id), None)
                }
            };
            if let Some(visit) = state.visit_mut(browser) {
                visit.hold();
                visit.by_hand = true;
            }
            Some((cancel, problem))
        });
        let Some((cancel, problem)) = stopped else {
            return false;
        };
        log::info!(target: "app_core::school_browser", "signing in by hand site={site:?}");
        // Before the page under it shows again.
        #[cfg(feature = "isolated-sign-in")]
        if apart {
            self.0.sign_in_by_hand(site, problem);
        }
        #[cfg(not(feature = "isolated-sign-in"))]
        let _ = (apart, problem);
        match cancel {
            Some(cancel) => cancel.cancel(),
            None => self.0.publish_page(site),
        }
        true
    }
}

impl AccountViews for Inner {
    /// The view on screen says again until when nobody signs it in.
    fn holds_changed(&self) {
        if let Some(site) = self.state.with(|state| state.browsing()) {
            self.publish_page(site);
        }
    }

    /// The account's sign-out: its operations end and its views close. The
    /// clear that follows empties the store, so every account's next view
    /// is cold again.
    fn stop(&self) {
        let gone = self.state.with(|state| {
            if let Some(otp) = state.otp.as_mut() {
                otp.stop();
            }
            #[cfg(feature = "web-cookie-records")]
            state.warm.clear();
            std::mem::take(&mut state.views)
        });
        #[cfg(feature = "isolated-sign-in")]
        self.end_hands();
        for view in gone.into_values() {
            if let Some(op) = &view.op {
                op.cancel();
            }
            log::info!(target: "app_core::school_browser", "{:?} view closed for a sign-out", view.id.site);
            let _ = self.browser.dispose(view.id);
            self.publish_page(view.id.site);
        }
    }
}
