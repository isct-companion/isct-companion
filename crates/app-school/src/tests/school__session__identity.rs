//! One account's sign-in and verification: what may start one, who joins or
//! replaces whom, and what each end leaves behind.
//!
//! What the school says to a whole sign-in is the test's (`Logins`): the
//! pages it says it on are the school's own, which no test plays (AGENTS.md
//! §5); reading those runs against the real schools
//! (`school__session__login.rs`). Time is paused where a deadline matters.
use super::*;
use crate::{
    hosts::{Host, NetError, NetRequest, Response},
    session::{
        auth::{SchoolAuthProfile, SchoolAuthService, SchoolCredentials},
        hold::{self, Hold},
        login::LoginEnd,
        tests::{extic, saved_credentials, EXTIC_SESSION},
        Network, SchoolConnectOutcome, SchoolSessionState, SchoolSessions,
        SchoolSignInProblemKind as Kind, SignInPresentation, SignInRecovery, Transport,
    },
};
use app_infra::{
    http::BoxFuture,
    lock::Guarded,
    vault::{test_support::MemoryVault, SecretError, SecretVault},
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    sync::{oneshot, Notify},
    task::JoinHandle,
};

const PROFILE: SchoolAuthProfile = SchoolAuthProfile::Science;

/// Longer than any sign-in may take: past it one that should have ended
/// fails its test rather than hang it.
const PATIENCE: Duration = Duration::from_secs(90);

/// The sign-ins a test answers, in the order they reach the school. Without
/// one a sign-in goes to the sessions' transport.
#[derive(Default)]
pub(in crate::session) struct Logins(Mutex<VecDeque<Login>>);

pub(in crate::session) struct Login {
    submits: bool,
    reached: oneshot::Sender<SchoolCredentials>,
    answer: oneshot::Receiver<LoginEnd>,
}

impl Logins {
    pub(super) fn next(&self) -> Option<Login> {
        self.0.guard().pop_front()
    }
}

impl Login {
    pub(super) async fn run(
        self,
        credentials: &SchoolCredentials,
        submitted: &AtomicBool,
    ) -> LoginEnd {
        submitted.store(self.submits, Ordering::SeqCst);
        let _ = self.reached.send(credentials.clone());
        match self.answer.await {
            Ok(end) => end,
            // The school never answers.
            Err(_) => std::future::pending().await,
        }
    }
}

/// The test's side of one scripted sign-in.
struct School {
    reached: oneshot::Receiver<SchoolCredentials>,
    answer: oneshot::Sender<LoginEnd>,
}

impl School {
    /// The password the sign-in came with.
    async fn reached(&mut self) -> String {
        (&mut self.reached).await.unwrap().password
    }

    fn says(self, end: LoginEnd) {
        // A sign-in that was replaced or stopped no longer listens.
        let _ = self.answer.send(end);
    }
}

/// A vault whose read of the saved credentials waits for the test, or is
/// refused as a denied keychain refuses it, and which may refuse to save them.
#[derive(Clone, Default)]
struct HeldVault(Arc<HeldVaultState>);

#[derive(Default)]
struct HeldVaultState {
    items: MemoryVault,
    held: Mutex<bool>,
    released: std::sync::Condvar,
    reading: AtomicBool,
    denied: AtomicBool,
    full: AtomicBool,
}

impl HeldVault {
    fn hold(&self, held: bool) {
        self.0.reading.store(false, Ordering::SeqCst);
        *self.0.held.lock().unwrap() = held;
        self.0.released.notify_all();
    }

    /// Until somebody reads the saved credentials.
    async fn read(&self) {
        until(|| self.0.reading.load(Ordering::SeqCst)).await;
    }
}

impl SecretVault for HeldVault {
    fn store(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        if account == "school-accounts" && self.0.full.load(Ordering::SeqCst) {
            return Err(SecretError::Access("denied".into()));
        }
        self.0.items.store(account, secret)
    }
    fn load(&self, account: &str) -> Result<Option<String>, SecretError> {
        if account == "school-accounts" {
            self.0.reading.store(true, Ordering::SeqCst);
            let mut held = self.0.held.lock().unwrap();
            while *held {
                held = self.0.released.wait(held).unwrap();
            }
            if self.0.denied.load(Ordering::SeqCst) {
                return Err(SecretError::Access("denied".into()));
            }
        }
        self.0.items.load(account)
    }
    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.0.items.delete(account)
    }
}

/// Lets every task run until `done`. It yields rather than sleeps: under
/// paused time a sleep would never end while the vault is read.
async fn until(done: impl Fn() -> bool) {
    let started = std::time::Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "it never came");
        tokio::task::yield_now().await;
    }
}

/// Lets every task run as far as it gets.
async fn idle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

/// An account with saved credentials, or none.
struct Setup {
    sessions: SchoolSessions,
    vault: HeldVault,
}

impl Setup {
    fn saved() -> Self {
        let setup = Self::empty();
        setup
            .sessions
            .0
            .auth
            .promote(PROFILE, &saved_credentials())
            .unwrap();
        setup.sessions.assume_configured(PROFILE);
        setup
    }

    fn empty() -> Self {
        let vault = HeldVault::default();
        let sessions = SchoolSessions::new(None, Arc::new(SchoolAuthService::new(vault.clone())));
        Self { sessions, vault }
    }

    fn identity(&self) -> &Identity {
        &self.sessions.0.account(PROFILE).identity
    }

    /// The next sign-in to reach the school; `submits`: its password goes out.
    fn school(&self, submits: bool) -> School {
        let (reached, came) = oneshot::channel();
        let (answer, answered) = oneshot::channel();
        self.sessions.0.logins.0.guard().push_back(Login {
            submits,
            reached,
            answer: answered,
        });
        School {
            reached: came,
            answer,
        }
    }

    /// A sign-in nobody asked the person for, past the identity held now.
    fn sign_in(&self, how: How) -> JoinHandle<Result<u64, Ended>> {
        let sessions = self.sessions.clone();
        let seen = self.identity().generation();
        tokio::spawn(async move {
            let ended = sessions.0.sign_in(PROFILE, seen, how);
            tokio::time::timeout(PATIENCE, ended).await.unwrap()
        })
    }

    fn connect(&self, password: &str) -> JoinHandle<Heard> {
        let sessions = self.sessions.clone();
        let typed = with_password(password);
        tokio::spawn(async move {
            let ended = sessions.connect(PROFILE, typed);
            match tokio::time::timeout(PATIENCE, ended).await.unwrap() {
                Ok(outcome) => heard_outcome(&outcome),
                Err(_) => ("error", None),
            }
        })
    }

    fn state(&self) -> SchoolSessionState {
        self.sessions.snapshot().profile(PROFILE).state
    }

    /// The running hold, and how many failures count.
    fn limits(&self) -> (Option<Kind>, usize) {
        let (hold, failures) = self.identity().limits();
        let counted = serde_json::to_value(failures).unwrap();
        (
            hold.map(|hold| hold.problem.kind),
            counted.as_array().unwrap().len(),
        )
    }

    /// The same account after a relaunch, its saved session read back.
    async fn relaunched(&self) -> Self {
        let auth = Arc::new(SchoolAuthService::new(self.vault.clone()));
        let sessions = SchoolSessions::new(None, auth);
        sessions.0.restore(PROFILE).await;
        Self {
            sessions,
            vault: self.vault.clone(),
        }
    }

    fn saved_password(&self) -> Option<String> {
        let saved = self.sessions.0.auth.load(PROFILE).unwrap();
        saved.map(|credentials| credentials.password)
    }

    fn refusal(&self) -> Option<Kind> {
        let refusal = self.sessions.0.auth.refusal(PROFILE);
        refusal.map(|problem| problem.kind)
    }
}

fn with_password(password: &str) -> SchoolCredentials {
    SchoolCredentials {
        password: password.into(),
        ..saved_credentials()
    }
}

fn hold_of(kind: Kind) -> Hold {
    Hold {
        until: app_infra::clock::now() + chrono::Duration::minutes(5),
        problem: problem(kind, ""),
    }
}

/// What a caller hears: how it ended, and the reason as shells name it.
type Heard = (&'static str, Option<String>);

fn heard(how: &'static str, kind: Kind) -> Heard {
    let named = SignInPresentation::new("", Some(kind), []);
    (how, named.reason_key)
}

fn heard_end(ended: &Result<u64, Ended>) -> Heard {
    match ended {
        Ok(_) => ("signed in", None),
        Err(Ended::NotConfigured) => ("nothing saved", None),
        Err(Ended::Refused(problem)) => heard("refused", problem.kind),
        Err(Ended::Unavailable(problem)) => heard("unavailable", problem.kind),
        Err(Ended::Offline) => heard("unavailable", Kind::Network),
        Err(Ended::Stopped) => ("stopped", None),
        Err(Ended::NotSaved { .. }) => ("not saved", None),
    }
}

fn heard_outcome(outcome: &SchoolConnectOutcome) -> Heard {
    match outcome {
        SchoolConnectOutcome::Connected { .. } => ("signed in", None),
        SchoolConnectOutcome::Refused { reason, .. }
        | SchoolConnectOutcome::NeedsWeb { reason, .. } => heard("refused", *reason),
        SchoolConnectOutcome::Unreachable { presentation } => {
            let state = if presentation.state_key == "schoolSession.connect.maintenance" {
                "maintenance"
            } else {
                "unavailable"
            };
            (state, presentation.reason_key.clone())
        }
        SchoolConnectOutcome::NotSaved { .. } => ("not saved", None),
        SchoolConnectOutcome::Stopped { .. } => ("stopped", None),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Who {
    Background,
    Web,
    WebPastPause,
    Retry,
    /// A Connect with the saved credentials.
    Connect,
    /// A Connect with another password.
    ConnectOther,
}

const OTHER: &str = "typed";

impl Who {
    /// Signs in and answers what was heard; `None` for a Retry, which hears
    /// only the account's state.
    async fn signs_in(self, setup: &Setup) -> Option<Heard> {
        let how = match self {
            Self::Background => How::Background,
            Self::Web => How::Web { past_pause: false },
            Self::WebPastPause => How::Web { past_pause: true },
            Self::Retry => {
                setup.sessions.retry(PROFILE).await;
                return None;
            }
            Self::Connect => return Some(setup.connect("password").await.unwrap()),
            Self::ConnectOther => return Some(setup.connect(OTHER).await.unwrap()),
        };
        Some(heard_end(&setup.sign_in(how).await.unwrap()))
    }
}

// What stands in the way of a sign-in, and who goes through it: nobody
// through a firm hold (d/wkdrtx), whatever else is the case; only the person
// through a refusal of the saved credentials; the person and their Reload on
// a sign-in page through an ordinary hold; and with nothing saved only a
// Connect has something to send. The account says the same to shells and to
// sync. A sign-in the school accepts leaves nothing in the way.
#[tokio::test]
async fn each_obstacle_stops_who_it_is_for() {
    use SchoolSessionState::{Normal, NotConfigured, Refused, Unavailable};
    use Who::*;
    let nobody: &[Who] = &[];
    let person = [Retry, Connect, ConnectOther].as_slice();
    let reload = [WebPastPause, Retry, Connect, ConnectOther].as_slice();
    let all = [Background, Web, WebPastPause, Retry, Connect, ConnectOther];
    let refused = heard("refused", Kind::InvalidOtp);
    let held = heard("unavailable", Kind::Network);
    let firm = heard("unavailable", Kind::RateLimited);
    let nothing = ("nothing saved", None);
    let connects = [Connect, ConnectOther].as_slice();
    let (network, limited) = (Some(Kind::Network), Some(Kind::RateLimited));
    #[rustfmt::skip]
    let table = [
        // saved, refused, held by, who goes through, what the others hear, shown
        (true, false, None, all.as_slice(), None, Normal),
        (true, true, None, person, Some(refused.clone()), Refused),
        (true, false, network, reload, Some(held), Unavailable),
        (true, true, network, person, Some(refused), Refused),
        (true, false, limited, nobody, Some(firm.clone()), Unavailable),
        (true, true, limited, nobody, Some(firm.clone()), Unavailable),
        (false, false, None, connects, Some(nothing), NotConfigured),
        // Nothing saved shows first, and holds a Connect back no less.
        (false, false, limited, nobody, Some(firm), NotConfigured),
    ];
    for (saved, refused, held, through, others, shown) in table {
        for who in all {
            let case = format!("saved={saved} refused={refused} held={held:?} {who:?}");
            let setup = if saved {
                Setup::saved()
            } else {
                Setup::empty()
            };
            if refused {
                let problem = problem(Kind::InvalidOtp, "");
                let auth = &setup.sessions.0.auth;
                auth.record_refusal(PROFILE, &saved_credentials(), &problem)
                    .unwrap();
            }
            if let Some(kind) = held {
                setup.identity().assume_hold(hold_of(kind));
            }
            assert_eq!(setup.state(), shown, "{case}");
            let until = setup.identity().held_until();
            let admission = match shown {
                Normal => SignInAdmission::Allowed,
                Unavailable => SignInAdmission::Paused {
                    until: until.unwrap(),
                },
                _ => SignInAdmission::Person,
            };
            assert_eq!(
                setup.sessions.account_facts(PROFILE).sign_in,
                admission,
                "{case}"
            );

            let mut school = setup.school(true);
            let says = async {
                // Dropped unheard when the sign-in never gets there.
                if let Ok(sent) = (&mut school.reached).await {
                    school.says(LoginEnd::SignedIn(extic("new")));
                    return Some(sent.password);
                }
                None
            };
            let asks = async {
                let told = who.signs_in(&setup).await;
                setup.sessions.0.logins.0.guard().clear();
                told
            };
            let (told, sent) = tokio::join!(asks, says);
            if through.contains(&who) {
                let password = if who == ConnectOther {
                    OTHER
                } else {
                    "password"
                };
                assert_eq!(sent.as_deref(), Some(password), "{case}");
                if let Some(told) = told {
                    assert_eq!(told, ("signed in", None), "{case}");
                }
                assert!(setup.sessions.fresh(PROFILE).is_some(), "{case}");
                assert_eq!(setup.limits(), (None, 0), "{case}");
                assert_eq!(setup.saved_password().as_deref(), Some(password), "{case}");
            } else {
                assert_eq!(sent, None, "{case}");
                if let Some(told) = told {
                    assert_eq!(Some(told), others, "{case}");
                }
                assert_eq!(setup.state(), shown, "{case}");
                // A Retry finds out by itself that nothing is saved.
                let alone = who == Retry && !saved && held.is_none();
                let started = setup.identity().sign_ins_started();
                assert_eq!(started, u64::from(alone), "{case}");
            }
        }
    }
}

/// How a sign-in the school was asked for ends.
#[derive(Clone, Debug)]
enum Ends {
    Says(LoginEnd),
    /// No answer within `SIGN_IN_DEADLINE`.
    TimedOut,
    /// The system takes the background time back.
    Suspended,
}

/// What a sign-in leaves behind.
#[derive(Debug, PartialEq)]
struct Left {
    heard: Option<Heard>,
    /// Another identity than before, verified.
    identity: bool,
    hold: Option<Kind>,
    /// The failures that count, one of them from before.
    failures: usize,
    /// A refusal on record, in this process and after a relaunch.
    refusal: Option<Kind>,
    /// The hold and the failures outlive a relaunch.
    kept: bool,
    password: &'static str,
}

// Every end of a sign-in, with the password gone out or not, for who asked:
// what is heard, the identity, the hold, the failures toward a firm one, and
// what the vault keeps.
#[tokio::test(start_paused = true)]
async fn each_end_of_a_sign_in_leaves_what_it_says() {
    use Ends::{Says, Suspended, TimedOut};
    use Who::*;
    let own = [Background, Web, Retry].as_slice();
    let asked = [Web, Retry, Connect, ConnectOther].as_slice();
    let connects = [Connect, ConnectOther].as_slice();
    let all = [Background, Web, Retry, Connect, ConnectOther].as_slice();
    let core = [Background].as_slice();
    let saved = [Background, Web, Retry, Connect].as_slice();
    let other = [ConnectOther].as_slice();
    use Kind::{
        EmailOtp, InvalidCredentials, LmsPolicy, Maintenance, Network, RateLimited, Unanswered,
    };
    let signed_in = || Says(LoginEnd::SignedIn(extic("new")));
    let wrong = || Says(LoginEnd::Rejected(InvalidCredentials, String::new()));
    let page = |kind| Says(LoginEnd::NeedsWeb(kind, String::new()));
    let lost = |kind| Says(LoginEnd::Unavailable(kind, String::new()));
    let closed = || Says(LoginEnd::Maintenance("closed".into()));
    let until = app_infra::clock::now() + hold::RATE_LIMIT_DEFAULT;
    let refused = |kind| heard("refused", kind);
    let no_verdict = |kind| heard("unavailable", kind);
    #[rustfmt::skip]
    let table = [
        // end, submitted, who, what is heard, the hold, the failures, the
        // refusal kept, whether a relaunch knows the hold and the failures
        (signed_in(), true, all, ("signed in", None), None, 0, None, true),
        // The school's refusal is kept with the credentials it is about: a
        // Connect's input that is not the saved one leaves no trace of it.
        (wrong(), true, saved, refused(InvalidCredentials), None, 2, Some(InvalidCredentials), true),
        (wrong(), true, other, refused(InvalidCredentials), None, 2, None, true),
        // A page that needs the person: a Connect keeps none.
        (page(EmailOtp), true, own, refused(EmailOtp), None, 2, Some(EmailOtp), true),
        (page(EmailOtp), true, connects, refused(EmailOtp), None, 2, None, true),
        // Past accepted credentials it is no failure of theirs.
        (page(LmsPolicy), true, own, refused(LmsPolicy), None, 1, Some(LmsPolicy), false),
        (page(LmsPolicy), true, connects, refused(LmsPolicy), None, 1, None, false),
        // Nothing sent: no verdict on the credentials. One on Core's own
        // holds, or sync would sign in again at once, forever.
        (wrong(), false, core, no_verdict(InvalidCredentials), Some(InvalidCredentials), 1, None, false),
        (wrong(), false, asked, refused(InvalidCredentials), None, 1, None, false),
        (page(EmailOtp), false, core, no_verdict(EmailOtp), Some(EmailOtp), 1, None, false),
        (page(EmailOtp), false, asked, refused(EmailOtp), None, 1, None, false),
        // No verdict: only a Connect leaves no hold, and a password the
        // school may have seen counts.
        (lost(Unanswered), true, own, no_verdict(Unanswered), Some(Unanswered), 2, None, true),
        (lost(Unanswered), true, connects, no_verdict(Unanswered), None, 2, None, true),
        (lost(Network), false, own, no_verdict(Network), Some(Network), 1, None, false),
        (lost(Network), false, connects, no_verdict(Network), None, 1, None, false),
        (closed(), true, own, no_verdict(Maintenance), Some(Maintenance), 1, None, false),
        (closed(), true, connects, ("maintenance", None), None, 1, None, false),
        (TimedOut, true, own, no_verdict(Unanswered), Some(Unanswered), 2, None, true),
        (TimedOut, true, connects, no_verdict(Unanswered), None, 2, None, true),
        (TimedOut, false, own, no_verdict(Network), Some(Network), 1, None, false),
        (TimedOut, false, connects, no_verdict(Network), None, 1, None, false),
        // A 429 holds everyone, and is no failure besides.
        (Says(LoginEnd::RateLimited(until)), true, all, no_verdict(RateLimited), Some(RateLimited), 1, None, true),
        // Stopped by the system: the school's to judge once it was sent, and
        // no failure of the credentials.
        (Suspended, true, own, no_verdict(Unanswered), Some(Unanswered), 1, None, false),
        (Suspended, true, connects, no_verdict(Unanswered), None, 1, None, false),
        (Suspended, false, all, ("stopped", None), None, 1, None, false),
    ];
    for (ends, submits, who, heard, hold, failures, refusal, kept) in table {
        for who in who {
            let accepted = heard.0 == "signed in";
            let expected = Left {
                heard: (*who != Retry).then(|| heard.clone()),
                identity: accepted,
                hold,
                failures,
                refusal,
                kept,
                // An accepted Connect's is the saved one from now on.
                password: if accepted && *who == ConnectOther {
                    OTHER
                } else {
                    "password"
                },
            };
            let case = format!("{ends:?} submits={submits} {who:?}");
            assert_eq!(
                leaves(*who, submits, ends.clone()).await,
                expected,
                "{case}"
            );
        }
    }
}

async fn leaves(who: Who, submits: bool, ends: Ends) -> Left {
    let setup = Setup::saved();
    let mut earlier = hold::Failures::default();
    earlier.record(app_infra::clock::now());
    setup.identity().restore_limits(None, earlier);
    let before = setup.identity().generation();
    let mut school = setup.school(submits);
    let school = async {
        school.reached().await;
        assert_eq!(setup.state(), SchoolSessionState::SigningIn);
        match ends {
            Ends::Says(end) => school.says(end),
            Ends::TimedOut => {}
            Ends::Suspended => setup.sessions.suspend(),
        }
    };
    let (heard, ()) = tokio::join!(who.signs_in(&setup), school);
    let (hold, failures) = setup.limits();
    let refusal = setup.refusal();
    let relaunched = setup.relaunched().await;
    assert_eq!(relaunched.refusal(), refusal);
    let kept = relaunched.limits();
    assert!(kept == (hold, failures) || kept == (None, 0));
    let generation = setup.identity().generation();
    Left {
        heard,
        identity: generation != before && setup.identity().fresh() == Some(generation),
        hold,
        failures,
        refusal,
        kept: kept == (hold, failures),
        password: match relaunched.saved_password().as_deref() {
            Some("password") => "password",
            Some(OTHER) => OTHER,
            _ => "lost",
        },
    }
}

// What ends a sign-in before the school is asked: no network sends nothing
// and leaves nothing; a refusal on record that this process had not read yet
// holds the credentials back with the school's own reason.
#[tokio::test]
async fn a_sign_in_the_school_is_not_asked_for_changes_nothing() {
    let offline = Setup::saved();
    offline.sessions.network(Network::Offline);
    for who in [Who::Background, Who::Connect] {
        let heard_now = who.signs_in(&offline).await.unwrap();
        assert_eq!(heard_now, heard("unavailable", Kind::Network));
        assert_eq!(offline.limits(), (None, 0));
        assert_eq!(offline.state(), SchoolSessionState::Normal);
    }

    let setup = Setup::saved();
    let wrong = problem(Kind::InvalidCredentials, "");
    let auth = &setup.sessions.0.auth;
    auth.record_refusal(PROFILE, &saved_credentials(), &wrong)
        .unwrap();
    let auth = Arc::new(SchoolAuthService::new(setup.vault.clone()));
    let unread = Setup {
        sessions: SchoolSessions::new(None, auth),
        vault: setup.vault.clone(),
    };
    unread.sessions.assume_configured(PROFILE);
    let ended = unread.sign_in(How::Background).await.unwrap();
    assert_eq!(ended, Err(Ended::Refused(wrong)));
    assert_eq!(unread.identity().sign_ins_started(), 1);
    assert_eq!(unread.limits(), (None, 0));
    assert_eq!(unread.state(), SchoolSessionState::Refused);
}

// A Connect replaces the running sign-in at once: whoever waited for that one
// gets the Connect's identity, and the replaced one changes nothing, unless
// its password had gone out. Then it counts toward the firm hold, so pressing
// Connect again and again sends credentials only so often.
#[tokio::test]
async fn a_connect_replaces_the_running_sign_in() {
    for submitted in [false, true] {
        let setup = Setup::saved();
        let mut first = setup.school(submitted);
        let mut second = setup.school(true);
        let reads = [How::Background, How::Web { past_pause: false }].map(|how| setup.sign_in(how));
        assert_eq!(first.reached().await, "password");
        let connect = setup.connect(OTHER);
        assert_eq!(second.reached().await, OTHER);
        assert_eq!(setup.limits(), (None, usize::from(submitted)));
        assert_eq!(setup.identity().generation(), 0);
        first.says(LoginEnd::SignedIn(extic("old")));
        second.says(LoginEnd::SignedIn(extic("new")));
        assert_eq!(connect.await.unwrap(), ("signed in", None));
        for read in reads {
            assert_eq!(read.await.unwrap(), Ok(1));
        }
        assert_eq!(setup.identity().sign_ins_started(), 2);
        let (held, generation) = setup.identity().current().unwrap();
        assert_eq!((held.as_ref(), generation), (&extic("new"), 1));
        assert_eq!(setup.saved_password().as_deref(), Some(OTHER));
    }

    let setup = Setup::saved();
    let mut connects = Vec::new();
    for _ in 0..hold::FAILURE_LIMIT {
        let mut school = setup.school(true);
        connects.push(setup.connect(OTHER));
        school.reached().await;
    }
    // Its turn comes after the third replaced one ended.
    setup.vault.hold(true);
    let last = setup.connect(OTHER);
    setup.vault.read().await;
    until(|| setup.limits().0.is_some()).await;
    setup.vault.hold(false);
    let too_often = heard("unavailable", Kind::TooManyAttempts);
    assert_eq!(last.await.unwrap(), too_often);
    for replaced in connects {
        assert_eq!(replaced.await.unwrap(), ("stopped", None));
    }
    assert_eq!(setup.state(), SchoolSessionState::Unavailable);
}

// A sign-in is one commit with its vault writes, behind the account's commit
// lock. One replaced, or overtaken by a sign-out, while it waits there
// applies nothing: not the identity the school gave it, nor its credentials.
// A 429 holds everyone before that wait.
#[tokio::test]
async fn a_sign_in_overtaken_before_its_commit_applies_nothing() {
    let setup = Setup::saved();
    let account = setup.sessions.0.account(PROFILE);
    let commit = account.commit.lock().await;
    let mut first = setup.school(true);
    let replaced = setup.connect("overtaken");
    first.reached().await;
    first.says(LoginEnd::SignedIn(extic("old")));
    idle().await;
    let mut second = setup.school(true);
    let connect = setup.connect(OTHER);
    second.reached().await;
    second.says(LoginEnd::SignedIn(extic("new")));
    idle().await;
    assert_eq!(setup.identity().generation(), 0);
    drop(commit);
    assert_eq!(replaced.await.unwrap(), ("stopped", None));
    assert_eq!(connect.await.unwrap(), ("signed in", None));
    let (held, generation) = setup.identity().current().unwrap();
    assert_eq!((held.as_ref(), generation), (&extic("new"), 1));
    assert_eq!(setup.saved_password().as_deref(), Some(OTHER));
    assert_eq!(setup.limits(), (None, 0));

    let commit = account.commit.lock().await;
    let mut limits = setup.school(true);
    let limited = setup.connect(OTHER);
    limits.reached().await;
    let soon = app_infra::clock::now() + hold::RATE_LIMIT_DEFAULT;
    limits.says(LoginEnd::RateLimited(soon));
    until(|| setup.identity().held_firm().is_some()).await;
    let held = heard("unavailable", Kind::RateLimited);
    assert_eq!(setup.connect(OTHER).await.unwrap(), held);
    drop(commit);
    assert_eq!(limited.await.unwrap(), ("stopped", None));
    assert_eq!(setup.limits(), (Some(Kind::RateLimited), 0));

    for who in [Who::Background, Who::ConnectOther] {
        let setup = Setup::saved();
        let account = setup.sessions.0.account(PROFILE);
        let commit = account.commit.lock().await;
        let mut school = setup.school(true);
        let signs_in = who.signs_in(&setup);
        let signs_out = async {
            school.reached().await;
            school.says(LoginEnd::SignedIn(extic("new")));
            idle().await;
            let sessions = setup.sessions.clone();
            let leaving = tokio::spawn(async move { sessions.sign_out(PROFILE).await });
            until(|| account.owner.permit().is_none()).await;
            drop(commit);
            assert_eq!(leaving.await.unwrap(), Ok(true));
        };
        let (told, ()) = tokio::join!(signs_in, signs_out);
        // The identity was there; a Connect is told its credentials are not.
        let expected = match who {
            Who::Background => "signed in",
            _ => "stopped",
        };
        assert_eq!(told, Some((expected, None)));
        assert!(setup.identity().current().is_none());
        assert_eq!(setup.saved_password(), None);
        assert_eq!(setup.state(), SchoolSessionState::NotConfigured);
    }
}

// The school accepted a Connect whose credentials the vault does not save:
// the Connect hears it, the identity is the account's all the same, and a
// read that joined it goes on with that.
#[tokio::test]
async fn a_connect_not_saved_still_signs_its_joiners_in() {
    let setup = Setup::saved();
    setup.vault.0.full.store(true, Ordering::SeqCst);
    let mut school = setup.school(true);
    let connect = setup.connect(OTHER);
    school.reached().await;
    let read = setup.sign_in(How::Background);
    idle().await;
    school.says(LoginEnd::SignedIn(extic("new")));
    assert_eq!(connect.await.unwrap(), ("not saved", None));
    assert_eq!(read.await.unwrap(), Ok(1));
    assert_eq!(setup.sessions.fresh(PROFILE), Some(1));
    assert_eq!(setup.saved_password().as_deref(), Some("password"));
}

// While a Connect reads the vault nothing runs for its account, and a
// background read must not start a sign-in in that window: it would send the
// saved password right before the Connect sends the person's. It takes the
// Connect's sign-in, the newest Connect's when another overtook it; when the
// Connect ends without one, it signs in by itself.
#[tokio::test]
async fn a_background_read_starts_no_sign_in_while_a_connect_reads_the_vault() {
    enum Then {
        SignsIn,
        Overtaken,
        Fails,
    }
    for then in [Then::SignsIn, Then::Overtaken, Then::Fails] {
        let setup = Setup::saved();
        setup.vault.hold(true);
        let connect = match then {
            // Longer than a username can be.
            Then::Fails => {
                let sessions = setup.sessions.clone();
                let typed = SchoolCredentials {
                    username: "n".repeat(200),
                    ..saved_credentials()
                };
                tokio::spawn(async move {
                    assert!(sessions.connect(PROFILE, typed).await.is_err());
                    ("error", None)
                })
            }
            _ => setup.connect(OTHER),
        };
        setup.vault.read().await;
        let read = setup.sign_in(How::Background);
        idle().await;
        let newer = match then {
            Then::Overtaken => Some(setup.connect(OTHER)),
            _ => None,
        };
        idle().await;
        assert_eq!(setup.identity().sign_ins_started(), 0);
        assert_eq!(setup.state(), SchoolSessionState::SigningIn);

        let mut school = setup.school(true);
        setup.vault.hold(false);
        let (told, sent) = match then {
            Then::SignsIn => (("signed in", None), OTHER),
            Then::Overtaken => (("stopped", None), OTHER),
            Then::Fails => (("error", None), "password"),
        };
        assert_eq!(school.reached().await, sent);
        school.says(LoginEnd::SignedIn(extic("new")));
        assert_eq!(connect.await.unwrap(), told);
        if let Some(newer) = newer {
            assert_eq!(newer.await.unwrap(), ("signed in", None));
        }
        assert_eq!(read.await.unwrap(), Ok(1));
        assert_eq!(setup.identity().sign_ins_started(), 1);
        assert_eq!(setup.state(), SchoolSessionState::Normal);
    }
}

// A new one-time password setup being confirmed holds sign-ins back like a
// Connect's read: a Connect with the seed before it is overtaken, and a read
// goes on once the confirmation ended, here with nothing to confirm.
#[tokio::test]
async fn an_otp_confirmation_overtakes_a_connect_and_holds_reads_back() {
    let setup = Setup::saved();
    let mut first = setup.school(true);
    let connect = setup.connect(OTHER);
    first.reached().await;
    setup.vault.hold(true);
    let sessions = setup.sessions.clone();
    let generation = sessions.account_generation(PROFILE);
    let confirm = async move { sessions.confirm_otp(generation, "none".into()).await };
    let confirm = tokio::spawn(confirm);
    setup.vault.read().await;
    assert_eq!(setup.state(), SchoolSessionState::SigningIn);
    setup.vault.hold(false);
    assert!(confirm.await.unwrap().is_err());
    assert_eq!(connect.await.unwrap(), ("stopped", None));
    let mut second = setup.school(true);
    let read = setup.sign_in(How::Background);
    assert_eq!(second.reached().await, "password");
    second.says(LoginEnd::SignedIn(extic("new")));
    assert_eq!(read.await.unwrap(), Ok(1));
    assert!(setup.identity().configured());
}

// Signing out stops whatever runs, waits for it, and leaves nothing of it:
// a Connect still reading the vault, or a sign-in with its password out or
// not. After Core shut down no sign-in starts, and none is said to run.
#[tokio::test]
async fn a_sign_out_ends_every_activity() {
    for submitted in [None, Some(false), Some(true)] {
        let setup = Setup::saved();
        setup.vault.hold(submitted.is_none());
        let mut school = setup.school(submitted == Some(true));
        let connect = setup.connect(OTHER);
        match submitted {
            None => setup.vault.read().await,
            Some(_) => assert_eq!(school.reached().await, OTHER),
        }
        let sessions = setup.sessions.clone();
        let leaving = tokio::spawn(async move { sessions.sign_out(PROFILE).await });
        if submitted.is_none() {
            // It waits for the read. With nothing to wait for, the account
            // may be open again before anybody looks.
            let account = setup.sessions.0.account(PROFILE);
            until(|| account.owner.permit().is_none()).await;
            idle().await;
            assert!(!leaving.is_finished());
            setup.vault.hold(false);
        }
        assert_eq!(leaving.await.unwrap(), Ok(true));
        let told = match submitted {
            Some(true) => heard("unavailable", Kind::Unanswered),
            _ => ("stopped", None),
        };
        assert_eq!(connect.await.unwrap(), told);
        assert!(setup.identity().current().is_none());
        assert_eq!(setup.limits(), (None, 0));
        assert_eq!(setup.saved_password(), None);
        assert_eq!(setup.state(), SchoolSessionState::NotConfigured);
    }

    let setup = Setup::saved();
    setup.sessions.shutdown().await;
    for who in [Who::Background, Who::Connect] {
        assert_eq!(who.signs_in(&setup).await, Some(("stopped", None)));
        assert_eq!(setup.state(), SchoolSessionState::Normal);
    }
    assert_eq!(setup.sessions.0.verify(PROFILE).await, Checked::Expired);
}

/// Extic's own address for the LMS's, with nothing on the page: the school
/// sent the visitor to its sign-in. Each answer waits for the test.
#[derive(Default)]
struct SignInPage {
    asked: AtomicBool,
    answer: Notify,
}

impl Transport for SignInPage {
    fn send(&self, request: NetRequest) -> BoxFuture<'_, Result<Response, NetError>> {
        Box::pin(async move {
            let mut headers = reqwest::header::HeaderMap::new();
            let status = if request.host == Host::ScienceAccount.name() {
                200
            } else {
                self.asked.store(true, Ordering::SeqCst);
                self.answer.notified().await;
                let extic = reqwest::header::HeaderValue::from_static(EXTIC_SESSION);
                headers.insert(reqwest::header::LOCATION, extic);
                302
            };
            Ok(Response {
                status,
                url: request.url,
                headers,
                body: Vec::new().into(),
            })
        })
    }
    fn report_maintenance(&self, _host: Host) {}
    fn paused_until(&self, _host: Host) -> Option<i64> {
        None
    }
}

// One verification runs at a time and decides about the identity it set out
// with only: sent to the sign-in page that one is gone, while a sign-in that
// made a newer one meanwhile has the last word. A fresh one is not asked
// about again, and a read that saw the older one takes it as it is.
#[tokio::test]
async fn a_verification_decides_about_its_own_identity_only() {
    for newer in [false, true] {
        let school = Arc::new(SignInPage::default());
        let auth = Arc::new(SchoolAuthService::new(MemoryVault::default()));
        auth.promote(PROFILE, &saved_credentials()).unwrap();
        let setup = Setup {
            sessions: SchoolSessions::with_transport(school.clone(), auth),
            vault: HeldVault::default(),
        };
        setup.sessions.assume_configured(PROFILE);
        setup.identity().restore(extic("old"), false).unwrap();
        let checks = [0, 1].map(|_| {
            let sessions = setup.sessions.clone();
            tokio::spawn(async move { sessions.0.verify(PROFILE).await })
        });
        until(|| school.asked.load(Ordering::SeqCst)).await;
        idle().await;
        if newer {
            let mut login = setup.school(true);
            let read = setup.sign_in(How::Background);
            login.reached().await;
            login.says(LoginEnd::SignedIn(extic("new")));
            assert_eq!(read.await.unwrap(), Ok(2));
        }
        // One answer, so one request: a second one would never end.
        school.answer.notify_one();
        let verdict = if newer {
            Checked::Verified(2)
        } else {
            Checked::Expired
        };
        for check in checks {
            assert_eq!(check.await.unwrap(), verdict);
        }
        assert_eq!(setup.sessions.0.verify(PROFILE).await, verdict);
        assert_eq!(setup.identity().usable().is_some(), newer);
        if newer {
            let sessions = &setup.sessions.0;
            let used = sessions.sign_in(PROFILE, 1, How::Background).await;
            assert_eq!(used, Ok(2));
            assert_eq!(setup.identity().sign_ins_started(), 1);
        }
    }

    // No network: no verdict, and the identity stays as it was.
    let setup = Setup::saved();
    setup.identity().restore(extic("old"), false).unwrap();
    let checked = setup.sessions.0.verify(PROFILE).await;
    assert_eq!(checked, Checked::Unconfirmed);
    assert!(setup.identity().usable().is_some() && setup.identity().fresh().is_none());
}

// A Retry whose vault read is refused says so: the caller gets a snapshot
// with the reason, not the one from before the Retry.
#[tokio::test]
async fn a_retry_the_vault_refuses_says_why() {
    let profile = SchoolAuthProfile::Science;
    let vault = HeldVault::default();
    let auth = Arc::new(SchoolAuthService::new(vault.clone()));
    auth.promote(profile, &saved_credentials()).unwrap();
    let sessions = SchoolSessions::new(None, auth);
    sessions.assume_configured(profile);
    let before = sessions.snapshot();

    vault.0.denied.store(true, Ordering::SeqCst);
    let after = sessions.retry(profile).await;
    assert!(after.revision > before.revision);
    let session = after.profile(profile);
    assert_eq!(session.state, SchoolSessionState::Unavailable);
    assert_eq!(
        session.problem.as_ref().map(|problem| problem.kind),
        Some(Kind::CredentialStore)
    );
    assert!(session.presentation.time.is_some());
    assert_eq!(session.presentation.recovery, [SignInRecovery::Retry]);
    assert_eq!(sessions.0.account(profile).identity.sign_ins_started(), 1);
    assert!(sessions.0.account(profile).identity.configured());
}
