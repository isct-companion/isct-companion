//! The token of the mobile web service: held for one account generation, kept
//! in the vault, and got with a launch when there is none that works.
use super::{
    client::sign_in_redirect,
    launch::{self, LaunchError},
    MoodleClient, MoodleError, MoodleFunction,
};
use crate::{
    hosts::NetError,
    session::{
        auth::{MoodleToken, SchoolAuthProfile},
        Attempt,
    },
};
use app_infra::lock::Guarded;
use app_rules::school::lms::LMS_WWWROOT;
use std::collections::HashSet;

/// The LMS token as sync reads it, for the account generation asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenFact {
    /// Not looked for in this generation yet (the vault not read, or its
    /// read failed): try-able.
    Unchecked,
    /// Confirmed absent: the vault holds none, or the token was refused and
    /// its renewal failed. `launchable`: a launch with the session cookie
    /// may still get one (false once the LMS answered that it offers none).
    Absent { launchable: bool },
    /// A token is held; the functions it was found unable to serve.
    Held {
        unavailable: HashSet<MoodleFunction>,
    },
}

/// The token of one account generation.
pub(super) struct Slot {
    generation: u64,
    state: TokenState,
}

#[derive(Clone)]
pub(super) enum TokenState {
    Absent {
        launchable: bool,
    },
    Held {
        token: MoodleToken,
        unavailable: HashSet<MoodleFunction>,
    },
}

/// What the vault says of the token.
enum Saved {
    Token(MoodleToken),
    Nothing,
    /// It could not be read, which says nothing about whether one is saved.
    Unknown,
}

/// What follows the refusal of a token.
enum Renewal {
    Launch,
    /// Another caller renewed it already.
    Done(MoodleToken),
    /// The LMS answered that it offers none.
    NotOffered,
}

fn no_token_offered() -> MoodleError {
    MoodleError::ServiceUnavailable("the LMS offers no token".into())
}

impl MoodleClient {
    /// What is known of the token in account generation `generation`.
    pub fn token_fact(&self, generation: u64) -> TokenFact {
        match self.token_state(generation) {
            None => TokenFact::Unchecked,
            Some(TokenState::Absent { launchable }) => TokenFact::Absent { launchable },
            Some(TokenState::Held { unavailable, .. }) => TokenFact::Held { unavailable },
        }
    }

    fn token_state(&self, generation: u64) -> Option<TokenState> {
        let slot = self.slot.guard();
        let slot = slot.as_ref().filter(|slot| slot.generation == generation)?;
        Some(slot.state.clone())
    }

    pub(super) fn set(&self, generation: u64, state: TokenState) {
        *self.slot.guard() = Some(Slot { generation, state });
        self.signal.changed();
    }

    fn hold(&self, generation: u64, token: &MoodleToken) {
        let state = TokenState::Held {
            token: token.clone(),
            unavailable: HashSet::new(),
        };
        self.set(generation, state);
    }

    /// Changes the state while `token` is the one held, seen and decided under
    /// the one lock, so no newer token installed meanwhile is overwritten.
    /// `change` says whether it changed anything; listeners hear of it after
    /// the lock is released.
    fn change_held(
        &self,
        generation: u64,
        token: &MoodleToken,
        change: impl FnOnce(&mut TokenState) -> bool,
    ) -> bool {
        let changed = self.slot.with(|slot| {
            let held = slot.as_mut().filter(|slot| slot.generation == generation);
            held.map(|slot| &mut slot.state)
                .filter(
                    |state| matches!(state, TokenState::Held { token: held, .. } if held == token),
                )
                .is_some_and(change)
        });
        if changed {
            self.signal.changed();
        }
        changed
    }

    /// The function `function` failed under `token` in a way the session
    /// cookie may serve: a fact of that token only, dropped with it.
    pub(super) fn function_unavailable(
        &self,
        generation: u64,
        token: &MoodleToken,
        function: MoodleFunction,
    ) {
        let added = self.change_held(generation, token, |state| match state {
            TokenState::Held { unavailable, .. } => unavailable.insert(function),
            TokenState::Absent { .. } => false,
        });
        if added {
            log::warn!(target: "app_school::moodle", "LMS token cannot serve {}; its keys read with the session cookie", function.name());
        }
    }

    /// `token` was refused right after a renewal: it is no token, and a
    /// launch gives none that works.
    pub(super) fn refused(&self, generation: u64, token: &MoodleToken) {
        self.change_held(generation, token, |state| {
            *state = TokenState::Absent { launchable: false };
            true
        });
    }

    /// The token `refused` is absent until a renewal gets another. Decided and
    /// set under the slot's one lock, so a refusal recorded meanwhile stays.
    fn begin_renewal(&self, generation: u64, refused: &MoodleToken) -> Renewal {
        let renewal = self.slot.with(|slot| {
            let current = slot.as_ref().filter(|slot| slot.generation == generation);
            match current.map(|slot| &slot.state) {
                Some(TokenState::Held { token, .. }) if token != refused => {
                    Renewal::Done(token.clone())
                }
                Some(TokenState::Absent { launchable: false }) => Renewal::NotOffered,
                _ => {
                    *slot = Some(Slot {
                        generation,
                        state: TokenState::Absent { launchable: true },
                    });
                    Renewal::Launch
                }
            }
        });
        if matches!(renewal, Renewal::Launch) {
            self.signal.changed();
        }
        renewal
    }

    /// The vault's token. The read may delete
    /// the item (`SchoolAuthService::load_moodle_token`), so it holds a
    /// permit of `attempt`'s account generation until it ends, however the
    /// caller ends: a sign-out or reset waits for it, and once one closed the
    /// generation it does not run (`Cancelled`).
    async fn saved_token(&self, attempt: &Attempt) -> Result<Saved, MoodleError> {
        let permit = attempt
            .write_permit()
            .ok_or(MoodleError::Net(NetError::Cancelled))?;
        let auth = self.auth.clone();
        let read = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            auth.load_moodle_token(SchoolAuthProfile::Science)
        })
        .await;
        Ok(match read {
            Ok(Ok(Some(token))) => Saved::Token(token),
            Ok(Ok(None)) => Saved::Nothing,
            Ok(Err(error)) => {
                log::warn!(target: "app_school::moodle", "LMS token vault read failed: {error}");
                Saved::Unknown
            }
            Err(_) => Saved::Unknown,
        })
    }

    /// Keeps `token` (or forgets it) in the vault. The write holds a permit
    /// of `attempt`'s account generation until it lands, so a sign-out or
    /// reset waits for it and a token never lands after it was deleted.
    async fn persist_token(&self, attempt: &Attempt, token: Option<MoodleToken>) {
        let Some(permit) = attempt.write_permit() else {
            return;
        };
        let auth = self.auth.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            match token {
                Some(token) => auth.store_moodle_token(SchoolAuthProfile::Science, &token),
                None => auth.delete_moodle_token(SchoolAuthProfile::Science),
            }
        })
        .await;
        if let Ok(Err(error)) = result {
            // The token still works for this process; the next launch
            // replaces it.
            log::warn!(target: "app_school::moodle", "LMS token vault write failed: {error}");
        }
    }

    /// The token in use: memory, else the vault, else a new launch.
    pub(crate) async fn token(&self, attempt: &Attempt) -> Result<MoodleToken, MoodleError> {
        let generation = attempt.account_generation();
        let _flight = self.flight.lock().await;
        attempt.authorize()?;

        match self.token_state(generation) {
            Some(TokenState::Held { token, .. }) => return Ok(token),
            Some(TokenState::Absent { launchable: false }) => return Err(no_token_offered()),
            Some(TokenState::Absent { launchable: true }) => {}
            None => match self.saved_token(attempt).await? {
                Saved::Token(token) => {
                    self.hold(generation, &token);
                    return Ok(token);
                }
                Saved::Nothing => self.set(generation, TokenState::Absent { launchable: true }),
                // Unchecked still: a launch may get one all the same.
                Saved::Unknown => {}
            },
        }

        self.launch_and_hold(attempt, generation).await
    }

    /// After `invalidtoken`: drop the token and launch again with the
    /// session cookie. Concurrent callers that saw the same refused token
    /// join one renewal. The refusal applies only to `refused`, the token
    /// the request used.
    pub(super) async fn renew_token(
        &self,
        attempt: &Attempt,
        refused: &MoodleToken,
    ) -> Result<MoodleToken, MoodleError> {
        let generation = attempt.account_generation();
        let _flight = self.flight.lock().await;
        attempt.authorize()?;

        match self.begin_renewal(generation, refused) {
            Renewal::Done(token) => Ok(token),
            Renewal::NotOffered => Err(no_token_offered()),
            Renewal::Launch => {
                self.persist_token(attempt, None).await;
                self.launch_and_hold(attempt, generation).await
            }
        }
    }

    /// A launch, kept as the generation's token. A launch the LMS answers
    /// with no token marks it absent for good in this generation.
    async fn launch_and_hold(
        &self,
        attempt: &Attempt,
        generation: u64,
    ) -> Result<MoodleToken, MoodleError> {
        let launched = self.launch(attempt).await;
        match &launched {
            Ok(token) => {
                self.persist_token(attempt, Some(token.clone())).await;
                self.hold(generation, token);
            }
            Err(MoodleError::ServiceUnavailable(_)) => {
                self.set(generation, TokenState::Absent { launchable: false });
            }
            Err(_) => {}
        }
        launched
    }

    /// One `launch.php` GET with the LMS cookie, redirects off.
    async fn launch(&self, attempt: &Attempt) -> Result<MoodleToken, MoodleError> {
        let passport = launch::new_passport();
        let url = launch::launch_url(LMS_WWWROOT, &passport)
            .map_err(|_| MoodleError::Malformed("launch URL"))?;
        let response = Self::cookie_get(attempt, url.clone()).await?;

        // A failing or busy host (5xx, 408, 429) says nothing about whether
        // this account may have a token: it is retried after a backoff like
        // any other LMS read (`approach/kyomu-maintenance-handling`). Only an answer of the launch
        // itself (a page instead of the redirect, a redirect elsewhere, a bad
        // signature) says the LMS offers none.
        if app_infra::http::host_failing(response.status) {
            return Err(MoodleError::Net(NetError::Http(response.status)));
        }
        if !(300..400).contains(&response.status) {
            return Err(MoodleError::ServiceUnavailable(format!(
                "launch HTTP {}",
                response.status
            )));
        }

        let location = response
            .location()
            .ok_or_else(|| MoodleError::ServiceUnavailable("launch without Location".into()))?;
        match launch::parse_launch_location(&location, LMS_WWWROOT, &passport) {
            Ok(token) => Ok(token),
            Err(LaunchError::NotLaunch) if sign_in_redirect(&location, &url) => {
                Err(MoodleError::SignInRequired)
            }
            Err(LaunchError::NotLaunch) => {
                Err(MoodleError::ServiceUnavailable("launch redirected elsewhere".into()))
            }
            Err(LaunchError::Malformed) => {
                Err(MoodleError::ServiceUnavailable("launch answer malformed".into()))
            }
            Err(LaunchError::SignatureMismatch) => {
                Err(MoodleError::ServiceUnavailable("launch signature mismatch".into()))
            }
        }
    }
}
