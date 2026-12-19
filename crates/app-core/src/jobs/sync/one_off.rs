//! One-off reads of a school account, for the LMS writes: the engine's, held
//! by the account's facts too.
use super::{
    super::{
        engine::{self, Depth, OneOff},
        school::{
            self,
            holds::{credential_path, request_hold, Credential},
            keys::{profile_of, Lane},
            Held,
        },
    },
    PlanEngine,
};
use crate::school_auth::SchoolAuthProfile;
use app_infra::http::BoxFuture;
use app_rules::freshness::Key;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub(crate) type ReadRefused = engine::ReadRefused<Held>;

/// A one-off read the engine admits like a key: the same holds, the lane's
/// slots, the engine's ownership and a reset's cancellation. Requests with
/// the same `key` join the one queued or running.
#[cfg_attr(not(feature = "agent"), allow(dead_code))]
pub(crate) struct ReadRequest {
    /// What the read is for and how fresh it must be; equal keys share one
    /// read.
    pub(crate) key: String,
    pub(crate) lane: Lane,
    /// The account and the credential path the read uses.
    pub(crate) account: Option<(SchoolAuthProfile, &'static [Credential])>,
    pub(crate) deadline: Duration,
}

impl PlanEngine {
    /// A write starts on `key`'s resource: a read leased before now does not
    /// commit. Returns the revision a read after the write has.
    #[cfg_attr(not(feature = "agent"), allow(dead_code))]
    pub(crate) fn bump_resource(&self, key: &Key) -> u64 {
        self.bump_resources(std::slice::from_ref(key))[0]
    }

    /// Reads `key` in full and waits for a read leased at `revision` or later
    /// (`refresh`), unless a fact or the key's account holds it now.
    #[cfg_attr(not(feature = "agent"), allow(dead_code))]
    pub(crate) async fn refresh_key(&self, key: Key, revision: u64) -> Result<(), ReadRefused> {
        let credentials = engine::ReadJob::live(self.job());
        let lane = Lane::of(key.dataset);
        let account =
            profile_of(key.dataset).map(|profile| (profile, credential_path(&key, Depth::Full)));
        self.refresh(key, revision, |state| {
            request_hold(
                lane,
                account,
                &state.facts,
                Some(&credentials),
                app_infra::clock::now(),
            )
        })
        .await
    }

    /// Runs `work` as a one-off read on `request.lane` (`one_off`).
    #[cfg_attr(not(feature = "agent"), allow(dead_code))]
    pub(crate) async fn read<T, F>(&self, request: ReadRequest, work: F) -> Result<T, ReadRefused>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce(CancellationToken) -> BoxFuture<'static, T> + Send + 'static,
    {
        let credentials = self.job().readers().as_ref().map(school::credentials);
        let ReadRequest {
            key,
            lane,
            account,
            deadline,
        } = request;
        // Without sessions (an engine built alone) the read's own
        // transport decides what it can reach: no credentials, no account.
        self.one_off(
            OneOff {
                key,
                lane,
                deadline,
            },
            |state| {
                request_hold(
                    lane,
                    account,
                    &state.facts,
                    credentials.as_ref(),
                    app_infra::clock::now(),
                )
            },
            work,
        )
        .await
    }
}
