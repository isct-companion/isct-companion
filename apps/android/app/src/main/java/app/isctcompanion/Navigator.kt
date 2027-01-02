package app.isctcompanion

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.SchoolAuthProfile

val LocalModel = staticCompositionLocalOf<AppModel> { error("No AppModel") }
val LocalNavigator = staticCompositionLocalOf<Navigator> { error("No navigator") }

/** Opens pages over the current tab, and switches tabs. */
class Navigator internal constructor(private val controller: NavHostController) {
    /** A day the timetable brings into view once it is open. */
    var timetableDate by mutableStateOf<String?>(null)

    /** A running reset holds navigation until it finishes. */
    internal var resetBusy by mutableStateOf(false)

    /** Pushes a page onto the current tab's stack. */
    fun open(route: Any) = controller.navigate(route)

    /** A course; with [zoom], it grows out of the block or card that carries
     * the same `courseZoomSource`. */
    fun openCourse(id: String, zoom: String? = null) = open(CourseRoute(id, zoom))

    /** Past exams, at a course's subject when given. */
    fun openPastExams(courseId: String? = null) =
        controller.navigate(if (courseId == null) PastExamListRoute else CourseExamsRoute(courseId)) { launchSingleTop = true }

    /** Switches to the 設定 tab, as tapping it would, or onto an account page. */
    fun openSettings(account: SchoolAuthProfile? = null) {
        openTab(AppTab.Settings)
        if (account != null) controller.navigate(SettingsPage.Account(account)) { launchSingleTop = true }
    }

    /** Switches tabs, keeping each tab's stack. */
    internal fun openTab(tab: AppTab) = controller.navigate(tab.graph) {
        popUpTo(controller.graph.findStartDestination().id) { saveState = true }
        launchSingleTop = true
        restoreState = true
    }

    /** Back to the tab's first page. */
    internal fun returnToStart(tab: AppTab) = controller.popBackStack(tab.start, inclusive = false)

    fun back() = controller.popBackStack()
}
