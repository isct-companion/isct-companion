//! One attempt of a call on a site: the only way its requests go out.
use super::{
    super::{AccountWait, Inner, Permit},
    run::Blocked,
    Instance, Site,
};
#[cfg(test)]
use crate::session::jar::Jar;
use crate::{
    hosts::{NetError, NetRequest, Response},
    session::jar::Cookies,
};
use app_infra::lock::Guarded;
use reqwest::header::COOKIE;
use std::sync::{atomic::AtomicBool, Arc, Mutex};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;

/// Why getting a site's instance ended a call.
#[derive(Clone, Debug)]
pub(super) enum Stop {
    Blocked(Blocked),
    Offline,
    Net(NetError),
    Cancelled,
    Deadline,
}

impl Stop {
    /// What a request that needed the instance answers instead; `run`
    /// returns the stop itself, whatever the operation made of it.
    pub(super) fn net(&self) -> NetError {
        match self {
            Self::Blocked(Blocked { wait: AccountWait::Person, .. }) => NetError::SignInRequired,
            Self::Blocked(_) | Self::Offline => NetError::Offline,
            Self::Net(error) => error.clone(),
            Self::Cancelled => NetError::Cancelled,
            Self::Deadline => NetError::Deadline,
        }
    }
}

/// One call on a site: its deadline, the cancel of the permit it runs
/// under, and its one sign-in.
pub(super) struct Call {
    pub(super) site: Site,
    pub(super) sessions: Arc<Inner>,
    pub(super) deadline: Instant,
    /// The account generation of the permit it runs under.
    pub(super) account: u64,
    pub(super) cancel: CancellationToken,
    pub(super) signed_in: AtomicBool,
    /// Why getting the instance ended the call, once it did.
    pub(super) stopped: Mutex<Option<Stop>>,
}

impl Call {
    pub(super) fn stopped(&self) -> Option<Stop> {
        self.stopped.guard().clone()
    }
}

/// One attempt's handle: the call, and the site instance it reads with
/// once a request needed one.
#[derive(Clone)]
pub struct Attempt(pub(super) Arc<AttemptInner>);

pub(super) struct AttemptInner {
    call: Arc<Call>,
    pub(super) instance: tokio::sync::OnceCell<Arc<Instance>>,
}

impl Attempt {
    pub(super) fn new(call: Arc<Call>) -> Self {
        Self(Arc::new(AttemptInner {
            call,
            instance: tokio::sync::OnceCell::new(),
        }))
    }

    /// The account generation it runs in; a cache of an account (the LMS
    /// token) is kept per generation.
    pub fn account_generation(&self) -> u64 {
        self.0.call.account
    }

    /// A token and a previously established cookie jar have the same local
    /// admission requirement, even though only the latter needs site SSO.
    pub(crate) fn authorize(&self) -> Result<(), NetError> {
        let call = &self.0.call;
        let account = call.sessions.account(call.site.profile());
        if account.owner.sign_out_pending() || !account.identity.configured() {
            let stop = call.sessions.stop(AccountWait::Person);
            let error = stop.net();
            *call.stopped.guard() = Some(stop);
            return Err(error);
        }
        Ok(())
    }

    /// The site instance this attempt reads with: the current one, or a new
    /// one taken through SSO, signing in once if the SSO reaches the sign-in
    /// page. A failure ends the call (`run` returns it).
    async fn ready(&self) -> Result<&Arc<Instance>, NetError> {
        self.authorize()?;
        let call = &self.0.call;
        self.0
            .instance
            .get_or_try_init(|| async {
                if let Some(stop) = call.stopped() {
                    return Err(stop.net());
                }
                call.sessions.ready(call).await.map_err(|stop| {
                    let net = stop.net();
                    *call.stopped.guard() = Some(stop);
                    net
                })
            })
            .await
    }

    /// A permit of this attempt's account generation for a vault write, to
    /// hold until the write lands (`owner`): `None` once a sign-out or reset
    /// closed the generation.
    pub(crate) fn write_permit(&self) -> Option<Permit> {
        let call = &self.0.call;
        call.sessions
            .account(call.site.profile())
            .owner
            .permit_of(call.account)
    }

    /// The instance this attempt reads with, got first if needed; a cache
    /// tied to an instance compares it.
    pub(crate) async fn instance(&self) -> Result<u64, NetError> {
        Ok(self.ready().await?.id)
    }

    /// `request` with this instance's cookies; what the school sets is kept
    /// in this instance only. Redirects are returned, never followed.
    pub async fn send(&self, mut request: NetRequest) -> Result<Response, NetError> {
        let instance = self.ready().await?.clone();
        if let Some(cookie) = instance.header(&request.url) {
            request.headers.push((COOKIE, cookie));
        }
        let url = request.url.clone();
        let response = self.bare(request).await?;
        let set_cookies = response.set_cookies();
        if !set_cookies.is_empty() {
            instance.store(&url, &set_cookies);
        }
        Ok(response)
    }

    /// `request` without cookies (the token REST service), within the
    /// call's deadline. It needs no site session.
    pub(crate) async fn bare(&self, request: NetRequest) -> Result<Response, NetError> {
        self.authorize()?;
        let call = &self.0.call;
        tokio::time::timeout_at(call.deadline, call.sessions.transport.send(request))
            .await
            .map_err(|_| NetError::Deadline)?
    }

    /// The `Cookie` header for a file request the caller streams itself.
    pub(crate) async fn cookie_header(&self, url: &Url) -> Result<Option<String>, NetError> {
        Ok(self.ready().await?.header(url))
    }

    /// Keeps the `Set-Cookie` values of a response the caller streamed.
    pub(crate) fn store_cookies(&self, url: &Url, set_cookie: &[String]) {
        if let Some(instance) = self.0.instance.get() {
            instance.store(url, set_cookie);
        }
    }

    /// The site showed a maintenance page (`notice`, `None` when the answer
    /// carried none): the read ends as a paused host
    /// (`Inner::under_maintenance`).
    pub(crate) fn maintenance(&self, notice: Option<String>) -> NetError {
        let call = &self.0.call;
        call.sessions
            .under_maintenance(call.site, notice.unwrap_or_default())
    }

    /// An attempt over `jar`, outside any session, for transport tests.
    #[cfg(test)]
    pub(crate) fn detached(
        sessions: &crate::session::SchoolSessions,
        site: Site,
        jar: Jar,
    ) -> Self {
        let attempt = Self::new(Arc::new(Call {
            site,
            sessions: sessions.0.clone(),
            deadline: Instant::now() + std::time::Duration::from_secs(600),
            account: 0,
            cancel: CancellationToken::new(),
            signed_in: AtomicBool::new(false),
            stopped: Mutex::new(None),
        }));
        let _ = attempt.0.instance.set(Arc::new(Instance {
            id: 0,
            identity: 0,
            jar: Mutex::new(jar),
        }));
        attempt
    }
}
