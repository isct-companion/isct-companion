//! How long each step on a school account may take, and that the steps fit
//! inside the operations that run them.

use app_infra::{http::Limits, web_view::WEB_STORE_LIMIT};
use std::time::Duration;

/// One account sign-in, waiting for the one-time password window included.
/// A sign-in does not stop when the caller that started it stops waiting,
/// so it needs its own bound.
pub(crate) const SIGN_IN_DEADLINE: Duration = Duration::from_secs(60);
/// A one-time password window with less left than this is skipped for the
/// next one: the time the code takes to reach the school, whose clock runs a
/// little ahead.
pub(crate) const OTP_MARGIN: Duration = Duration::from_secs(8);
/// After a network failure, the earliest the next sign-in may start.
pub(crate) const RETRY_NOT_BEFORE: Duration = Duration::from_secs(60);
/// One verification of an identity, everything included.
pub(crate) const VERIFY_DEADLINE: Duration = Duration::from_secs(30);
/// A web operation uses an identity verified less long ago as it is.
pub(crate) const VERIFIED_FRESH: Duration = Duration::from_secs(5 * 60);
/// One web operation, everything included: getting the identity ready (a
/// verification, a sign-in), its writes and its page loads.
pub(crate) const WEB_OPERATION_DEADLINE: Duration = Duration::from_secs(150);

const _: () = assert!(
    VERIFY_DEADLINE.as_secs() + SIGN_IN_DEADLINE.as_secs() + 2 * WEB_STORE_LIMIT.as_secs() + 30
        <= WEB_OPERATION_DEADLINE.as_secs()
);

/// The longest one sync key may take to read, from its start, sign-in
/// included. A key over it fails as `timeout`; a reset waits at most this
/// long for commits in progress.
pub const KEY_DEADLINE: Duration = Duration::from_secs(3 * 60);

// It covers one sign-in and two page reads; every other limit comes from the
// caller's deadline.
const _: () = assert!(
    SIGN_IN_DEADLINE.as_secs() + 2 * Limits::page().deadline.as_secs() <= KEY_DEADLINE.as_secs()
);
