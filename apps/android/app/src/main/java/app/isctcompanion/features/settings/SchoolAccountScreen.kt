package app.isctcompanion.features.settings

import app.isctcompanion.AppTab
import app.isctcompanion.SettingsPage
import app.isctcompanion.design.signInText
import app.isctcompanion.design.signInReasonText
import app.isctcompanion.design.errorText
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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.CredentialAvailability
import app.isctcompanion.core.CredentialBackupState
import app.isctcompanion.core.CredentialSummary
import app.isctcompanion.core.SavedSecret
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SchoolConnectOutcome
import app.isctcompanion.core.SignInPresentation
import app.isctcompanion.core.SignInRecovery
import app.isctcompanion.core.SchoolCredentials
import app.isctcompanion.core.SchoolProfileSession
import app.isctcompanion.core.SchoolSessionState
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.design.NoticeFlow
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.SavedSecretAccess
import app.isctcompanion.design.SavedSecretButtons
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberSavedSecret
import app.isctcompanion.design.rememberSecretReveal
import kotlinx.coroutines.launch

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
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(if (connected) color else Theme.colors.line))
        Column(Modifier.weight(1f)) {
            Text(name, color = Theme.colors.ink)
            Text(label, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
            session?.maintenance?.let {
                Text(maintenanceText(profile, it), style = MaterialTheme.typography.bodySmall, color = Theme.colors.warn)
            }
        }
        Icon(Icons.Rounded.ChevronRight, null, tint = Theme.colors.muted)
    }
}

/** Where the account's session stands when it needs a word: why the school
 * turned the details down, why it wants its own page, or when Core tries
 * again, each with Retry; and the site's maintenance. */
@Composable
private fun SessionStatus(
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

/** Sign in, change or forget a school account. The password goes straight to
 * Core, which signs in with it and stores it in the Keystore vault only when
 * the school accepted it. */
@Composable
internal fun AccountPage(profile: SchoolAuthProfile, done: () -> Unit) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    val summary = if (profile == SchoolAuthProfile.SCIENCE) model.accounts.saved(SchoolAuthProfile.SCIENCE) else model.accounts.saved(SchoolAuthProfile.TOKYO_TECH)
    var username by remember { mutableStateOf(summary?.username.orEmpty()) }
    var password by remember { mutableStateOf("") }
    var otpSecret by remember { mutableStateOf("") }
    var matrix by remember { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var retrying by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var outcome by remember { mutableStateOf<SchoolConnectOutcome?>(null) }
    // Bumped when a Connect saved the entries, which clears the OTP and
    // Matrix sections' own state along with the fields.
    var entries by remember { mutableIntStateOf(0) }
    val savedPassword = rememberSavedSecret(
        if (profile == SchoolAuthProfile.SCIENCE) SavedSecret.SCIENCE_PASSWORD else SavedSecret.TOKYO_TECH_PASSWORD,
    )
    val savedMatrix = rememberSavedSecret(SavedSecret.MATRIX)
    val busy = saving || retrying || removing
    val saved = summary?.saved == true
    // Signed in, Connect only has something to do once an entry changed.
    val changed = password.isNotEmpty() || otpSecret.isNotEmpty() || matrix.isNotEmpty() ||
        username != summary?.username.orEmpty()
    val session = if (profile == SchoolAuthProfile.SCIENCE) model.accounts.session(SchoolAuthProfile.SCIENCE) else model.accounts.session(SchoolAuthProfile.TOKYO_TECH)
    val finishingSignOut = session?.presentation?.recovery?.contains(SignInRecovery.FINISH_SIGN_OUT) == true
    // The update prompt and other automatic messages never cover the form
    // while the person signs in.
    NoticeFlow()
    Page {
        if (session != null && finishingSignOut) {
            Footer(signInText(session.presentation), Theme.colors.danger)
        } else if (session != null) {
            SessionStatus(profile, session, retrying, enabled = !busy) {
                scope.launch {
                    retrying = true
                    error = null
                    try {
                        model.accounts.retry(profile)
                    } catch (failure: Exception) {
                        error = errorText(failure)
                    }
                    retrying = false
                }
            }
        }
        // Before the fields, so nobody types what sync would have brought.
        if (summary != null && !saved) SyncPrompt(saved = false) { navigator.open(SettingsPage.Backup) }
        OutlinedTextField(
            username, { username = it }, label = { Text(t("settings.schoolAccounts.id")) }, singleLine = true,
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii,
            ),
            // Compose fields join system Autofill only when they say what they hold.
            modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Username },
        )
        LoginPassword(
            password, { password = it },
            if (saved) t("settings.main.passwordEnterOnlyToChange") else t("settings.main.password"),
            savedPassword.takeIf { saved },
        )
        Footer(t("settings.main.thePasswordIsEncryptedIn"))
        key(entries) {
            if (profile == SchoolAuthProfile.SCIENCE) {
                SectionLabel(t("settings.main.oneTimePassword"))
                OtpImportField(
                    saved = summary?.hasOtp == true,
                    verifiedAccount = summary?.saved == true,
                    canShowCode = session?.signOutPending != true,
                    setup = otpSecret,
                    openSetup = {
                        model.web.openOtpSetup(username)
                        navigator.openTab(AppTab.Web)
                    },
                ) { otpSecret = it }
            } else {
                SectionLabel(t("settings.main.matrixCard"))
                MatrixImportSection(savedMatrix.takeIf { summary?.hasMatrix == true }) { matrix = it }
            }
        }
        outcome?.let { ConnectOutcome(profile, it) }
        error?.let { Footer(it, Theme.colors.danger) }
        Button(
            onClick = {
                scope.launch {
                    saving = true
                    error = null
                    outcome = null
                    try {
                        outcome = model.accounts.connect(profile, SchoolCredentials(username, password, otpSecret, matrix))
                        // Only Connected saved the entries; after any other
                        // outcome they stay, so the person can fix them and
                        // press Connect again.
                        if (outcome is SchoolConnectOutcome.Connected) {
                            password = ""
                            otpSecret = ""
                            matrix = ""
                            entries++
                            // Signed in: back to Settings, where the account shows connected.
                            done()
                        }
                    } catch (failure: Exception) {
                        error = errorText(failure)
                    }
                    saving = false
                }
            },
            enabled = !busy && session?.signOutPending != true && username.isNotEmpty() &&
                (password.isNotEmpty() || (saved && changed)),
            modifier = Modifier.fillMaxWidth().padding(top = Theme.space4),
        ) {
            if (saving) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) else Text(t("settings.main.saveAndConnect"))
        }
        if (saved) SyncPrompt(saved = true) { navigator.open(SettingsPage.Backup) }
        if (saved || finishingSignOut) {
            // Core stops the account's reads and clears the web sign-in
            // before this returns, which can take a moment.
            fun remove() {
                scope.launch {
                    removing = true
                    error = null
                    try {
                        model.accounts.forget(profile)
                        done()
                    } catch (failure: Exception) {
                        error = errorText(failure)
                    }
                    removing = false
                }
            }
            TextButton(
                onClick = {
                    // Finishing an unfinished sign-out asks nothing: the person already chose it.
                    if (finishingSignOut) remove()
                    else model.notices.confirm(
                        t("settings.schoolAccounts.forgetSavedTitleCredentialsOn", "title" to accountName(profile)),
                        t("settings.schoolAccounts.forget"),
                        destructive = true,
                    ) { remove() }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (removing) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp, color = Theme.colors.danger)
                } else {
                    Text(t(if (finishingSignOut) "settings.schoolAccounts.finishSignOut" else "settings.main.removeSignInDetailsFrom"), color = Theme.colors.danger)
                }
            }
        }
    }
}

/** Where saved logins travel between devices: to someone about to type them,
 * that another device may have them already; once they are saved here, that
 * they can follow to the next one, until that is set up. */
@Composable
private fun SyncPrompt(saved: Boolean, open: () -> Unit) {
    val model = LocalModel.current
    var unsynced by remember { mutableStateOf(false) }
    // Without Drive there is no state to read, and no way to the next device either.
    LaunchedEffect(Unit) { unsynced = model.backup.credentialBackupState() != CredentialBackupState.ON }
    if (saved && !unsynced) return
    Card(Modifier.padding(top = Theme.space4)) {
        if (saved) NavRow(t("syncPrompt.useElsewhere"), t("syncPrompt.noRetyping"), onClick = open)
        else NavRow(t("syncPrompt.used"), t("syncPrompt.bringOver"), onClick = open)
    }
}

/** What a Connect ended with, under the form. */
@Composable
private fun ConnectOutcome(profile: SchoolAuthProfile, outcome: SchoolConnectOutcome) {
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

/** The login password. While a saved one exists, the empty field stands for
 * it: the eye and the copy button then reach that one, and the first edit
 * replaces it. */
@Composable
private fun LoginPassword(typed: String, onChange: (String) -> Unit, label: String, saved: SavedSecretAccess?) {
    val reveal = rememberSecretReveal()
    val standing = saved?.takeIf { typed.isEmpty() }
    val shown = standing?.value
    OutlinedTextField(
        shown ?: typed,
        {
            // Editing a password on screen keeps it there; a new one starts hidden.
            if (standing != null) reveal.shown = shown != null
            saved?.hide()
            onChange(it)
        },
        label = { Text(label) }, singleLine = true,
        visualTransformation = if (shown != null) VisualTransformation.None else reveal.transformation,
        trailingIcon = {
            if (standing == null) reveal.Toggle() else Row {
                SavedSecretButtons(standing)
            }
        },
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Password,
        ),
        // Only the login password is offered to password managers; the TOTP
        // secret and the Matrix are pasted keys and stay out of Autofill.
        modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Password },
    )
}
