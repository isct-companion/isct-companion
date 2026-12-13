use super::*;
use crate::label_time::TimeForm;

/// Each school verdict leads to the action it needs, and every key the
/// presentation names is copy each catalog has: shells show it as is.
#[test]
fn sign_in_presentation_leads_to_the_action_each_school_verdict_needs() {
    use SchoolSessionState::*;
    use SchoolSignInProblemKind::*;
    use SignInRecovery::*;

    let catalogs = [
        [
            include_str!("../../../../resources/locales/en.json"),
            include_str!("../../../../resources/locales/en.common.json"),
        ],
        [
            include_str!("../../../../resources/locales/ja.json"),
            include_str!("../../../../resources/locales/ja.common.json"),
        ],
        [
            include_str!("../../../../resources/locales/zh.json"),
            include_str!("../../../../resources/locales/zh.common.json"),
        ],
    ]
    .map(|groups| groups.map(|json| serde_json::from_str::<serde_json::Value>(json).unwrap()));
    // A key that takes a moment comes as its `.in` and `.at` variants.
    let in_catalogs = |presentation: &SignInPresentation| {
        let keys = [
            (Some(&presentation.state_key), presentation.state_time),
            (presentation.reason_key.as_ref(), presentation.reason_time),
        ];
        for (key, form) in keys {
            let Some(key) = key else { continue };
            let variants = match form {
                TimeForm::Moment => vec![format!("{key}.in"), format!("{key}.at")],
                TimeForm::None | TimeForm::Seconds => vec![key.clone()],
            };
            for key in variants {
                for catalog in &catalogs {
                    assert!(catalog.iter().any(|group| group[&key].is_string()), "{key}");
                }
            }
        }
    };
    let soon = Some(crate::clock::now() + chrono::Duration::minutes(4));

    for (state, reason, actions) in [
        (NeedsWeb, EmailOtp, vec![SetUpOtpOnPortal]),
        (Refused, OtpNeeded, vec![Retry]),
        (Refused, InvalidOtp, vec![Retry]),
        (NeedsWeb, PasswordChange, vec![OpenSchoolPage, Retry]),
        (NeedsWeb, UnknownPage, vec![OpenSchoolPage, Retry]),
        (Unavailable, Unanswered, vec![Retry]),
        (Unavailable, Anomaly, vec![Retry]),
        (Unavailable, CredentialStore, vec![Retry]),
        // A cooldown no action lifts shows Retry, waiting (d/wkdrtx).
        (Unavailable, RateLimited, vec![Retry]),
        (Unavailable, TooManyAttempts, vec![Retry]),
    ] {
        let presentation = SignInPresentation::for_profile(
            state,
            Some(reason),
            soon.filter(|_| state == Unavailable),
            false,
            false,
        );
        assert_eq!(
            presentation.retry_waits,
            matches!(reason, RateLimited | TooManyAttempts),
            "{reason:?}"
        );
        assert!(presentation.reason_key.is_some(), "{reason:?}");
        in_catalogs(&presentation);
        assert_eq!(presentation.recovery, actions, "{reason:?}");
    }
    for state in [NotConfigured, SigningIn] {
        in_catalogs(&SignInPresentation::for_profile(
            state, None, None, false, false,
        ));
    }
    // A sign-in waiting for the next code after a 401 says why (d/11e7qb).
    let waiting = SignInPresentation::for_profile(SigningIn, None, soon, false, true);
    in_catalogs(&waiting);
    assert_eq!(waiting.reason_key.as_deref(), Some(super::OTP_WAITING));
    assert_eq!(waiting.reason_time, TimeForm::Seconds);
    assert_eq!(waiting.time.map(|time| time.at), soon);
    let pending = SignInPresentation::for_profile(Normal, None, None, true, false);
    in_catalogs(&pending);
    assert!(pending.reason_key.is_none());

    let SchoolConnectOutcome::Unreachable { presentation } =
        SchoolConnectOutcome::unreachable(Some(Network))
    else {
        panic!("expected an unreachable connect outcome");
    };
    assert!(presentation.reason_key.is_some());
    in_catalogs(&presentation);
    assert!(presentation.recovery.is_empty());
}
