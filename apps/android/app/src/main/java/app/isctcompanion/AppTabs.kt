package app.isctcompanion

import android.content.Context
import android.view.WindowManager
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavHostController
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SharedInbox
import app.isctcompanion.core.WidgetRoute
import app.isctcompanion.design.AppNoticeLayer
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlin.math.min

/** The tabs around the page on screen: a bar on a phone, a side rail on a
 * tablet, and nothing beside a page that fills the screen. */
@Composable
internal fun AppTabs(widgetLink: String?, followed: () -> Unit) {
    val controller = rememberNavController()
    val navigator = remember(controller) { Navigator(controller) }
    val entry by controller.currentBackStackEntryAsState()
    val current = currentTab(controller)
    val wide = isTablet()
    val tabs = AppTab.entries.filter { wide || !it.wideOnly }
    val showsTabs = entry?.fillsScreen() != true
    val snackbar = remember { SnackbarHostState() }
    val select = rememberTabSelection(navigator, current)

    FollowWidgetLink(widgetLink, entry != null, navigator, followed)
    OpenHandedOverFiles(navigator)
    LeaveWideOnlyTab(wide, current, entry, navigator)
    CompositionLocalProvider(LocalNavigator provides navigator) {
        Scaffold(
            containerColor = Theme.colors.bg,
            snackbarHost = { SnackbarHost(snackbar) },
            bottomBar = { if (showsTabs && !wide) TabBar(tabs, current, select) },
        ) { padding ->
            Row(Modifier.fillMaxSize()) {
                if (showsTabs && wide) TabRail(tabs, current, select)
                Box(Modifier.weight(1f).fillMaxHeight()) {
                    AppPages(controller, Modifier.padding(bottom = padding.calculateBottomPadding()))
                }
            }
        }
        AppNoticeLayer(
            snackbar,
            userFlow = SharedInbox.selection != null,
            openSync = {
                navigator.openSettings()
                navigator.open(SettingsPage.Backup)
            },
        ) { navigator.openSettings(SchoolAuthProfile.SCIENCE) }
    }
}

@Composable
private fun TabBar(tabs: List<AppTab>, current: AppTab, select: (AppTab) -> Unit) {
    NavigationBar {
        for (tab in tabs) {
            NavigationBarItem(
                selected = tab == current,
                onClick = { select(tab) },
                icon = { Icon(tab.icon, null) },
                label = { Text(t(tab.label)) },
            )
        }
    }
}

/** Six entries crowd a bottom bar: a tablet's sit beside the page. */
@Composable
private fun TabRail(tabs: List<AppTab>, current: AppTab, select: (AppTab) -> Unit) {
    NavigationRail(
        containerColor = Theme.colors.bg,
        modifier = Modifier.windowInsetsPadding(WindowInsets.statusBars),
    ) {
        for (tab in tabs) {
            NavigationRailItem(
                selected = tab == current,
                onClick = { select(tab) },
                icon = { Icon(tab.icon, null) },
                label = { Text(t(tab.label)) },
            )
        }
    }
}

/** Courses and pages are pushed above a tab's graph, so the selected tab is
 * the nearest tab graph down the back stack. Deriving it (rather than
 * remembering the last tap) keeps it right after a system back. */
@Composable
private fun currentTab(controller: NavHostController): AppTab {
    val stack by controller.currentBackStack.collectAsState()
    return stack.asReversed().firstNotNullOfOrNull { entry ->
        AppTab.entries.firstOrNull { entry.destination.parent?.hasRoute(it.graph::class) == true }
    } ?: AppTab.Today
}

/** Tapping the current tab returns it to its root; for ウェブ, to the shown
 * site's start page. */
@Composable
private fun rememberTabSelection(navigator: Navigator, current: AppTab): (AppTab) -> Unit {
    val model = LocalModel.current
    return select@{ tab ->
        if (model.reset.busy) return@select
        if (tab != current) return@select navigator.openTab(tab)
        navigator.returnToStart(tab)
        if (tab == AppTab.Web) model.web.goHome(model.web.tabSite)
    }
}

/** A pushed school page fills the screen, like a browser tab; so do the
 * campus map and a past-exam document. */
private fun NavBackStackEntry.fillsScreen(): Boolean =
    destination.hasRoute<SchoolPageRoute>() || destination.hasRoute<MapRoute>() || destination.hasRoute<ExamDocumentRoute>()

/** The device's class, not this window's width: the tab set stays put in
 * split screen and only changes when a foldable folds. */
@Composable
private fun isTablet(): Boolean {
    val configuration = LocalConfiguration.current
    val context = LocalContext.current
    return remember(configuration) { context.largeScreen() }
}

/** Smallest width from which the device is a tablet, as iOS tells iPad. */
private const val WIDE_DP = 600

/** Whether this is a tablet or an unfolded foldable: the largest window the
 * display allows is at least [WIDE_DP] on its shorter side. Told by size
 * alone, never by model (AGENTS.md §3), and the same in split screen or a
 * rotated window, as iPad's idiom is. Needs the activity as context. */
internal fun Context.largeScreen(): Boolean {
    val metrics = getSystemService(WindowManager::class.java).maximumWindowMetrics
    return min(metrics.bounds.width(), metrics.bounds.height()) / metrics.density >= WIDE_DP
}

/** Folding takes 授業 away: what was open there moves to a tab that stays. */
@Composable
private fun LeaveWideOnlyTab(wide: Boolean, current: AppTab, entry: NavBackStackEntry?, navigator: Navigator) {
    LaunchedEffect(wide, current) {
        if (wide || !current.wideOnly) return@LaunchedEffect
        val destination = entry?.destination
        when {
            destination?.hasRoute<CourseExamsRoute>() == true -> {
                val courseId = entry.toRoute<CourseExamsRoute>().courseId
                navigator.openTab(AppTab.PastExams)
                navigator.openPastExams(courseId)
            }
            destination?.hasRoute<PastExamListRoute>() == true -> navigator.openTab(AppTab.PastExams)
            else -> navigator.openTab(AppTab.Today)
        }
    }
}

/** A file a school page handed over opens in the app's viewer for it, as a
 * browser opens what it downloaded (WebView shows no PDF). */
@Composable
private fun OpenHandedOverFiles(navigator: Navigator) {
    val web = LocalModel.current.web
    val viewing = web.viewing
    LaunchedEffect(viewing) {
        viewing ?: return@LaunchedEffect
        web.viewing = null
        navigator.open(CourseFileRoute(viewing.path, viewing.name, viewing.viewer))
    }
}

@Composable
private fun FollowWidgetLink(link: String?, ready: Boolean, navigator: Navigator, followed: () -> Unit) {
    val model = LocalModel.current
    LaunchedEffect(link, ready) {
        if (link == null || !ready) return@LaunchedEffect
        when (val route = model.widgetRoute(link)) {
            is WidgetRoute.Course -> {
                navigator.openTab(AppTab.Today)
                navigator.openCourse(route.courseId)
            }
            is WidgetRoute.Assignment -> {
                navigator.openTab(AppTab.Today)
                navigator.open(AssignmentRoute(route.id))
            }
            is WidgetRoute.Exam -> {
                navigator.timetableDate = route.date
                navigator.openTab(AppTab.Timetable)
            }
            WidgetRoute.Timetable, WidgetRoute.UnavailableCourse -> navigator.openTab(AppTab.Timetable)
            WidgetRoute.Assignments, WidgetRoute.UnavailableAssignment -> {
                navigator.openTab(AppTab.Today)
                navigator.open(AssignmentListRoute)
            }
            WidgetRoute.Sync -> navigator.openSettings(SchoolAuthProfile.SCIENCE)
            null -> Unit
        }
        followed()
    }
}
