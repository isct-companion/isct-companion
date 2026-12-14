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
//! is covered and the person may cancel. A write already handed to the
//! platform is the view's fact (`ViewState::write_pending`): it outlives the
//! operation, the next one waits for it, a navigation sent meanwhile is held,
//! and a view it covers comes back only when it ended.

use super::*;
use crate::school_session::{
    SchoolSessionState, WebStop, WebWrite, SEED_WAIT, WEB_OPERATION_DEADLINE, WEB_STORE_LIMIT,
};
use tokio::{sync::mpsc, time::Instant};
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
    /// The page the person's link asked for, until a page arrives: when the
    /// link ended on the sign-in page, this is where they were going.
    asked: Option<Url>,
    /// The automatic recovery was used; only the person's own navigation or
    /// an App action allows another.
    spent: bool,
    /// The person brought this sign-in page about, or wants it: no automatic
    /// recovery until a school page arrives or they act again.
    hold: bool,
    /// The page is a sign-in page and the account's saved credentials may
    /// sign it in: the manual way out when the automatic one got stuck.
    pub(super) offer: bool,
    /// The LMS activity whose work the page on screen hands in.
    handing_in: Option<u64>,
    /// The person's own last link or gesture went to the identity
    /// provider's portal: a portal page arriving is where they went.
    to_portal: bool,
    /// A portal page misdirected the view once (`misdirected`) and its own
    /// target was reopened: a portal page arriving again is accepted.
    rerouted: bool,
    /// A page of the identity provider's trip arrived since the last site
    /// page: the next school page is a sign-in's landing.
    pub(super) hopped: bool,
}

/// A page of the trip through the identity provider or a sign-in route:
/// the next site page that arrives after one is a sign-in's landing, whose
/// cookies the cookie manager reads back.
pub(super) fn is_hop(url: &Url) -> bool {
    (on_provider(url) && !is_portal_page(url)) || is_login_url(url)
}

fn on_provider(url: &Url) -> bool {
    url.host_str()
        .and_then(SchoolAuthProfile::for_auth_host)
        .is_some()
}

/// Whether `url`, arriving in a view of `site` right after a trip through the
/// identity provider, is a misdirected landing: the provider's portal page,
/// when the view is another site's. All views of an account share Extic's
/// one session cookie, which also holds where a sign-in returns to, so a
/// view that opened the portal meanwhile sends another view's finished
/// sign-in there (`p4jdj5`).
pub(super) fn misdirected(site: SchoolSite, url: &Url) -> bool {
    is_portal_page(url)
        && SchoolSite::for_url(url.as_str()) != Some(site)
        && Landing::of(site, url) == Some(Landing::Arrived)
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
        if submits_sign_in
            || matches!(request.kind, NavigationKind::BackForward)
            || is_logout_url(url)
        {
            self.hold();
            return;
        }
        let link = matches!(request.kind, NavigationKind::Link);
        if (request.user_gesture || link) && !is_sign_in_page(url) {
            self.allow();
            self.asked = link.then(|| reopen_url(url.as_str())).flatten();
            self.to_portal = is_portal_page(url);
        }
    }

    /// Whether a misdirected portal landing should send the view back to
    /// its own target: it ends a sign-in, the person did not go to the portal
    /// themselves, and it was not sent back once already.
    pub(super) fn reroutes(&self) -> bool {
        self.hopped && !self.to_portal && !self.rerouted
    }

    /// Whether `url`, about to arrive in a view of `site`, ends a sign-in the
    /// school accepted: the first page after the trip through the identity
    /// provider, on a school site. One the person left the trip for (an
    /// outside link on the sign-in page) says nothing of the session.
    pub(super) fn signs_in(&self, site: SchoolSite, url: &Url) -> bool {
        self.hopped
            && !is_hop(url)
            && !outside_school(url.as_str())
            && Landing::of(site, url) == Some(Landing::Arrived)
    }

    /// A misdirected portal landing: the visit keeps where it was going and
    /// answers the view's own target, opened once with a GET: the page
    /// asked for, else the last page within `site`, else its start page.
    pub(super) fn reroute(&mut self, site: SchoolSite) -> Option<Url> {
        self.offer = false;
        self.rerouted = true;
        self.asked
            .clone()
            .or_else(|| {
                self.last
                    .clone()
                    .filter(|last| SchoolSite::for_url(last.as_str()) == Some(site))
            })
            .or_else(|| Url::parse(site.start_url()).ok())
    }

    /// An App link's target: where a sign-in on the way should come back to.
    pub(super) fn ask(&mut self, url: &Url) {
        self.asked = reopen_url(url.as_str());
    }

    /// The person's action: another automatic recovery may run.
    pub(super) fn allow(&mut self) {
        self.spent = false;
        self.hold = false;
    }

    pub(super) fn hold(&mut self) {
        self.hold = true;
        self.asked = None;
    }

    pub(super) fn spend(&mut self) {
        self.spent = true;
    }

    /// The person holds the automatic recovery back (`hold`).
    pub(super) fn held(&self) -> bool {
        self.hold
    }

    /// The automatic recovery was used (`spend`).
    pub(super) fn spent(&self) -> bool {
        self.spent
    }

    /// Whether the automatic recovery may run, with a page to return to.
    pub(super) fn recovers(&self) -> bool {
        !self.spent && !self.hold && (self.last.is_some() || self.asked.is_some())
    }

    /// A main-frame page arrived. The identity provider's pages and sign-in
    /// routes leave the visit as it was. Answers the LMS activity whose
    /// hand-in page it left: what the person did there may have changed it.
    pub(super) fn arrived(&mut self, url: &Url) -> Option<u64> {
        self.offer = false;
        self.hopped = is_hop(url);
        if self.hopped {
            return None;
        }
        self.hold = false;
        self.asked = None;
        self.to_portal = false;
        self.rerouted = false;
        if let Some(last) = reopen_url(url.as_str()) {
            self.last = Some(last);
        }
        let now = super::super::submission::handing_in(url);
        std::mem::replace(&mut self.handing_in, now).filter(|left| Some(*left) != now)
    }

    /// Where the App's Reload opens: the page the person's link asked for,
    /// or else the last page recorded. While none is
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
    deadline: Instant,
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

impl ViewState {
    /// Whether Core keeps the view out of sight to sign it in: an operation
    /// signing it in, a write begun under a cover, or a write past its
    /// limit. An App link's own write leaves its page in view
    /// (`Plan::open_first`).
    pub(super) fn signing_in(&self) -> bool {
        self.write_storing
            || (self.write_pending.is_some() && self.write_covers)
            || self.op.as_ref().is_some_and(|op| op.covering)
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
        let planned = self.state.with(|state| {
            let visit = state.visit_mut(browser)?;
            if !matches!(start, Start::Landed) {
                visit.allow();
            }
            if covering {
                visit.spend();
            }
            let target = match start {
                Start::Go(url) => url,
                Start::Reload | Start::Landed => visit.reopen(site)?,
            };
            let view = state.views.get_mut(&site)?;
            view.problem = None;
            view.deferred_navigation = None;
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
            deadline: Instant::now() + WEB_OPERATION_DEADLINE,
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
        mut plan: Plan,
        mut landed: mpsc::UnboundedReceiver<Landing>,
        cancel: CancellationToken,
    ) {
        let mut write = None;
        let mut changed = self.state.with(|state| {
            state
                .views
                .get(&plan.site)
                .map(|view| view.write_changed.subscribe())
        });
        let ended = {
            let work = async {
                if let Some(changed) = changed.as_mut() {
                    loop {
                        let pending = *changed.borrow_and_update();
                        if !pending {
                            break;
                        }
                        if changed.changed().await.is_err() {
                            return Some(None);
                        }
                    }
                }
                plan.deadline = Instant::now() + WEB_OPERATION_DEADLINE;
                tokio::time::timeout_at(plan.deadline, self.operate(&plan, &mut landed, &mut write))
                    .await
                    .ok()
            };
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Some(None),
                _ = self.tasks.closed() => Some(None),
                ended = work => ended,
            }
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
        // A write already handed to the platform ends before the view is
        // given back. Past `WEB_STORE_LIMIT` the view stays covered and says
        // the store has not finished, until the write really ended.
        if let Some(write) = write.as_mut() {
            if write.wait(WEB_STORE_LIMIT).await.is_none() {
                self.storing(&plan);
                // Only the view waits for as long as the write takes. Core's
                // exit does not (`SchoolBrowserEngine::shutdown` drains this
                // task before the sessions stop the queue), and the view
                // stays covered: its write never ended.
                tokio::select! {
                    biased;
                    _ = write.ended() => {}
                    _ = self.tasks.closed() => return,
                }
            }
        }
        self.end_write(&plan);
        self.finish(plan.site, plan.id, problem);
    }

    async fn operate(
        self: &Arc<Self>,
        plan: &Plan,
        landed: &mut mpsc::UnboundedReceiver<Landing>,
        write: &mut Option<WebWrite>,
    ) -> Option<SchoolWebProblem> {
        // ① An App link: its page, with what Core can write without asking the
        // school first (`write_first`). Most pages end here.
        if plan.open_first {
            let unverified = self.write_first(plan, write).await;
            if !self.still(plan) {
                return None;
            }
            // The platform still has it: nothing opens over it.
            if unverified.is_err() && write.as_ref().is_some_and(WebWrite::pending) {
                return Some(SchoolWebProblem::Storage);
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
        let identity = match self.write(plan, ready.identity, write).await {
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
        if let Err(stop) = self.write(plan, identity, write).await {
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
        self.state.with(|state| {
            if let Some(visit) = state.visit_mut(plan.browser) {
                visit.spend();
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
    /// An earlier write of the operation ends first. A queued write's handle
    /// is in `slot` before anything is awaited, so one that has not answered
    /// within `SEED_WAIT`, or whose operation was stopped meanwhile, is
    /// still waited for before the view is given back.
    async fn write(
        self: &Arc<Self>,
        plan: &Plan,
        mut identity: u64,
        slot: &mut Option<WebWrite>,
    ) -> Result<u64, WebStop> {
        if let Some(earlier) = slot.as_mut() {
            if earlier.wait(WEB_STORE_LIMIT).await.is_none() {
                return Err(WebStop::Storage);
            }
        }
        for _ in 0..2 {
            if !self.begin_write(plan) {
                return Err(WebStop::Stale);
            }
            let answer = match self
                .sessions
                .seed(plan.profile, identity, plan.cancel.clone())
            {
                Ok(queued) => slot.insert(queued).wait(SEED_WAIT).await,
                Err(stop) => Some(Err(stop)),
            };
            if answer.is_some() {
                self.end_write(plan);
            }
            let answer = answer.unwrap_or(Err(WebStop::Storage));
            match answer {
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

    /// Marks the view's write as begun for operation `plan`; `false` when
    /// the view no longer runs it, another write is pending, or the person
    /// signs in by hand in another view (`held`).
    fn begin_write(&self, plan: &Plan) -> bool {
        if self.held(plan) {
            return false;
        }
        let started = self.state.with(|state| {
            let Some(view) = state.views.get_mut(&plan.site) else {
                return false;
            };
            if !view.op.as_ref().is_some_and(|op| op.id == plan.id) || view.write_pending.is_some()
            {
                return false;
            }
            view.write_pending = Some(plan.id);
            view.write_covers = view.op.as_ref().is_some_and(|op| op.covering);
            view.write_changed.send_replace(true);
            true
        });
        if started {
            self.sync_cover(plan.site);
        }
        started
    }

    /// What an App link's page is given before it opens: a cold view the
    /// saved web session, any other a freshly verified identity. The answer
    /// is the generation it wrote unverified, which the provider's sign-in
    /// page then proves invalid; a fresh one sent there is written again
    /// before a password goes out.
    async fn write_first(
        self: &Arc<Self>,
        plan: &Plan,
        slot: &mut Option<WebWrite>,
    ) -> Result<Option<u64>, WebStop> {
        // Claimed before the write: another view opening meanwhile must not
        // put the saved site session over the one this view is getting.
        #[cfg(feature = "web-cookie-records")]
        if self.state.with(|state| state.warm.insert(plan.profile)) {
            let fresh = self.sessions.fresh(plan.profile);
            let written = self.write_cold(plan, slot).await;
            if written.is_err() {
                self.state.with(|state| state.warm.remove(&plan.profile));
            }
            return Ok(written?.filter(|generation| fresh != Some(*generation)));
        }
        if let Some(identity) = self.sessions.fresh(plan.profile) {
            self.write(plan, identity, slot).await?;
        }
        Ok(None)
    }

    /// The cold view's write: the saved web session, and the identity's
    /// generation when it carried one. Its handle goes in `slot` as a
    /// `write`'s does.
    #[cfg(feature = "web-cookie-records")]
    async fn write_cold(
        self: &Arc<Self>,
        plan: &Plan,
        slot: &mut Option<WebWrite>,
    ) -> Result<Option<u64>, WebStop> {
        if !self.begin_write(plan) {
            return Err(WebStop::Stale);
        }
        let queued = self
            .sessions
            .seed_cold(plan.profile, plan.cancel.clone())
            .await;
        let (answer, identity) = match queued {
            Ok(Some(crate::school_session::ColdWrite { write, identity })) => {
                (slot.insert(write).wait(SEED_WAIT).await, identity)
            }
            Ok(None) => (Some(Ok(())), None),
            Err(stop) => (Some(Err(stop)), None),
        };
        if answer.is_some() {
            self.end_write(plan);
        }
        answer.unwrap_or(Err(WebStop::Storage))?;
        if identity.is_some() {
            self.reopen_stuck(plan.profile, Some(plan.browser));
        }
        Ok(identity)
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

    /// Operation `plan` ended with a write the platform has not finished:
    /// its view is covered and says so until the write ends.
    fn storing(&self, plan: &Plan) {
        let changed = self.state.with(|state| {
            let view = state.views.get_mut(&plan.site)?;
            if view.write_pending != Some(plan.id) {
                return None;
            }
            view.write_storing = true;
            Some(())
        });
        if changed.is_some() {
            self.sync_cover(plan.site);
            self.publish_page(plan.site);
        }
    }

    fn end_write(&self, plan: &Plan) {
        let ended = self.state.with(|state| {
            let view = state.views.get_mut(&plan.site)?;
            if view.write_pending != Some(plan.id) {
                return None;
            }
            view.write_pending = None;
            view.write_storing = false;
            view.write_changed.send_replace(false);
            Some(view.deferred_navigation.take())
        });
        if let Some(deferred) = ended {
            self.sync_cover(plan.site);
            self.publish_page(plan.site);
            if let Some((browser, command)) = deferred.filter(|_| !self.tasks.is_closed()) {
                let _ = self.dispatch(browser, command);
            }
        }
    }

    /// Ends operation `id` of `site`'s view, leaving `problem` on the view.
    fn finish(&self, site: SchoolSite, id: u64, problem: Option<SchoolWebProblem>) {
        let ended = self.state.with(|state| {
            let view = state.views.get_mut(&site)?;
            if view.op.as_ref()?.id != id {
                return None;
            }
            view.op = None;
            view.problem = problem;
            Some(())
        });
        if ended.is_some() {
            log::info!(target: "app_core::school_browser", "web operation {id} ended site={site:?} problem={problem:?}");
            self.sync_cover(site);
            self.publish_page(site);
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
        let recover = self.state.with(|state| {
            let shown = state.shown(browser);
            let idle = state.views.get(&site).is_some_and(|view| view.op.is_none());
            let visit = state.visit_mut(browser)?;
            visit.offer = offer;
            let recover = idle && shown && signs_in && visit.recovers();
            if idle {
                state.views.get_mut(&site)?.problem = problem;
            }
            Some(recover)
        });
        match recover {
            Some(true) => self.start(site, browser, profile, Start::Landed),
            Some(false) => self.publish_page(site),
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
    /// automatic recovery back). With an operation, the view comes back once
    /// a write already handed to the platform has ended.
    pub fn cancel_sign_in(&self, site: SchoolSite) -> Result<bool, SchoolBrowserError> {
        let stopped = self.0.state.with(|state| {
            let view = state.views.get_mut(&site)?;
            let (browser, cancel) = match view.op.as_ref() {
                Some(op) => (op.browser, Some(op.cancel.clone())),
                None => {
                    view.problem.take()?;
                    (view.popups.last().map_or(view.id, |popup| popup.id), None)
                }
            };
            if let Some(visit) = state.visit_mut(browser) {
                visit.hold();
            }
            Some(cancel)
        });
        Ok(match stopped {
            Some(Some(cancel)) => {
                log::info!(target: "app_core::school_browser", "web operation cancelled site={site:?}");
                cancel.cancel();
                true
            }
            Some(None) => {
                log::info!(target: "app_core::school_browser", "sign-in problem dismissed site={site:?}");
                self.0.publish_page(site);
                true
            }
            None => false,
        })
    }
}

impl AccountViews for Inner {
    /// `profile`'s stopped views say until when nobody signs it in.
    fn hold(&self, profile: SchoolAuthProfile, hold: Option<Hold>) {
        let sites: Vec<SchoolSite> = self.state.with(|state| {
            if state.holds.get(&profile) == hold.as_ref() {
                return Vec::new();
            }
            match hold {
                Some(hold) => state.holds.insert(profile, hold),
                None => state.holds.remove(&profile),
            };
            state
                .views
                .keys()
                .copied()
                .filter(|site| site_profile(*site) == Some(profile))
                .collect()
        });
        for site in sites {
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
