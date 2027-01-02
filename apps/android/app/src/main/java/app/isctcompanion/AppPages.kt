package app.isctcompanion

import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.navigation
import androidx.navigation.toRoute
import app.isctcompanion.design.LocalDestinationScope
import app.isctcompanion.design.LocalSharedTransition
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseZoomDestination
import app.isctcompanion.features.assignments.AssignmentListScreen
import app.isctcompanion.features.assignments.RecordScreen
import app.isctcompanion.features.course.AssignmentScreen
import app.isctcompanion.features.course.CourseArchiveScreen
import app.isctcompanion.features.course.CourseDetailScreen
import app.isctcompanion.features.course.CourseFileScreen
import app.isctcompanion.features.handin.InboxSheet
import app.isctcompanion.features.lectures.LecturesScreen
import app.isctcompanion.features.map.CampusMapScreen
import app.isctcompanion.features.pastexams.ExamDocumentScreen
import app.isctcompanion.features.pastexams.ExamRequestScreen
import app.isctcompanion.features.pastexams.ExamSubjectEntry
import app.isctcompanion.features.pastexams.ExamSubjectScreen
import app.isctcompanion.features.pastexams.PastExamsScreen
import app.isctcompanion.features.print.PrintGuideScreen
import app.isctcompanion.features.settings.SettingsPageScreen
import app.isctcompanion.features.settings.SettingsScreen
import app.isctcompanion.features.timetable.TimetableScreen
import app.isctcompanion.features.today.TodayScreen
import app.isctcompanion.features.web.WebPageScreen
import app.isctcompanion.features.web.WebTabScreen

/** What each route shows. */
@Composable
internal fun AppPages(controller: NavHostController, modifier: Modifier = Modifier) {
    // Shared bounds let a course grow out of what was tapped (`design/Motion.kt`).
    SharedTransitionLayout {
        CompositionLocalProvider(LocalSharedTransition provides this) {
            Box(Modifier.fillMaxSize()) {
                NavHost(controller, startDestination = AppTab.Today.graph, modifier = modifier) {
                    tabs()
                    courses()
                    pastExams()
                    page<PrintGuideRoute> { PrintGuideScreen() }
                    page<MapRoute> { CampusMapScreen(it.room) }
                    page<SchoolPageRoute> { WebPageScreen(it) }
                }
                InboxSheet()
            }
        }
    }
}

private fun NavGraphBuilder.tabs() {
    navigation<TodayTab>(TodayRoute) { page<TodayRoute> { TodayScreen() } }
    navigation<TimetableTab>(TimetableRoute) { page<TimetableRoute> { TimetableScreen() } }
    navigation<LecturesTab>(LecturesRoute) { page<LecturesRoute> { LecturesScreen() } }
    navigation<WebTab>(WebRoute) { page<WebRoute> { WebTabScreen() } }
    navigation<PastExamsTab>(PastExamsRoute) { page<PastExamsRoute> { PastExamsScreen() } }
    navigation<SettingsTab>(SettingsRoute) {
        page<SettingsRoute> { SettingsScreen() }
        // In the tab's graph, so the tab stays selected on them.
        page<SettingsPage.Account> { SettingsPageScreen(it) }
        page<SettingsPage.Notifications> { SettingsPageScreen(it) }
        page<SettingsPage.AssignmentLeads> { SettingsPageScreen(it) }
        page<SettingsPage.StudyProfile> { SettingsPageScreen(it) }
        page<SettingsPage.DataUpdates> { SettingsPageScreen(it) }
        page<SettingsPage.Backup> { SettingsPageScreen(it) }
        page<SettingsPage.CloudBackups> { SettingsPageScreen(it) }
        page<SettingsPage.Language> { SettingsPageScreen(it) }
        page<SettingsPage.Web> { SettingsPageScreen(it) }
        page<SettingsPage.Widgets> { SettingsPageScreen(it) }
        page<SettingsPage.ResetChoices> { SettingsPageScreen(it) }
        page<SettingsPage.SiteStyles> { SettingsPageScreen(it) }
        page<SettingsPage.SiteStyle> { SettingsPageScreen(it) }
        page<SettingsPage.About> { SettingsPageScreen(it) }
        page<SettingsPage.AboutDetail> { SettingsPageScreen(it) }
        page<SettingsPage.Reset> { SettingsPageScreen(it) }
    }
}

private fun NavGraphBuilder.courses() {
    page<CourseRoute> { route ->
        Box(Modifier.fillMaxSize().courseZoomDestination(route.zoom).background(Theme.colors.bg)) {
            CourseDetailScreen(route.id)
        }
    }
    page<CourseFileRoute> { CourseFileScreen(it.path, it.title, it.viewer) }
    page<CourseArchiveRoute> { CourseArchiveScreen(it.courseId, it.source, it.title) }
    page<AssignmentRoute> { AssignmentScreen(it.id) }
    page<AssignmentListRoute> { AssignmentListScreen() }
    page<RecordRoute> { RecordScreen() }
}

private fun NavGraphBuilder.pastExams() {
    page<PastExamListRoute> {
        val navigator = LocalNavigator.current
        PastExamsScreen(onBack = { navigator.back() })
    }
    page<CourseExamsRoute> { ExamSubjectScreen(ExamSubjectEntry.Course(it.courseId)) }
    page<ExamSubjectRoute> { ExamSubjectScreen(ExamSubjectEntry.Code(it.code, it.classId?.toUInt())) }
    page<ExamDocumentRoute> { ExamDocumentScreen(it.id) }
    page<ExamRequestRoute> { ExamRequestScreen(it.id, it.mine) }
}

/** A destination of route [T], whose animation scope reaches
 * `courseZoomSource` and `courseZoomDestination` inside it. */
private inline fun <reified T : Any> NavGraphBuilder.page(noinline content: @Composable (T) -> Unit) {
    composable<T> { entry ->
        CompositionLocalProvider(LocalDestinationScope provides this) { content(entry.toRoute<T>()) }
    }
}
