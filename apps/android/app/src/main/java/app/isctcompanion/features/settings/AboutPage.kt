package app.isctcompanion.features.settings

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Feedback
import androidx.compose.material.icons.rounded.Gavel
import androidx.compose.material.icons.rounded.Inventory2
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Lightbulb
import androidx.compose.material.icons.rounded.PrivacyTip
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.Preference
import app.isctcompanion.core.ProjectLink
import app.isctcompanion.core.exportApplicationLogs
import app.isctcompanion.core.feedbackFormUrl
import app.isctcompanion.core.projectLinkUrl
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.Guide
import app.isctcompanion.design.Localizer
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The About page's secondary pages, as the desktop opens them over its page. */
internal enum class AboutSubPage(val titleKey: String) {
    Sources("about.sources.title"),
    Privacy("about.privacy.title"),
    Licenses("about.license"),
    Details("about.details.title"),
}

/** このアプリについて, as the system Settings' About: the app's name, version
 * and what it is, updates, where the data comes from, privacy, licenses and
 * the ways out; the technical details sit last, behind a row of their own.
 * The same content as the desktop's About page and iOS's. */
@Composable
internal fun AboutPage(open: (SettingsPage) -> Unit) {
    val context = LocalContext.current
    Page {
        Column(
            Modifier.fillMaxWidth().padding(vertical = Theme.space8),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Theme.space3),
        ) {
            Text("IsctCompanion", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
            Text(
                t("about.versionBuild", "version" to appVersion(context), "build" to "${appBuild(context)}"),
                style = MaterialTheme.typography.bodyMedium,
                color = Theme.colors.muted,
            )
            Text(t("about.tagline"), color = Theme.colors.ink, textAlign = TextAlign.Center)
            Text(t("about.unofficial"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, textAlign = TextAlign.Center)
        }
        Card {
            UpdateRows()
            RowDivider(inset = ICON_ROW_INSET)
            ActionRow(t("settings.main.showWelcomeAndTipsAgain"), Icons.Rounded.Lightbulb) { Guide.reset() }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            NavRow(t(AboutSubPage.Sources.titleKey), null, Icons.Rounded.Inventory2, Theme.colors.ok) {
                open(SettingsPage.About(AboutSubPage.Sources))
            }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t(AboutSubPage.Privacy.titleKey), null, Icons.Rounded.PrivacyTip) { open(SettingsPage.About(AboutSubPage.Privacy)) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t(AboutSubPage.Licenses.titleKey), null, Icons.Rounded.Gavel, Theme.colors.muted) {
                open(SettingsPage.About(AboutSubPage.Licenses))
            }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            ActionRow(t("about.website"), Icons.Rounded.Language) { openUrl(context, projectLinkUrl(ProjectLink.WEBSITE)) }
            RowDivider(inset = ICON_ROW_INSET)
            ActionRow(t("about.source"), Icons.Rounded.Code) { openUrl(context, projectLinkUrl(ProjectLink.SOURCE)) }
            RowDivider(inset = ICON_ROW_INSET)
            ActionRow(t("about.feedback"), Icons.Rounded.Feedback) {
                openUrl(context, feedbackFormUrl(appVersion(context), device(), Localizer.language))
            }
            RowDivider(inset = ICON_ROW_INSET)
            ActionRow(t("about.sponsor"), Icons.Rounded.Favorite) { openUrl(context, projectLinkUrl(ProjectLink.SPONSOR)) }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            NavRow(t(AboutSubPage.Details.titleKey), null, Icons.Rounded.Build, Theme.colors.muted) {
                open(SettingsPage.About(AboutSubPage.Details))
            }
        }
    }
}

/** One of the About page's secondary pages. */
@Composable
internal fun AboutSubPageContent(page: AboutSubPage) {
    val context = LocalContext.current
    Page {
        when (page) {
            AboutSubPage.Sources -> {
                Paragraphs("about.sources.school", "about.sources.isctData")
                Footer(t("dataNotice.muchOfThisDataIs"))
                Card(Modifier.padding(top = Theme.space4)) { LinkRow(t("about.sources.open"), ProjectLink.DATA) }
            }
            AboutSubPage.Privacy -> {
                Paragraphs("about.privacy.device", "about.privacy.credentials", "about.privacy.backup", "about.privacy.noServer")
                Card(Modifier.padding(top = Theme.space4)) { LinkRow(t("settings.main.privacyPolicy"), ProjectLink.PRIVACY) }
            }
            AboutSubPage.Licenses -> {
                Paragraphs("about.licenses.app")
                Card(Modifier.padding(top = Theme.space4)) {
                    LinkRow(t("about.licenses.text"), ProjectLink.LICENSE)
                    RowDivider(inset = Theme.rowX)
                    LinkRow(t("about.licenses.terms"), ProjectLink.NOTICE)
                }
            }
            AboutSubPage.Details -> {
                val notices = LocalModel.current.notices
                val summary = "IsctCompanion ${appVersion(context)} (${appBuild(context)}) · ${device()}"
                Card {
                    Fact(t("settings.about.version"), appVersion(context))
                    RowDivider(inset = Theme.rowX)
                    Fact(t("about.details.build"), "${appBuild(context)}")
                    RowDivider(inset = Theme.rowX)
                    Fact(t("about.details.system"), device())
                    RowDivider(inset = Theme.rowX)
                    ActionRow(t("settings.schoolAccounts.copy")) {
                        // Android shows its own confirmation for every clipboard write.
                        runCatching {
                            context.getSystemService(ClipboardManager::class.java)
                                .setPrimaryClip(ClipData.newPlainText(t("about.details.title"), summary))
                        }.onFailure { notices.show(t("settings.otp.copyFailed")) }
                    }
                }
                Footer(t("about.details.hint"))
                Spacer(Modifier.height(Theme.space4))
                Card { LogsRow() }
            }
        }
    }
}

/** Paragraphs of explanation in one card. */
@Composable
private fun Paragraphs(vararg keys: String) {
    Card {
        Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
            for (key in keys) Text(t(key), color = Theme.colors.ink)
        }
    }
}

/** A row that opens one of the project's pages; Core keeps the addresses. */
@Composable
private fun LinkRow(title: String, link: ProjectLink) {
    val context = LocalContext.current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth().clickable { openUrl(context, projectLinkUrl(link)) }
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Text(title, color = Theme.colors.accent, modifier = Modifier.weight(1f))
        Icon(Icons.AutoMirrored.Rounded.OpenInNew, null, tint = Theme.colors.muted)
    }
}

/** A label and its value, selectable as the system About's rows are not. */
@Composable
private fun Fact(label: String, value: String) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
    ) {
        Text(label, color = Theme.colors.ink, modifier = Modifier.weight(1f))
        Text(value, color = Theme.colors.muted, textAlign = TextAlign.End)
    }
}

private fun openUrl(context: Context, url: String) {
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
}

internal fun appVersion(context: Context): String =
    runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()

private fun appBuild(context: Context): Long =
    runCatching { context.packageManager.getPackageInfo(context.packageName, 0).longVersionCode }.getOrDefault(0L)

/** The system this build runs on, as the log and the feedback form name it. */
private fun device() = "Android ${Build.VERSION.RELEASE} · ${Build.MANUFACTURER} ${Build.MODEL}"

private fun logText(context: Context): String =
    exportApplicationLogs("IsctCompanion ${appVersion(context)} · ${device()}")

/** Core formats and redacts the log; the shell names its build, and the
 * system document picker and clipboard deliver it. */
@Composable
private fun LogsRow() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val notices = LocalModel.current.notices
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val stream = context.contentResolver.openOutputStream(uri) ?: throw IOException("No output stream")
                    stream.use { it.write(logText(context).toByteArray()) }
                }
            }.onFailure { notices.show(t("settings.main.exportFailedReason", "reason" to AppModel.describe(it))) }
        }
    }
    // One row for both log actions, as a menu (iOS's Application logs row).
    var menu by remember { mutableStateOf(false) }
    Box {
        ActionRow(t("settings.main.applicationLogs"), Icons.Rounded.Description) { menu = true }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DropdownMenuItem(
                text = { Text(t("settings.main.saveToFile")) },
                leadingIcon = { Icon(Icons.Rounded.Download, null) },
                onClick = {
                    menu = false
                    save.launch("IsctCompanion-logs-${Format.civil(Format.today())}.txt")
                },
            )
            DropdownMenuItem(
                text = { Text(t("settings.schoolAccounts.copy")) },
                leadingIcon = { Icon(Icons.Rounded.ContentCopy, null) },
                onClick = {
                    menu = false
                    // Android shows its own confirmation for every clipboard write.
                    runCatching {
                        context.getSystemService(ClipboardManager::class.java)
                            .setPrimaryClip(ClipData.newPlainText(t("settings.main.applicationLogs"), logText(context)))
                    }.onFailure { notices.show(t("settings.otp.copyFailed")) }
                },
            )
        }
    }
}

/** The update check: what it found, or a check now, and whether this device
 * checks on its own (Core reads `appUpdateChecks`; absent is on). */
@Composable
private fun UpdateRows() {
    val model = LocalModel.current
    val updater = model.updater
    val scope = rememberCoroutineScope()
    val release = updater.available
    val title = when {
        release != null -> t("appUpdate.prompt.available", "version" to release.version)
        updater.checkFailed -> t("settings.about.updateCheckFailed")
        updater.upToDate -> t("appUpdate.upToDate")
        else -> t("settings.about.checkForUpdates")
    }
    ActionRow(title, Icons.Rounded.SystemUpdate, enabled = !updater.checking && !updater.downloading) {
        if (release != null) updater.install() else scope.launch { model.checkForUpdate() }
    }
    RowDivider(inset = ICON_ROW_INSET)
    SwitchRow(t("appUpdate.checkAutomatically"), model.preferences?.appUpdateChecks ?: true) { on ->
        scope.launch { model.setPreference(Preference.AppUpdateChecks(on)) }
    }
}
