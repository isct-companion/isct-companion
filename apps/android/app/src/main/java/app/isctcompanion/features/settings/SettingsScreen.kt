package app.isctcompanion.features.settings

import app.isctcompanion.core.Preference
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.TabPage
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.FormatSize
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Cloud
import androidx.compose.material.icons.rounded.Fingerprint
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.School
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.Widgets
import app.isctcompanion.design.t
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SegmentedButton
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.IntentFilter
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.currentStateAsState
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SyncState
import app.isctcompanion.core.WebRouter
import app.isctcompanion.widgets.AssignmentsWidgetReceiver
import app.isctcompanion.widgets.ClassesWidgetReceiver
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import java.time.Instant
import kotlinx.coroutines.launch

/** 設定's pages below its root. Each is a destination of the tab's graph
 * ([SETTINGS_PAGE_ROUTE], App.kt), so system back and predictive back leave
 * it as they leave any page, and a tab switch keeps it. */
internal sealed interface SettingsPage {
    data class Account(val profile: SchoolAuthProfile) : SettingsPage
    data object Notifications : SettingsPage
    data object AssignmentLeads : SettingsPage
    data object StudyProfile : SettingsPage
    data object DataUpdates : SettingsPage
    data object Backup : SettingsPage
    data object CloudBackups : SettingsPage
    data object SiteStyles : SettingsPage
    /** The anonymous identity course reviews use. */
    data object Identity : SettingsPage
    /** One school site of [SiteStyles]. */
    data class SiteStyle(val site: SchoolSite) : SettingsPage
    /** このアプリについて, or one of its pages ([AboutSubPage]). */
    data class About(val page: AboutSubPage? = null) : SettingsPage
    data class Reset(val kind: ResetKind) : SettingsPage

    /** The route argument naming the page. */
    val key: String
        get() = when (this) {
            Notifications -> "notifications"
            AssignmentLeads -> "assignment-leads"
            StudyProfile -> "study-profile"
            DataUpdates -> "data-updates"
            Backup -> "backup"
            CloudBackups -> "cloud-backups"
            SiteStyles -> "site-styles"
            Identity -> "identity"
            is SiteStyle -> "site-style:${site.name}"
            is About -> page?.let { "about:${it.name}" } ?: "about"
            is Reset -> "reset:${kind.name}"
            is Account -> "account:${profile.name}"
        }

    companion object {
        fun parse(raw: String): SettingsPage? {
            val parts = raw.split(":", limit = 2)
            return when (parts[0]) {
                "notifications" -> Notifications
                "assignment-leads" -> AssignmentLeads
                "study-profile" -> StudyProfile
                "data-updates" -> DataUpdates
                "backup" -> Backup
                "cloud-backups" -> CloudBackups
                "site-styles" -> SiteStyles
                "identity" -> Identity
                "site-style" -> runCatching { SiteStyle(SchoolSite.valueOf(parts[1])) }.getOrNull()
                "about" -> if (parts.size < 2) About() else runCatching { About(AboutSubPage.valueOf(parts[1])) }.getOrNull()
                "reset" -> runCatching { Reset(ResetKind.valueOf(parts[1])) }.getOrNull()
                "account" -> runCatching { Account(SchoolAuthProfile.valueOf(parts[1])) }.getOrNull()
                else -> null
            }
        }
    }
}

/** The destination holding every [SettingsPage], registered in 設定's graph. */
internal const val SETTINGS_PAGE_ROUTE = "settings/{page}"

internal fun settingsPageRoute(page: SettingsPage) = "settings/${Uri.encode(page.key)}"

/** 設定, the last tab: the desktop settings sections that apply on a phone —
 * school accounts, reminders, study profile, data updates, language and
 * reset. A group with more than two controls gets a page. Planning,
 * calendars, folders and developer settings stay on desktop. */
@Composable
fun SettingsScreen() {
    val navigator = LocalNavigator.current
    SettingsFrame(t("common.settings"), back = null) {
        RootPage { navigator.openSettingsPage(it) }
    }
}

/** One page below 設定's root, by its route argument. */
@Composable
internal fun SettingsPageScreen(key: String) {
    val navigator = LocalNavigator.current
    val back: () -> Unit = { navigator.back() }
    when (val page = SettingsPage.parse(key)) {
        is SettingsPage.Account -> SettingsFrame(accountName(page.profile), back) { AccountPage(page.profile, back) }
        SettingsPage.Notifications -> SettingsFrame(t("common.notifications"), back) {
            NotificationsPage { navigator.openSettingsPage(SettingsPage.AssignmentLeads) }
        }
        SettingsPage.AssignmentLeads ->
            SettingsFrame(t("settings.notification.assignmentReminderTimes"), back) { AssignmentLeadsPage() }
        SettingsPage.StudyProfile -> SettingsFrame(t("settings.main.studyProfile"), back) { StudyProfilePage() }
        SettingsPage.DataUpdates -> SettingsFrame(t("settings.main.dataUpdates"), back) { DataUpdatesPage() }
        SettingsPage.Backup -> SettingsFrame(t("settings.main.backup"), back) {
            BackupPage { navigator.openSettingsPage(SettingsPage.CloudBackups) }
        }
        SettingsPage.CloudBackups -> SettingsFrame(t("settings.backup.cloudBackups"), back) { CloudBackupsPage() }
        SettingsPage.SiteStyles -> SettingsFrame(t("settings.siteStyles.title"), back) {
            SiteStylesPage { navigator.openSettingsPage(SettingsPage.SiteStyle(it)) }
        }
        is SettingsPage.SiteStyle -> SettingsFrame(WebRouter.name(page.site), back) { SiteStylePage(page.site) }
        SettingsPage.Identity -> SettingsFrame(t("identity.title"), back) { IdentityPage() }
        is SettingsPage.About -> when (val sub = page.page) {
            null -> SettingsFrame(t("settings.main.about"), back) { AboutPage { navigator.openSettingsPage(it) } }
            else -> SettingsFrame(t(sub.titleKey), back) { AboutSubPageContent(sub) }
        }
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
        null -> LaunchedEffect(Unit) { navigator.back() }
    }
}

/** A settings page in the same title bar as every other tab ([TabPage]);
 * the content stays above the keyboard. */
@Composable
private fun SettingsFrame(title: String, back: (() -> Unit)?, content: @Composable () -> Unit) {
    TabPage(title, navigationIcon = { if (back != null) BackButton(back) }) {
        Box(Modifier.fillMaxSize().imePadding()) { content() }
    }
}

@Composable
internal fun Page(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Theme.gutter).padding(bottom = Theme.space11),
        verticalArrangement = Arrangement.spacedBy(Theme.space4),
        content = content,
    )
}

@Composable
private fun RootPage(open: (SettingsPage) -> Unit) {
    val model = LocalModel.current
    val context = LocalContext.current
    Page {
        SectionLabel(t("settings.main.schoolAccounts"))
        Card {
            val science = accountName(SchoolAuthProfile.SCIENCE)
            AccountRow(
                SchoolAuthProfile.SCIENCE, science, model.credentials?.science, model.sessions?.science,
                model.syncSource("lms")?.lastUpdated,
            ) { open(SettingsPage.Account(SchoolAuthProfile.SCIENCE)) }
            RowDivider(inset = 36.dp)
            val tokyoTech = accountName(SchoolAuthProfile.TOKYO_TECH)
            AccountRow(
                SchoolAuthProfile.TOKYO_TECH, tokyoTech, model.credentials?.tokyoTech, model.sessions?.tokyoTech,
                model.syncSource("kyomu")?.lastUpdated,
            ) { open(SettingsPage.Account(SchoolAuthProfile.TOKYO_TECH)) }
        }
        Card(Modifier.padding(top = Theme.space8)) {
            NavRow(
                t("common.notifications"), ReminderLeads.summary(model.preferences?.notifications),
                Icons.Rounded.Notifications, Theme.colors.danger,
            ) { open(SettingsPage.Notifications) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.main.studyProfile"), null, Icons.Rounded.School) { open(SettingsPage.StudyProfile) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.main.dataUpdates"), dataSummary(model.preferences), Icons.Rounded.Sync, Theme.colors.ok) {
                open(SettingsPage.DataUpdates)
            }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.main.backup"), backupSummary(model.backup.state), Icons.Rounded.Cloud) { open(SettingsPage.Backup) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("identity.title"), null, Icons.Rounded.Fingerprint, Theme.colors.muted) { open(SettingsPage.Identity) }
        }
        ThemeCard()
        LanguageCard()
        MapCard()
        WebCard()
        WidgetCard()
        Card(Modifier.padding(top = Theme.space8)) {
            NavRow(t("settings.siteStyles.title"), null, Icons.Rounded.AutoFixHigh, Theme.colors.muted) {
                open(SettingsPage.SiteStyles)
            }
        }
        // As the system Settings: one row for the app, whose page holds the
        // version, updates, tips, links and the logs; the destructive Reset
        // group comes last.
        Spacer(Modifier.height(Theme.space4))
        SectionLabel(t("settings.main.about"))
        Card {
            NavRow("IsctCompanion", appVersion(context), Icons.Rounded.Info, Theme.colors.muted) { open(SettingsPage.About()) }
        }
        ResetCard(open)
    }
}

/** The desktop's Reset group: each row opens its confirmation page. */
@Composable
private fun ResetCard(open: (SettingsPage) -> Unit) {
    Spacer(Modifier.height(Theme.space4))
    SectionLabel(t("settings.reset.group"))
    Card {
        ResetRow(t("settings.reset.caches.title"), t("settings.reset.caches.hint"), Theme.colors.ink, Icons.Rounded.Restore, Theme.colors.warn) {
            open(SettingsPage.Reset(ResetKind.SchoolCaches))
        }
        RowDivider(inset = ICON_ROW_INSET)
        ResetRow(t("settings.reset.full.title"), t("settings.reset.full.hint"), Theme.colors.danger, Icons.Rounded.RestartAlt, Theme.colors.danger) {
            open(SettingsPage.Reset(ResetKind.Everything))
        }
    }
}

@Composable
private fun ResetRow(title: String, hint: String, color: Color, icon: ImageVector, tint: Color, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        SettingsIcon(icon, tint)
        Column(Modifier.weight(1f)) {
            Text(title, color = color)
            Text(hint, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
        }
        Icon(Icons.Rounded.ChevronRight, null, tint = Theme.colors.muted)
    }
}

/** An action row; with an icon it reads as a settings row, as on iOS. */
@Composable
internal fun ActionRow(title: String, icon: ImageVector? = null, enabled: Boolean = true, detail: String? = null, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        icon?.let { SettingsIcon(it, Theme.colors.muted) }
        Text(
            title,
            color = when {
                !enabled -> Theme.colors.muted
                icon != null -> Theme.colors.ink
                else -> Theme.colors.accent
            },
            modifier = Modifier.weight(1f),
        )
        detail?.let { Text(it, color = Theme.colors.muted) }
    }
}

/** A heading inside a card, with its settings icon. */
@Composable
internal fun IconHeading(title: String, icon: ImageVector, tint: Color, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
        SettingsIcon(icon, tint)
        Text(title, color = Theme.colors.ink)
    }
}

@Composable
internal fun Footer(text: String, color: Color = Theme.colors.muted) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.padding(horizontal = Theme.space8))
}

/** Off, not syncing on its own, or when the cloud copy last synced; every
 * connected provider counts, so a Drive-only phone reads the same as an
 * iCloud one. */
private fun backupSummary(cloud: SyncState?): String {
    val enabled = cloud?.providers.orEmpty().filter { it.enabled }
    if (enabled.isEmpty()) return t("settings.main.off")
    if (cloud?.automatic != true) return t("settings.backup.notAutomatic")
    val synced = enabled.mapNotNull { it.lastSyncedAt }.maxByOrNull { Format.date(it) ?: Instant.EPOCH }
    return synced?.let { t("settings.backup.syncedDate", "date" to Format.due(it)) } ?: enabled.joinToString(" · ") { providerName(it.provider) }
}

/** The ウェブ tab's device preferences: page text size and the site it opens on. */
/** One tap puts a widget on the Home screen, where the launcher supports
 * asking (`requestPinAppWidget`); otherwise the launcher's own widget list
 * is the way, and the card stays away. */
@Composable
private fun WidgetCard() {
    val context = LocalContext.current
    val widgets = context.getSystemService(AppWidgetManager::class.java) ?: return
    if (!widgets.isRequestPinAppWidgetSupported) return
    val pinned = "${context.packageName}.WIDGET_PINNED"
    var checks by remember { mutableIntStateOf(0) }
    DisposableEffect(context) {
        val listener = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) { checks++ }
        }
        ContextCompat.registerReceiver(context, listener, IntentFilter(pinned), ContextCompat.RECEIVER_NOT_EXPORTED)
        onDispose { context.unregisterReceiver(listener) }
    }
    val resumed = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.RESUMED)
    val receivers = listOf<Class<*>>(ClassesWidgetReceiver::class.java, AssignmentsWidgetReceiver::class.java)
    val placed = remember(checks, resumed) {
        receivers.filter { widgets.getAppWidgetIds(ComponentName(context, it)).isNotEmpty() }.toSet()
    }
    fun pin(receiver: Class<*>) {
        val success = PendingIntent.getBroadcast(context, 0, Intent(pinned).setPackage(context.packageName), PendingIntent.FLAG_IMMUTABLE)
        widgets.requestPinAppWidget(ComponentName(context, receiver), null, success)
    }
    @Composable
    fun PinRow(title: String, receiver: Class<*>) {
        val on = receiver in placed
        ActionRow(title, Icons.Rounded.Widgets, enabled = !on, detail = if (on) t("widget.onHomeScreen") else null) { pin(receiver) }
    }
    Spacer(Modifier.height(Theme.space4))
    SectionLabel(t("widget.pin"))
    Card {
        PinRow(t("widget.courses"), ClassesWidgetReceiver::class.java)
        RowDivider(inset = ICON_ROW_INSET)
        PinRow(t("widget.assignments"), AssignmentsWidgetReceiver::class.java)
    }
    // Some phones (HyperOS, ColorOS, OriginOS) gate pinning behind their own
    // home-screen shortcut permission, with no API to read or ask for it, and
    // drop the request silently while it is off.
    Footer(t("widget.pinHint"))
}

/** How a room picked by name opens on the campus map: the flat floor or the
 * building overview; Core applies it. No maps-app choice, as iOS has:
 * Android has no Apple Maps, and Core opens Google Maps. */
@Composable
private fun MapCard() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    Spacer(Modifier.height(Theme.space4))
    SectionLabel(t("settings.main.map"))
    Card {
        Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
            IconHeading(t("settings.main.roomsOpenIn"), Icons.Rounded.Layers, Theme.colors.accent)
            Choices(
                listOf("flat" to t("settings.main.roomFlatMap"), "overview" to t("settings.main.roomBuildingOverview")),
                model.preferences?.campusMapRoomView ?: "flat",
            ) { view -> scope.launch { model.setPreference(Preference.CampusMapRoomView(view)) } }
        }
    }
}

@Composable
private fun WebCard() {
    val web = LocalModel.current.web
    Spacer(Modifier.height(Theme.space4))
    SectionLabel(t("common.web"))
    Card {
        Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
            IconHeading(t("web.pageZoom"), Icons.Rounded.FormatSize, Theme.colors.muted)
            Choices(SchoolBrowserHost.textScales.map { "$it" to "$it%" }, "${web.browser.textScale}") {
                web.browser.chooseTextScale(it.toInt())
            }
        }
        RowDivider(inset = ICON_ROW_INSET)
        var picking by remember { mutableStateOf(false) }
        Box {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
                modifier = Modifier.fillMaxWidth().clickable { picking = true }.padding(horizontal = Theme.rowX, vertical = Theme.rowY),
            ) {
                SettingsIcon(Icons.Rounded.Language, Theme.colors.accent)
                Text(t("settings.main.firstSite"), color = Theme.colors.ink, modifier = Modifier.weight(1f))
                Text(WebRouter.name(web.firstSite), color = Theme.colors.muted)
            }
            DropdownMenu(expanded = picking, onDismissRequest = { picking = false }) {
                for (site in WebRouter.tabSites) {
                    DropdownMenuItem(
                        text = { Text(WebRouter.name(site)) },
                        trailingIcon = { if (site == web.firstSite) Icon(Icons.Rounded.Check, null) },
                        onClick = {
                            picking = false
                            web.chooseFirstSite(site)
                        },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Choices(options: List<Pair<String, String>>, selected: String, choose: (String) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { if (value != selected) choose(value) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
            ) { Text(label) }
        }
    }
}
