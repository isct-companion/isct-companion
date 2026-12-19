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
    // Every key is in every catalog, and names a time exactly when the
    // presentation gives one.
    let in_catalogs = |presentation: &SignInPresentation| {
        let mut named = false;
        for key in std::iter::once(&presentation.state_key).chain(&presentation.reason_key) {
            for catalog in &catalogs {
                let text = catalog.iter().find_map(|group| group[key].as_str());
                let text = text.unwrap_or_else(|| panic!("{key}"));
                named |= text.contains("{{time}}");
            }
        }
        assert_eq!(named, presentation.time.is_some(), "{presentation:?}");
    };
    let soon = Some(app_infra::clock::now() + chrono::Duration::minutes(4));

    for (state, reason, actions) in [
        (NeedsWeb, EmailOtp, vec![SetUpOtpOnPortal]),
        (Refused, OtpNeeded, vec![Retry]),
        (Refused, InvalidOtp, vec![Retry]),
        (NeedsWeb, PasswordChange, vec![OpenSchoolPage, Retry]),
        (NeedsWeb, LmsPolicy, vec![OpenLms, Retry]),
        (NeedsWeb, UnknownPage, vec![OpenSchoolPage, Retry]),
        (Unavailable, Unanswered, vec![Retry]),
        (Unavailable, Anomaly, vec![Retry]),
        (Unavailable, CredentialStore, vec![Retry]),
        // A hold nobody goes through shows Retry, waiting (d/wkdrtx).
        (Unavailable, RateLimited, vec![Retry]),
        (Unavailable, TooManyAttempts, vec![Retry]),
    ] {
        let presentation = SignInPresentation::for_profile(
            state,
            Some(reason),
            soon.filter(|_| state == Unavailable),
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
        in_catalogs(&SignInPresentation::for_profile(state, None, None, false));
    }
    let pending = SignInPresentation::for_profile(Normal, None, None, true);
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
