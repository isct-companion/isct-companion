package app.isctcompanion.features.web

import androidx.compose.runtime.saveable.rememberSaveable
import app.isctcompanion.design.rememberSecretReveal
import app.isctcompanion.design.t
import app.isctcompanion.design.Format
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.SchoolAuthProfile
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.TextButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SchoolWebAccess
import app.isctcompanion.core.SchoolWebAction
import app.isctcompanion.core.SchoolWebProblem
import app.isctcompanion.design.Theme
import app.isctcompanion.design.tapClearsFocus
import app.isctcompanion.core.schoolSiteName

/** Who acts on a stopped or running sign-in, as every shell's panel shows
 * it: the app (accent), nobody until a time (warn), or the person (danger). */
private class CoverLook(
    val tone: Color,
    val soft: Color,
    val icon: ImageVector,
    val title: String,
    val busy: Boolean = false,
    val time: String? = null,
)

@Composable
private fun coverLook(access: SchoolWebAccess): CoverLook {
    val colors = Theme.colors
    return when (access) {
        is SchoolWebAccess.SigningIn ->
            CoverLook(colors.accent, colors.accentSoft, Icons.Rounded.Person, t("web.signIn.signingIn"), busy = true)
        is SchoolWebAccess.Problem -> {
            val waits = access.problem == SchoolWebProblem.UNREACHABLE
            val icon = when (access.problem) {
                SchoolWebProblem.UNREACHABLE -> Icons.Rounded.Schedule
                SchoolWebProblem.REJECTED -> Icons.Rounded.Key
                SchoolWebProblem.STORAGE -> Icons.Rounded.ErrorOutline
                SchoolWebProblem.STILL_SIGN_IN -> Icons.Rounded.Person
            }
            CoverLook(
                if (waits) colors.warn else colors.danger,
                if (waits) colors.warnSoft else colors.dangerSoft,
                icon,
                t(access.title),
                time = access.time?.let { Format.waits("schoolSession.retryWhen", it) },
            )
        }
    }
}

@Composable
internal fun accountName(account: SchoolAuthProfile): String =
    t(if (account == SchoolAuthProfile.SCIENCE) "settings.registry.scienceTokyoAccount" else "settings.registry.tokyoTechAccount")

/** What Core puts over a site's view (slotledger hhdakh): the sign-in panel in
  * the page's place, or the saved account's card at the bottom edge, above the
  * keyboard. */
@Composable
internal fun SignInCover(site: SchoolSite) {
    val web = LocalModel.current.web
    val navigator = LocalNavigator.current
    val page = web.pages[site] ?: return
    val access = page.access
    val account = page.account
    if (access != null) {
        val look = coverLook(access)
        Box(Modifier.fillMaxSize().background(Theme.colors.surface2).padding(Theme.gutter), Alignment.Center) {
            Column(
                Modifier.widthIn(max = 340.dp)
                    .clip(RoundedCornerShape(Theme.radiusPanel))
                    .background(Theme.colors.surface)
                    .border(1.dp, Theme.colors.line, RoundedCornerShape(Theme.radiusPanel))
                    .padding(Theme.space8),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                Box(Modifier.size(44.dp).clip(CircleShape).background(look.soft), Alignment.Center) {
                    if (look.busy) {
                        CircularProgressIndicator(Modifier.size(20.dp), color = look.tone, strokeWidth = 2.dp)
                    } else {
                        Icon(look.icon, null, tint = look.tone)
                    }
                }
                Text(look.title, style = MaterialTheme.typography.titleSmall, color = Theme.colors.ink, textAlign = TextAlign.Center)
                look.time?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.labelMedium,
                        color = look.tone,
                        modifier = Modifier.clip(RoundedCornerShape(Theme.radiusChip)).background(look.soft)
                            .padding(horizontal = Theme.space5, vertical = Theme.space1),
                    )
                }
                if (access is SchoolWebAccess.Problem) {
                    if (access.action == SchoolWebAction.UPDATE_PASSWORD && account != null) {
                        Button(onClick = { navigator.openSettings(account) }) { Text(t("web.signIn.updatePassword")) }
                    } else if (access.action == SchoolWebAction.RETRY) {
                        FilledTonalButton(onClick = { web.reload(site) }) { Text(t("common.retry")) }
                    }
                }
                TextButton(onClick = { web.cancelSignIn(site) }) { Text(t("web.signIn.manual")) }
            }
        }
    } else if (page.signIn && account != null) {
        // The page the card was closed on: it stays a small button there.
        var closedOn by remember(site) { mutableStateOf<String?>(null) }
        Box(Modifier.fillMaxSize().imePadding().padding(Theme.gutter), Alignment.BottomEnd) {
            if (closedOn != null && closedOn == page.url) {
                IconButton(
                    onClick = { closedOn = null },
                    modifier = Modifier.clip(CircleShape).background(Theme.colors.accentSoft),
                ) { Icon(Icons.Rounded.Person, t("web.signIn.oneTap"), tint = Theme.colors.accent) }
            } else {
                Row(
                    Modifier.fillMaxWidth()
                        .shadow(6.dp, RoundedCornerShape(Theme.radiusPanel))
                        .clip(RoundedCornerShape(Theme.radiusPanel))
                        .background(Theme.colors.surface)
                        .clickable { web.reload(site) }
                        .padding(start = Theme.space6),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Theme.space4),
                ) {
                    Icon(Icons.Rounded.Person, null, tint = Theme.colors.accent)
                    Column(Modifier.weight(1f).padding(vertical = Theme.space4)) {
                        Text(t("web.signIn.oneTap"), style = MaterialTheme.typography.titleSmall, color = Theme.colors.ink)
                        Text(
                            accountName(account),
                            style = MaterialTheme.typography.bodySmall,
                            color = Theme.colors.muted,
                        )
                    }
                    IconButton(onClick = { closedOn = page.url }) {
                        Icon(Icons.Rounded.Close, t("common.close"), tint = Theme.colors.muted)
                    }
                }
            }
        }
    }
}

/** The user name and password a server of the page on screen asks for, as
 * a browser asks (HTTP Basic, Digest, NTLM). */
@Composable
internal fun SignInDialog(host: SchoolBrowserHost) {
    val request = host.signIn ?: return
    key(request) {
        var user by rememberSaveable { mutableStateOf("") }
        var password by remember { mutableStateOf("") }
        val reveal = rememberSecretReveal()
        DisposableEffect(Unit) { onDispose { request.answer(null, null) } }
        AlertDialog(
            onDismissRequest = { request.answer(null, null) },
            modifier = Modifier.tapClearsFocus(),
            title = { Text(t("schoolWeb.signIn.title", "site" to (schoolSiteName("https://${request.host}/")?.let { t(it) } ?: request.host))) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
                    if (request.retry) Text(t("schoolWeb.signIn.retry"), color = Theme.colors.danger)
                    OutlinedTextField(
                        user, { user = it },
                        singleLine = true,
                        label = { Text(t("schoolWeb.signIn.user")) },
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        password, { password = it },
                        singleLine = true,
                        label = { Text(t("schoolWeb.signIn.password")) },
                        visualTransformation = reveal.transformation,
                        trailingIcon = { reveal.Toggle() },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { request.answer(user, password) }) { Text(t("schoolWeb.signIn.button")) }
            },
            dismissButton = {
                TextButton(onClick = { request.answer(null, null) }) { Text(t("common.cancel")) }
            },
        )
    }
}
