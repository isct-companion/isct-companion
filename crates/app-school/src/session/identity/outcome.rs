//! What the end of a sign-in does: to the identity, the holds, the failures
//! that count and the vault, and what its callers hear. One table (`of`);
//! the sign-in carries it out.

use super::{problem, Ended, How};
use crate::session::{
    auth::SchoolCredentials, hold::Hold, SchoolSignInProblem, SchoolSignInProblemKind as Kind,
    Snapshot, RETRY_NOT_BEFORE,
};
use chrono::{DateTime, Utc};
use std::time::Duration;

/// How a sign-in ended.
pub(super) enum End {
    /// The school accepted these credentials.
    SignedIn(Snapshot, SchoolCredentials),
    /// The school refused these credentials, or wants the person on its page.
    Refused(SchoolSignInProblem, SchoolCredentials),
    /// A refusal kept with the saved credentials held them back.
    HeldBack(SchoolSignInProblem),
    NothingSaved,
    /// No verdict: the network, no answer, a vault that gave nothing.
    Unavailable(SchoolSignInProblem),
    /// The target site showed its maintenance page (already its session's
    /// fact): no verdict. Its host is paused for `left` from now.
    Maintenance {
        left: Duration,
    },
    /// The school answered 429: no sign-in until then (`hold`).
    RateLimited(DateTime<Utc>),
    Offline,
    /// No verdict within `SIGN_IN_DEADLINE`.
    TimedOut,
    /// Cancelled before the school's verdict.
    Stopped,
}

/// What an end does. A replaced sign-in does only the first two.
pub(super) struct Outcome {
    /// It counts toward a firm hold (d/wkdrtx).
    pub(super) counts: bool,
    /// The school asked to slow down: nothing lifts it early, a Connect
    /// included.
    pub(super) limit: Option<Hold>,
    /// The account's identity from now on, made with these credentials: the
    /// vault keeps a Connect's, and drops their refusal.
    pub(super) result: Result<(Snapshot, SchoolCredentials), Ended>,
    /// How long the next sign-in waits, and why.
    pub(super) pause: Option<(Duration, SchoolSignInProblem)>,
    /// The credentials the vault keeps the school's refusal with.
    pub(super) refused: Option<SchoolCredentials>,
}

impl Outcome {
    /// `submitted`: a secret went out. `replaced`: it is no longer the
    /// account's sign-in, which a Connect or Retry ended by replacing it, and
    /// not Core or the system.
    pub(super) fn of(end: End, submitted: bool, how: &How, replaced: bool) -> Self {
        match end {
            End::SignedIn(snapshot, credentials) => Self::only(Ok((snapshot, credentials))),
            // Only a verdict on a secret the school was sent is about these
            // credentials. A page that stopped a sign-in on Core's own before
            // it sent any is no verdict: it holds, or sync would sign in
            // again at once, forever, since nothing it holds on would change.
            End::Refused(problem, _) if !submitted && matches!(how, How::Background) => {
                Self::no_verdict(how, RETRY_NOT_BEFORE, problem)
            }
            End::Refused(problem, credentials) => Self {
                // A page the school stops at after accepting the credentials
                // (the LMS's site policies) is not theirs.
                counts: submitted && !problem.kind.accepted_credentials(),
                // A Connect keeps no page that needs the person.
                refused: (submitted && !(how.connects() && problem.kind.needs_web()))
                    .then_some(credentials),
                ..Self::only(Err(Ended::Refused(problem)))
            },
            End::HeldBack(problem) => Self::only(Err(Ended::Refused(problem))),
            End::NothingSaved => Self::only(Err(Ended::NotConfigured)),
            End::Unavailable(problem) => Self {
                counts: submitted,
                ..Self::no_verdict(how, RETRY_NOT_BEFORE, problem)
            },
            End::Maintenance { left } => {
                let closed = problem(Kind::Network, "the school's site is under maintenance");
                Self::no_verdict(how, left, closed)
            }
            End::RateLimited(until) => {
                let hold = Hold::rate_limited(until);
                Self {
                    limit: Some(hold.clone()),
                    ..Self::only(Err(Ended::Unavailable(hold.problem)))
                }
            }
            End::Offline => Self::only(Err(Ended::Offline)),
            // A password already sent is the school's to judge: wait, and
            // never resend it at once. It counts when the person's next Retry
            // or Connect replaced it too: pressing again must not send it any
            // number of times.
            ended @ (End::TimedOut | End::Stopped) if submitted => Self {
                counts: replaced || matches!(ended, End::TimedOut),
                ..Self::no_verdict(
                    how,
                    RETRY_NOT_BEFORE,
                    problem(
                        Kind::Unanswered,
                        "the sign-in ended before the school answered",
                    ),
                )
            },
            End::TimedOut => {
                let slow = problem(Kind::Network, "the sign-in took too long");
                Self::no_verdict(how, RETRY_NOT_BEFORE, slow)
            }
            End::Stopped => Self::only(Err(Ended::Stopped)),
        }
    }

    /// The result, and nothing else.
    fn only(result: Result<(Snapshot, SchoolCredentials), Ended>) -> Self {
        Self {
            counts: false,
            limit: None,
            result,
            pause: None,
            refused: None,
        }
    }

    /// The school said nothing about the credentials: every sign-in but a
    /// Connect holds the next one.
    fn no_verdict(how: &How, left: Duration, problem: SchoolSignInProblem) -> Self {
        Self {
            pause: (!how.connects()).then(|| (left, problem.clone())),
            ..Self::only(Err(Ended::Unavailable(problem)))
        }
    }
}
