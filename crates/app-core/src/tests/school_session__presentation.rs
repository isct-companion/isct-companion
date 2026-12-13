use super::*;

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
    let in_catalogs = |presentation: &SignInPresentation| {
        for key in std::iter::once(&presentation.state_key).chain(&presentation.reason_key) {
            for catalog in &catalogs {
                assert!(catalog.iter().any(|group| group[key].is_string()), "{key}");
            }
        }
    };

    for (state, reason, actions) in [
        (NeedsWeb, EmailOtp, vec![SetUpOtpOnPortal]),
        (Refused, OtpNeeded, vec![Retry]),
        (Refused, InvalidOtp, vec![Retry]),
        (NeedsWeb, PasswordChange, vec![OpenSchoolPage, Retry]),
        (NeedsWeb, UnknownPage, vec![OpenSchoolPage, Retry]),
        (Unavailable, Unanswered, vec![Retry]),
        (Unavailable, Anomaly, vec![Retry]),
        (Unavailable, CredentialStore, vec![Retry]),
        // A cooldown no action lifts offers no Retry (d/wkdrtx).
        (Unavailable, RateLimited, vec![]),
        (Unavailable, TooManyAttempts, vec![]),
    ] {
        let presentation = SignInPresentation::for_profile(
            state,
            Some(reason),
            state == Unavailable,
            false,
            false,
        );
        assert!(presentation.reason_key.is_some(), "{reason:?}");
        in_catalogs(&presentation);
        assert_eq!(presentation.recovery, actions, "{reason:?}");
    }
    for state in [NotConfigured, SigningIn] {
        in_catalogs(&SignInPresentation::for_profile(
            state, None, false, false, false,
        ));
    }
    // A sign-in waiting for the next code after a 401 says why (d/11e7qb).
    let waiting = SignInPresentation::for_profile(SigningIn, None, false, false, true);
    in_catalogs(&waiting);
    assert_eq!(waiting.reason_key.as_deref(), Some(super::OTP_WAITING));
    let pending = SignInPresentation::for_profile(Normal, None, false, true, false);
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
