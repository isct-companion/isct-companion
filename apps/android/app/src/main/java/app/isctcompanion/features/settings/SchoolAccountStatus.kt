package app.isctcompanion.features.settings

import app.isctcompanion.design.RowChevron
import app.isctcompanion.AppTab
import app.isctcompanion.design.signInText
import app.isctcompanion.design.signInReasonText
import app.isctcompanion.design.retryWaitText
import app.isctcompanion.design.signInStateText
import app.isctcompanion.design.maintenanceText
import app.isctcompanion.design.t
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.CredentialAvailability
import app.isctcompanion.core.CredentialSummary
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SchoolConnectOutcome
import app.isctcompanion.core.SignInPresentation
import app.isctcompanion.core.SignInRecovery
import app.isctcompanion.core.SchoolProfileSession
import app.isctcompanion.core.SchoolSessionState
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme

internal fun accountName(profile: SchoolAuthProfile) =
    if (profile == SchoolAuthProfile.SCIENCE) "Science Tokyo" else t("settings.main.tokyoTechFormer")

/** The colour of an account's state: green while connected, red when the
 * school turned the details down, amber while it waits on the school page or
 * the network. */
@Composable
private fun stateColor(state: SchoolSessionState): Color = when (state) {
    SchoolSessionState.NORMAL -> Theme.colors.ok
    SchoolSessionState.REFUSED -> Theme.colors.danger
    SchoolSessionState.NEEDS_WEB, SchoolSessionState.UNAVAILABLE -> Theme.colors.warn
    SchoolSessionState.NOT_CONFIGURED, SchoolSessionState.SIGNING_IN -> Theme.colors.muted
}

@Composable
internal fun AccountRow(
    profile: SchoolAuthProfile,
    name: String,
    credential: CredentialSummary?,
    session: SchoolProfileSession?,
    lastRun: String?,
    onClick: () -> Unit,
) {
    val connected = credential?.availability == CredentialAvailability.AVAILABLE ||
        credential?.availability == CredentialAvailability.SAVED_LOCKED
    val (label, color) = when {
        session?.presentation?.recovery?.contains(SignInRecovery.FINISH_SIGN_OUT) == true -> signInText(session.presentation) to Theme.colors.danger
        !connected -> t("common.notConnected") to Theme.colors.muted
        session == null -> t("settings.main.checking") to Theme.colors.muted
        session.state == SchoolSessionState.NORMAL -> (
            lastRun?.let { t("settings.main.connectedUpdatedTime", "time" to Format.due(it)) } ?: signInText(session.presentation)
            ) to Theme.colors.ok
        else -> signInText(session.presentation) to stateColor(session.state)
    }
    // A problem is a sentence and gets its own line.
    val calm = color == Theme.colors.ok || color == Theme.colors.muted
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        // As wide as the icons below, so every row's words start together.
        Box(Modifier.size(22.dp), Alignment.Center) {
            Box(Modifier.size(8.dp).clip(CircleShape).background(if (connected) color else Theme.colors.line))
        }
        Column(if (calm) Modifier else Modifier.weight(1f)) {
            Text(name, color = Theme.colors.ink)
            if (!calm) Text(label, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
            session?.maintenance?.let {
                Text(maintenanceText(profile, it), style = MaterialTheme.typography.bodySmall, color = Theme.colors.warn)
            }
        }
        if (calm) RowValue(label)
        RowChevron()
    }
}

/** Where the account's session stands when it needs a word: why the school
 * turned the details down, why it wants its own page, or when Core tries
 * again, each with Retry; and the site's maintenance. */
@Composable
internal fun SessionStatus(
    profile: SchoolAuthProfile,
    session: SchoolProfileSession,
    retrying: Boolean,
    enabled: Boolean,
    retry: () -> Unit,
) {
    val state = session.state
    val presentation = session.presentation
    val maintenance = session.maintenance
    if (presentation.recovery.isEmpty() && maintenance == null) return
    Card {
        Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
            if (presentation.recovery.isNotEmpty()) {
                Text(signInText(session.presentation), color = stateColor(state))
                SchoolPageRecovery(profile, presentation, Modifier.fillMaxWidth())
                if (SignInRecovery.RETRY in presentation.recovery) {
                    val wait = retryWaitText(presentation)
                    OutlinedButton(onClick = retry, enabled = enabled && wait == null, modifier = Modifier.fillMaxWidth()) {
                        if (retrying) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) else Text(wait ?: t("common.retry"))
                    }
                }
                if (state == SchoolSessionState.REFUSED) {
                    Text(t("schoolSession.retry.otherDevice"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                }
            }
            maintenance?.let {
                Text(maintenanceText(profile, it), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.warn)
            }
        }
    }
}

/** What a Connect ended with, under the form. */
@Composable
internal fun ConnectOutcome(profile: SchoolAuthProfile, outcome: SchoolConnectOutcome) {
    val (presentation, color) = when (outcome) {
        is SchoolConnectOutcome.Connected -> outcome.presentation to Theme.colors.ok
        is SchoolConnectOutcome.Refused -> outcome.presentation to Theme.colors.danger
        is SchoolConnectOutcome.NeedsWeb -> outcome.presentation to Theme.colors.warn
        is SchoolConnectOutcome.Unreachable -> outcome.presentation to Theme.colors.warn
        is SchoolConnectOutcome.NotSaved -> outcome.presentation to Theme.colors.danger
        is SchoolConnectOutcome.Stopped -> outcome.presentation to Theme.colors.muted
    }
    val text = if (outcome is SchoolConnectOutcome.Refused || outcome is SchoolConnectOutcome.NeedsWeb) {
        val reason = signInReasonText(presentation) ?: signInStateText(presentation)
        "$reason\n${t("schoolSession.connect.notSaved")}"
    } else signInText(presentation)
    Footer(text, color)
    SchoolPageRecovery(profile, presentation, Modifier.fillMaxWidth())
}

/** The school page Core's recovery names for an account, on the Web tab: the
 * portal's start page as it is, where the person signs in and sets up school
 * OTP by hand; the account's portal; or the LMS. The account page and 今日's
 * banner show the same buttons. */
@Composable
internal fun SchoolPageRecovery(profile: SchoolAuthProfile, presentation: SignInPresentation, modifier: Modifier = Modifier) {
    val web = LocalModel.current.web
    val navigator = LocalNavigator.current
    val show: (SchoolSite) -> Unit = { site ->
        web.showTab(site)
        navigator.openTab(AppTab.Web)
    }
    if (SignInRecovery.SET_UP_OTP_ON_PORTAL in presentation.recovery) {
        OutlinedButton(onClick = {
            web.openUnsigned(SchoolSite.SCIENCE_PORTAL)
            navigator.openTab(AppTab.Web)
        }, modifier = modifier) {
            Text(t("schoolSession.openPortal"))
        }
    }
    if (SignInRecovery.OPEN_SCHOOL_PAGE in presentation.recovery) {
        OutlinedButton(onClick = {
            show(if (profile == SchoolAuthProfile.SCIENCE) SchoolSite.SCIENCE_PORTAL else SchoolSite.TOKYO_PORTAL)
        }, modifier = modifier) {
            Text(t("settings.schoolAccounts.showPage"))
        }
    }
    if (SignInRecovery.OPEN_LMS in presentation.recovery) {
        OutlinedButton(onClick = { show(SchoolSite.SCIENCE_LMS) }, modifier = modifier) {
            Text(t("settings.schoolAccounts.showPage"))
        }
    }
}
