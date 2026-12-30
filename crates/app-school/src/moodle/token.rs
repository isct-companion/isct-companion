//! The token of the mobile web service: held for one account generation, kept
//! in the vault, and got with a launch when there is none that works.
use super::{client::sign_in_redirect, launch, MoodleClient, MoodleError, MoodleFunction};
use crate::{
    hosts::NetError,
    session::{
        auth::{MoodleToken, SchoolAuthProfile},
        Attempt,
    },
};
use app_infra::{
    http::{Body, Limits},
    lock::Guarded,
};
use app_rules::school::lms::LMS_WWWROOT;
use reqwest::Method;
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

pub(super) enum TokenState {
    Absent {
        launchable: bool,
    },
    Held {
        token: MoodleToken,
        unavailable: HashSet<MoodleFunction>,
    },
}

impl MoodleClient {
    /// What is known of the token in account generation `generation`.
    pub fn token_fact(&self, generation: u64) -> TokenFact {
        match self
            .slot
            .guard()
            .as_ref()
            .filter(|slot| slot.generation == generation)
        {
            None => TokenFact::Unchecked,
            Some(Slot {
                state: TokenState::Absent { launchable },
                ..
            }) => TokenFact::Absent { launchable: *launchable },
            Some(Slot {
                state: TokenState::Held { unavailable, .. },
                ..
            }) => TokenFact::Held { unavailable: unavailable.clone() },
        }
    }

    /// The held token of `generation`, or its absence, as it is now.
    fn current(&self, generation: u64) -> Option<Result<MoodleToken, bool>> {
        let slot = self.slot.guard();
        let slot = slot.as_ref().filter(|slot| slot.generation == generation)?;
        Some(match &slot.state {
            TokenState::Held { token, .. } => Ok(token.clone()),
            TokenState::Absent { launchable } => Err(*launchable),
        })
    }

    pub(super) fn set(&self, generation: u64, state: TokenState) {
        *self.slot.guard() = Some(Slot { generation, state });
        self.signal.changed();
    }

    /// Changes the slot by `change`, which sees it and decides under the one
    /// lock, so no newer token installed meanwhile is overwritten; listeners
    /// hear of a change after the lock is released.
    fn update<R>(&self, change: impl FnOnce(&mut Option<Slot>) -> (R, bool)) -> R {
        let (result, changed) = self.slot.with(change);
        if changed {
            self.signal.changed();
        }
        result
    }

    /// The function `function` failed under `token` in a way the session
    /// cookie may serve: a fact of that token only, dropped with it.
    pub(super) fn function_unavailable(
        &self,
        generation: u64,
        token: &MoodleToken,
        function: MoodleFunction,
    ) {
        let added = self.update(|slot| {
            let added = match slot.as_mut() {
                Some(Slot {
                    generation: held,
                    state: TokenState::Held { token: current, unavailable },
                }) if *held == generation && current == token => unavailable.insert(function),
                _ => false,
            };
            (added, added)
        });
        if added {
            log::warn!(target: "app_school::moodle", "LMS token cannot serve {}; its keys read with the session cookie", function.name());
        }
    }

    /// `token` was refused right after a renewal: it is no token, and a
    /// launch gives none that works.
    pub(super) fn refused(&self, generation: u64, token: &MoodleToken) {
        self.update(|slot| {
            let refused = matches!(
                slot.as_ref(),
                Some(Slot { generation: held, state: TokenState::Held { token: current, .. } })
                    if *held == generation && current == token
            );
            if refused {
                *slot = Some(Slot {
                    generation,
                    state: TokenState::Absent { launchable: false },
                });
            }
            ((), refused)
        });
    }

    /// The vault's token; `Ok(Err(()))` when the vault could not be read,
    /// which says nothing about whether one is saved. The read may delete
    /// the item (`SchoolAuthService::load_moodle_token`), so it holds a
    /// permit of `attempt`'s account generation until it ends, however the
    /// caller ends: a sign-out or reset waits for it, and once one closed the
    /// generation it does not run (`Cancelled`).
    async fn vault_token(
        &self,
        attempt: &Attempt,
    ) -> Result<Result<Option<MoodleToken>, ()>, MoodleError> {
        let permit = attempt
            .write_permit()
            .ok_or(MoodleError::Net(NetError::Cancelled))?;
        let auth = self.auth.clone();
        Ok(
            match tokio::task::spawn_blocking(move || {
                let _permit = permit;
                auth.load_moodle_token(SchoolAuthProfile::Science)
            })
            .await
            {
                Ok(Ok(token)) => Ok(token),
                Ok(Err(error)) => {
                    log::warn!(target: "app_school::moodle", "LMS token vault read failed: {error}");
                    Err(())
                }
                Err(_) => Err(()),
            },
        )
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
        match self.current(generation) {
            Some(Ok(token)) => return Ok(token),
            Some(Err(false)) => {
                return Err(MoodleError::ServiceUnavailable("the LMS offers no token".into()))
            }
            Some(Err(true)) => {}
            None => match self.vault_token(attempt).await? {
                Ok(Some(token)) => {
                    self.set(
                        generation,
                        TokenState::Held {
                            token: token.clone(),
                            unavailable: HashSet::new(),
                        },
                    );
                    return Ok(token);
                }
                Ok(None) => self.set(generation, TokenState::Absent { launchable: true }),
                // Unchecked still: a launch may get one all the same.
                Err(()) => {}
            },
        }
        self.launch_held(attempt, generation).await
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
        // Refused: absent until a renewal gets another. Decided and set
        // under the slot's one lock, so a refusal recorded meanwhile stays.
        let renew = self.update(|slot| {
            let current = slot.as_ref().filter(|slot| slot.generation == generation);
            match current.map(|slot| &slot.state) {
                Some(TokenState::Held { token, .. }) if token != refused => {
                    (Err(Ok(token.clone())), false)
                }
                Some(TokenState::Absent { launchable: false }) => (Err(Err(())), false),
                _ => {
                    *slot = Some(Slot {
                        generation,
                        state: TokenState::Absent { launchable: true },
                    });
                    (Ok(()), true)
                }
            }
        });
        match renew {
            Ok(()) => {}
            Err(Ok(current)) => return Ok(current),
            Err(Err(())) => {
                return Err(MoodleError::ServiceUnavailable("the LMS offers no token".into()))
            }
        }
        self.persist_token(attempt, None).await;
        self.launch_held(attempt, generation).await
    }

    /// A launch, kept as the generation's token. A launch the LMS answers
    /// with no token marks it absent for good in this generation.
    async fn launch_held(
        &self,
        attempt: &Attempt,
        generation: u64,
    ) -> Result<MoodleToken, MoodleError> {
        match self.launch(attempt).await {
            Ok(token) => {
                self.persist_token(attempt, Some(token.clone())).await;
                self.set(
                    generation,
                    TokenState::Held {
                        token: token.clone(),
                        unavailable: HashSet::new(),
                    },
                );
                Ok(token)
            }
            Err(error @ MoodleError::ServiceUnavailable(_)) => {
                self.set(generation, TokenState::Absent { launchable: false });
                Err(error)
            }
            Err(error) => Err(error),
        }
    }

    /// One `launch.php` GET with the LMS cookie, redirects off.
    async fn launch(&self, attempt: &Attempt) -> Result<MoodleToken, MoodleError> {
        let passport = launch::new_passport();
        let url = launch::launch_url(LMS_WWWROOT, &passport)
            .map_err(|_| MoodleError::Malformed("launch URL"))?;
        let response =
            Self::cookie_send(attempt, Method::GET, url.clone(), Body::None, Limits::page).await?;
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
            Err(launch::LaunchError::NotLaunch) if sign_in_redirect(&location, &url) => {
                Err(MoodleError::SignInRequired)
            }
            Err(launch::LaunchError::NotLaunch) => {
                Err(MoodleError::ServiceUnavailable("launch redirected elsewhere".into()))
            }
            Err(launch::LaunchError::Malformed) => {
                Err(MoodleError::ServiceUnavailable("launch answer malformed".into()))
            }
            Err(launch::LaunchError::SignatureMismatch) => {
                Err(MoodleError::ServiceUnavailable("launch signature mismatch".into()))
            }
        }
    }
}
