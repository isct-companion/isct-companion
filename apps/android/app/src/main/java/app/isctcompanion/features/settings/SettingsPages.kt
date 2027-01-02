package app.isctcompanion.features.settings

import app.isctcompanion.SettingsPage
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.TabPage
import androidx.compose.material.icons.rounded.Notifications
import app.isctcompanion.design.t
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.WebRouter

/** One page below 設定's root. */
@Composable
internal fun SettingsPageScreen(page: SettingsPage) {
    val navigator = LocalNavigator.current
    val back: () -> Unit = { navigator.back() }
    when (page) {
        is SettingsPage.Account -> SettingsFrame(accountName(page.profile), back) { AccountPage(page.profile, back) }
        SettingsPage.Notifications -> SettingsFrame(t("common.notifications"), back) {
            NotificationsPage { navigator.open(SettingsPage.AssignmentLeads) }
        }
        SettingsPage.AssignmentLeads ->
            SettingsFrame(t("settings.notification.assignmentReminderTimes"), back) { AssignmentLeadsPage() }
        SettingsPage.StudyProfile -> SettingsFrame(t("settings.main.studyProfile"), back) { StudyProfilePage() }
        SettingsPage.DataUpdates -> SettingsFrame(t("settings.main.dataUpdates"), back) { DataUpdatesPage() }
        SettingsPage.Backup -> SettingsFrame(t("settings.main.backup"), back) {
            BackupPage { navigator.open(SettingsPage.CloudBackups) }
        }
        SettingsPage.CloudBackups -> SettingsFrame(t("settings.backup.cloudBackups"), back) { CloudBackupsPage() }
        SettingsPage.Language -> SettingsFrame(t("common.language"), back) { LanguagePage() }
        SettingsPage.Web -> SettingsFrame(t("common.web"), back) { WebSettingsPage { navigator.open(SettingsPage.SiteStyles) } }
        SettingsPage.Widgets -> SettingsFrame(t("widget.title"), back) { WidgetsPage() }
        SettingsPage.ResetChoices -> SettingsFrame(t("settings.reset.group"), back) { ResetChoicesPage { navigator.open(it) } }
        SettingsPage.SiteStyles -> SettingsFrame(t("settings.siteStyles.title"), back) {
            SiteStylesPage { navigator.open(SettingsPage.SiteStyle(it)) }
        }
        is SettingsPage.SiteStyle -> SettingsFrame(WebRouter.name(page.site), back) { SiteStylePage(page.site) }
        SettingsPage.About -> SettingsFrame(t("settings.main.about"), back) { AboutPage { navigator.open(it) } }
        is SettingsPage.AboutDetail -> SettingsFrame(t(page.page.titleKey), back) { AboutSubPageContent(page.page) }
        is SettingsPage.Reset -> {
            // A running reset holds the page, as on iOS: leaving would look
            // like it stopped while Core carries on.
            var busy by remember { mutableStateOf(false) }
            BackHandler(busy) {}
            DisposableEffect(Unit) { onDispose { navigator.resetBusy = false } }
            val title = if (page.kind == ResetKind.Everything) "settings.reset.full.title" else "settings.reset.caches.title"
            SettingsFrame(t(title), back = if (busy) null else back) {
                ResetPage(page.kind, onBusy = { busy = it; navigator.resetBusy = it }, done = back)
            }
        }
    }
}

/** A settings page in the same title bar as every other tab ([TabPage]);
 * the content stays above the keyboard. */
@Composable
internal fun SettingsFrame(title: String, back: (() -> Unit)?, content: @Composable () -> Unit) {
    TabPage(title, navigationIcon = { if (back != null) BackButton(back) }) {
        Box(Modifier.fillMaxSize().imePadding()) { content() }
    }
}
