//! The account's lifecycle: signing in, the service's consent, resuming a
//! stored account, the requests sent for it, signing out and deleting it.
use super::*;

/// The account's role at the service. Only a registered one has a profile.
#[derive(Deserialize)]
struct Profile {
    role: String,
}

#[derive(Deserialize)]
struct Me {
    profile: Option<Profile>,
}

/// What the service grants an account.
#[derive(Deserialize)]
struct Claim {
    allowed: bool,
    /// It may register by accepting the terms.
    #[serde(default)]
    eligible: bool,
}

#[derive(Deserialize)]
struct Registered {
    ok: bool,
}

impl Turn<'_> {
    pub(super) async fn connect(&mut self) -> Result<ExamAnswer, ExamError> {
        let sign_in = self.share.sign_in.as_ref();
        let sign_in = sign_in.ok_or(ExamError::Unavailable)?;
        self.clear().await?;
        self.check_version().await?;

        let browser = sign_in.browser.as_ref();
        let token = google::connect(&self.share.api, &sign_in.client, browser, self.cancel).await?;
        // A connection that did not get through keeps nothing, so a signed
        // out page never holds an account to resume later.
        if let Err(error) = interrupt(self.cancel, self.recheck(token)).await {
            self.clear().await?;
            return Err(error);
        }
        Ok(self.account_answer())
    }

    pub(super) async fn account(&mut self) -> Result<ExamAnswer, ExamError> {
        if self.session.saved.is_some() && self.session.token.is_none() {
            let resumed = self.resume().await;
            self.apply_session_error(&resumed).await?;
            if let Err(error) = resumed {
                let offline = error.temporarily_unavailable() && self.session.is_registered();
                let signed_out = matches!(
                    error,
                    ExamError::Expired | ExamError::Denied | ExamError::Administrator
                );
                if !offline && !signed_out {
                    return Err(error);
                }
            }
        }
        Ok(self.account_answer())
    }

    fn account_answer(&self) -> ExamAnswer {
        self.share.publisher.session(&self.session);
        ExamAnswer::Account(self.share.publisher.current())
    }

    pub(super) async fn accept_terms(&mut self) -> Result<ExamAnswer, ExamError> {
        if !matches!(self.session.status, ExamAccountStatus::NeedsConsent) {
            return Err(ExamError::InvalidInput);
        }
        if self.session.token()?.expires_soon() {
            self.renew().await?;
        }

        self.session.register_attempted = true;
        let mut answer = self.register().await;
        if matches!(answer, Err(ExamError::Expired)) {
            self.renew().await?;
            answer = self.register().await;
        }
        if !answer?.ok {
            return Err(ExamError::Response);
        }

        // The token issued after register carries the grant.
        self.renew().await?;
        let token = self.session.token()?.clone();
        self.connect_granted(token).await?;
        Ok(self.account_answer())
    }

    async fn register(&self) -> Result<Registered, ExamError> {
        let token = self.session.token()?;
        let request = self.post(&["auth", "register"])?;
        let request = request.bearer_auth(&token.id_token).json(&json!({}));
        self.share.api.service(request).await
    }

    /// Refuse the terms: leave the account and, as the website does, ask the
    /// service to forget one that never registered.
    pub(super) async fn decline(&mut self) -> Result<ExamAnswer, ExamError> {
        if !matches!(self.session.status, ExamAccountStatus::NeedsConsent) {
            return Err(ExamError::InvalidInput);
        }

        // A token that expired on the consent page could not ask; signing
        // out goes ahead whatever the refresh gives.
        let token = self.session.token.as_ref();
        if token.is_some_and(SessionToken::expires_soon) {
            let _ = interrupt(self.cancel, self.renew()).await;
        }
        if let Some(token) = &self.session.token {
            if self.never_registered(token) {
                let _ = interrupt(self.cancel, self.discard(token)).await;
            }
        }

        self.clear().await?;
        Ok(self.account_answer())
    }

    /// Whether the service may forget `token`'s account.
    fn never_registered(&self, token: &SessionToken) -> bool {
        !token.saved.registered && !self.session.register_attempted
    }

    /// `POST /api/auth/discard` for `token`'s account, which deletes an
    /// account that never registered. Its answer is not read; callers ignore
    /// its failure.
    async fn discard(&self, token: &SessionToken) -> Result<(), ExamError> {
        let request = self.post(&["auth", "discard"])?;
        let request = request.bearer_auth(&token.id_token).json(&json!({}));
        self.share.api.fire(request.timeout(DISCARD_TIMEOUT)).await
    }

    /// The stored account after a restart: a new token, then the service's
    /// profile, asking `claims/refresh` again only if it refuses.
    pub(super) async fn resume(&mut self) -> Result<(), ExamError> {
        let saved = self.session.account()?.clone();
        let token = self.refresh(&saved).await?;
        match self.connect_profile(token.clone()).await {
            Err(ExamError::Denied | ExamError::Consent) => self.recheck(token).await,
            result => result,
        }
    }

    /// A new ID token for the current account, keeping its state.
    async fn renew(&mut self) -> Result<(), ExamError> {
        let saved = self.session.account()?.clone();
        self.refresh(&saved).await.map(drop)
    }

    /// A new ID token for `saved`'s account, which the session holds from
    /// now on. Every refresh goes through here, so a later step that fails
    /// never leaves the session on the token or refresh token it replaced.
    async fn refresh(&mut self, saved: &SavedSession) -> Result<SessionToken, ExamError> {
        let token = identity::refresh(&self.share.api, saved).await?;
        self.remember(&token);
        self.session.token = Some(token.clone());
        Ok(token)
    }

    /// `GET /api/me` with `token`: a profile connects the account, none
    /// (while the service grants before consent) leads to the consent page.
    async fn connect_profile(&mut self, mut token: SessionToken) -> Result<(), ExamError> {
        let request = self.get(&["me"])?.bearer_auth(&token.id_token);
        let me: Result<Me, _> = self.share.api.service(request).await;
        let me = me.map_err(ExamError::of_endpoint_without_item)?;
        match me.profile {
            Some(profile) if profile.role == "admin" => return Err(ExamError::Administrator),
            Some(_) => {}
            None => {
                self.await_consent(token);
                return Ok(());
            }
        }

        token.saved.registered = true;
        self.session.status = ExamAccountStatus::Connected;
        self.remember(&token);
        self.session.token = Some(token);
        self.settle_upload();
        Ok(())
    }

    /// `connect_profile` for a token the service has just granted. A refusal
    /// now is the grant not having reached every check yet: try later,
    /// keeping the account, so the account is asked about at most once per
    /// action.
    async fn connect_granted(&mut self, token: SessionToken) -> Result<(), ExamError> {
        match self.connect_profile(token).await {
            Err(ExamError::Denied | ExamError::Consent) => Err(ExamError::Unavailable),
            result => result,
        }
    }

    /// Ask `claims/refresh` about `token`'s account and bring the session in
    /// line with the answer: a granted account takes a new token and its
    /// profile, one that has to accept the terms waits on the consent page,
    /// and one the service refuses is told to forget an account that never
    /// registered before it is signed out.
    async fn recheck(&mut self, token: SessionToken) -> Result<(), ExamError> {
        let request = self.post(&["auth", "claims", "refresh"])?;
        let request = request.bearer_auth(&token.id_token).json(&json!({}));
        let claim: Result<Claim, _> = self.share.api.service(request).await;
        let claim = claim.map_err(ExamError::of_endpoint_without_item)?;
        if claim.allowed {
            let updated = self.refresh(&token.saved).await?;
            return self.connect_granted(updated).await;
        }
        if claim.eligible {
            self.await_consent(token);
            return Ok(());
        }

        // A registered account refused later (taken off the list) is only
        // signed out here: the service keeps it.
        if self.never_registered(&token) {
            let _ = self.discard(&token).await;
        }
        Err(ExamError::Denied)
    }

    /// Hold the session on the consent page with `token` in memory.
    fn await_consent(&mut self, mut token: SessionToken) {
        token.saved.registered = false;
        self.session.status = ExamAccountStatus::NeedsConsent;
        self.remember(&token);
        self.session.token = Some(token);
        self.settle_upload();
    }

    /// Keep `token`'s grant: in memory, and in the vault only for a
    /// registered account. An unregistered one does not outlive the app, so
    /// a restart starts the connection over and no stale `registered` record
    /// stays behind.
    fn remember(&mut self, token: &SessionToken) {
        self.session.saved = Some(token.saved.clone());
        // Token rotation remains usable in memory if the keychain is
        // temporarily locked; each successful refresh tries again.
        let vault = &self.share.vault;
        if !token.saved.registered {
            let _ = vault.delete(ACCOUNT);
        } else if let Ok(data) = serde_json::to_string(&token.saved) {
            let _ = vault.store(ACCOUNT, &data);
        }
    }

    /// Brings the session in line with a failure that ends it.
    pub(super) async fn apply_session_error<T>(
        &mut self,
        result: &Result<T, ExamError>,
    ) -> Result<(), ExamError> {
        match result {
            Err(ExamError::Expired | ExamError::Denied | ExamError::Administrator) => {
                self.clear().await?
            }
            Err(ExamError::Unsupported) => {
                self.session.status = ExamAccountStatus::Unsupported;
                // If the version gate opens again, re-establish the account
                // through its stored session instead of showing stale state.
                self.session.token = None;
            }
            _ => {}
        }
        Ok(())
    }

    /// Signs out here: the session, its record in the vault and its files.
    pub(super) async fn clear(&mut self) -> Result<(), ExamError> {
        self.session.token = None;
        self.session.register_attempted = false;
        self.session.status = ExamAccountStatus::Disconnected;
        self.session.version_check = None;
        self.share.upload.settled(false);
        let vault = &self.share.vault;
        vault.delete(ACCOUNT).map_err(|_| ExamError::Storage)?;
        if let Some(saved) = self.session.saved.take() {
            cache::erase(&self.share.account_folder(&saved.uid)).await?;
        }
        Ok(())
    }

    /// Send `request` for the connected account. An expired token is renewed
    /// and the request sent again; a refusal as not allowed or not
    /// registered asks `claims/refresh` once, and the request is sent once
    /// more if the account is still connected. Each send is a fresh copy of
    /// `request`, at most three.
    pub(super) async fn call<T: DeserializeOwned>(
        &mut self,
        request: RequestBuilder,
    ) -> Result<T, ExamError> {
        if self.session.token.is_none() {
            self.resume().await?;
        }
        self.check_connected()?;
        if self.session.token()?.expires_soon() {
            self.renew().await?;
        }

        let mut result = self.send(&request).await;
        if matches!(result, Err(ExamError::Expired)) {
            self.renew().await?;
            result = self.send(&request).await;
        }
        if matches!(result, Err(ExamError::Denied | ExamError::Consent)) {
            let token = self.session.token()?.clone();
            self.recheck(token).await?;
            self.check_connected()?;
            result = match self.send(&request).await {
                // Granted just now, yet refused again: try later.
                Err(ExamError::Denied | ExamError::Consent) => Err(ExamError::Unavailable),
                result => result,
            };
        }
        result
    }

    /// One copy of `request`, with the session's token.
    async fn send<T: DeserializeOwned>(&self, request: &RequestBuilder) -> Result<T, ExamError> {
        let token = self.session.token()?;
        let copy = request.try_clone().ok_or(ExamError::Response)?;
        let api = &self.share.api;
        api.service(copy.bearer_auth(&token.id_token)).await
    }

    fn check_connected(&self) -> Result<(), ExamError> {
        match self.session.status {
            ExamAccountStatus::Connected => Ok(()),
            ExamAccountStatus::NeedsConsent => Err(ExamError::Consent),
            ExamAccountStatus::Disconnected | ExamAccountStatus::Unsupported => {
                Err(ExamError::Unsupported)
            }
        }
    }

    /// Delete the account on the service, as its website's account page
    /// does, then forget it here with everything kept for it.
    pub(super) async fn delete_account(&mut self) -> Result<ExamAnswer, ExamError> {
        let request = self.post(&["users", "delete"])?.json(&json!({}));
        let _: Value = self.call(request).await?;

        // The upload journal, and the one 1.4.0 kept under its old name: a
        // deleted account keeps nothing of its drafts here either.
        let account = self.session.saved.as_ref();
        let journals = account.map(|saved| self.share.upload_journals(&saved.uid));
        self.clear().await?;
        for journal in journals.into_iter().flatten() {
            journal.remove_if_kept().await?;
        }
        Ok(self.account_answer())
    }
}
