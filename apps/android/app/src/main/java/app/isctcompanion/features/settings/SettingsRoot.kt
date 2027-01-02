package app.isctcompanion.features.settings

import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.core.NotificationScheduler
import androidx.compose.material.icons.rounded.Translate
import app.isctcompanion.core.rememberCoreRead
import app.isctcompanion.SettingsPage
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.School
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Widgets
import app.isctcompanion.design.t
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SyncSource
import app.isctcompanion.core.SyncState
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import java.time.Instant

@Composable
internal fun RootPage(open: (SettingsPage) -> Unit) {
    Page {
        AccountsCard(open)
        DataCard(open)
        LookCard(open)
        // The app itself comes last, as in the system Settings.
        Card(Modifier.padding(top = Theme.space4)) {
            NavRow(t("settings.reset.group"), icon = Icons.Rounded.RestartAlt) { open(SettingsPage.ResetChoices) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.main.about"), icon = Icons.Rounded.Info, value = appVersion(LocalContext.current)) { open(SettingsPage.About) }
        }
    }
}

@Composable
private fun AccountsCard(open: (SettingsPage) -> Unit) {
    val model = LocalModel.current
    Card {
        for ((profile, source) in listOf(SchoolAuthProfile.SCIENCE to SyncSource.LMS, SchoolAuthProfile.TOKYO_TECH to SyncSource.KYOMU)) {
            if (profile != SchoolAuthProfile.SCIENCE) RowDivider(inset = ICON_ROW_INSET)
            AccountRow(
                profile, accountName(profile), model.accounts.saved(profile), model.accounts.session(profile),
                model.sync.source(source)?.lastUpdated,
            ) { open(SettingsPage.Account(profile)) }
        }
    }
}

/** What the app knows of the person, and where it goes. */
@Composable
private fun DataCard(open: (SettingsPage) -> Unit) {
    val model = LocalModel.current
    val preferences = model.records.preferences
    val departments = rememberCoreRead { it.settings.departments() }.value
    Card(Modifier.padding(top = Theme.space4)) {
        NavRow(t("settings.main.studyProfile"), icon = Icons.Rounded.School, value = departments?.firstOrNull { it.id == preferences?.departmentId }?.name) {
            open(SettingsPage.StudyProfile)
        }
        RowDivider(inset = ICON_ROW_INSET)
        NotificationsRow { open(SettingsPage.Notifications) }
        RowDivider(inset = ICON_ROW_INSET)
        NavRow(t("settings.main.dataUpdates"), icon = Icons.Rounded.Sync, value = dataSummary(preferences)) { open(SettingsPage.DataUpdates) }
        RowDivider(inset = ICON_ROW_INSET)
        NavRow(t("settings.main.backup"), icon = Icons.Rounded.Cloud, value = backupSummary(model.backup.state)) { open(SettingsPage.Backup) }
    }
}

/** Which reminders are on, or that the system keeps them from showing. */
@Composable
private fun NotificationsRow(open: () -> Unit) {
    val context = LocalContext.current
    val choices = LocalModel.current.records.preferences?.notifications
    var allowed by remember { mutableStateOf(NotificationScheduler.allowed(context)) }
    // The answer can change in the system settings while this page is away.
    LifecycleResumeEffect(Unit) {
        allowed = NotificationScheduler.allowed(context)
        onPauseOrDispose {}
    }
    val blocked = !allowed && ReminderLeads.remindsOfAnything(choices)
    NavRow(
        t("common.notifications"), icon = Icons.Rounded.Notifications,
        value = if (blocked) t("settings.notification.notAllowed") else ReminderLeads.summary(choices),
        alert = blocked, onClick = open,
    )
}

/** How the app looks and reads. */
@Composable
private fun LookCard(open: (SettingsPage) -> Unit) {
    val model = LocalModel.current
    val preferences = model.records.preferences
    Card(Modifier.padding(top = Theme.space4)) {
        ThemeRow()
        RowDivider(inset = ICON_ROW_INSET)
        NavRow(t("common.language"), icon = Icons.Rounded.Translate, value = appLanguageName(preferences?.locale)) { open(SettingsPage.Language) }
        RowDivider(inset = ICON_ROW_INSET)
        NavRow(t("common.web"), icon = Icons.Rounded.Language, value = "${model.web.browser.textScale}%") { open(SettingsPage.Web) }
        RowDivider(inset = ICON_ROW_INSET)
        // How a room picked by name opens on the campus map; Core applies it.
        // No maps-app choice, as iOS has: Android has no Apple Maps, and Core
        // opens Google Maps.
        PickerRow(
            t("settings.main.roomsOpenIn"), preferences?.campusMapRoomView ?: "flat",
            listOf("flat" to t("settings.main.roomFlatMap"), "overview" to t("settings.main.roomBuildingOverview")),
            Icons.Rounded.Layers,
        ) { model.settings.setMapRoomView(it) }
        if (pinsWidgets(LocalContext.current)) {
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("widget.title"), icon = Icons.Rounded.Widgets) { open(SettingsPage.Widgets) }
        }
    }
}

/** The desktop's Reset group: each row opens its confirmation page. */
@Composable
internal fun ResetChoicesPage(open: (SettingsPage) -> Unit) {
    Page {
        Card {
            NavRow(t("settings.reset.caches.title"), t("settings.reset.caches.hint"), Icons.Rounded.Restore) {
                open(SettingsPage.Reset(ResetKind.SchoolCaches))
            }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.reset.full.title"), t("settings.reset.full.hint"), Icons.Rounded.RestartAlt, danger = true) {
                open(SettingsPage.Reset(ResetKind.Everything))
            }
        }
    }
}

/** Not backed up, not syncing on its own, or when the cloud copy last synced; every
 * connected provider counts, so a Drive-only phone reads the same as an
 * iCloud one. */
private fun backupSummary(cloud: SyncState?): String {
    val enabled = cloud?.providers.orEmpty().filter { it.enabled }
    if (enabled.isEmpty()) return t("settings.backup.notBackedUp")
    if (cloud?.automatic != true) return t("settings.backup.notAutomatic")
    val synced = enabled.mapNotNull { it.lastSyncedAt }.maxByOrNull { Format.date(it) ?: Instant.EPOCH }
    return synced?.let { t("settings.backup.syncedDate", "date" to Format.due(it)) } ?: enabled.joinToString(" · ") { providerName(it.provider) }
}
