package app.isctcompanion

import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.Viewer
import app.isctcompanion.features.settings.AboutSubPage
import app.isctcompanion.features.settings.ResetKind
import kotlinx.serialization.Serializable

/* Every place the app can show, with what it needs to open. An enum here
 * keeps its class name in the release build (`proguard-rules.pro`): the
 * navigation library finds it by name. */

@Serializable data object TodayRoute
@Serializable data object TimetableRoute
@Serializable data object LecturesRoute
@Serializable data object WebRoute
@Serializable data object PastExamsRoute
@Serializable data object SettingsRoute

/** [zoom] is the `courseZoomSource` the course grows out of. */
@Serializable data class CourseRoute(val id: String, val zoom: String? = null)
/** A downloaded course file in the app's own viewer for it. */
@Serializable data class CourseFileRoute(val path: String, val title: String, val viewer: Viewer)
/** A downloaded ZIP's files, listed as a folder. */
@Serializable data class CourseArchiveRoute(val courseId: String, val source: String, val title: String)

@Serializable data class AssignmentRoute(val id: String)
@Serializable data object AssignmentListRoute
@Serializable data object RecordRoute

/** A school page pushed from context (course → LMS, assignment → submission). */
@Serializable data class SchoolPageRoute(
    val site: SchoolSite,
    val target: String?,
    val title: String,
    val uploadId: String? = null,
)

/** Past exams pushed onto another tab. */
@Serializable data object PastExamListRoute
/** The subject of a course: Core finds it and the class. */
@Serializable data class CourseExamsRoute(val courseId: String)
/** A subject by its code, scoped to one class when given. */
@Serializable data class ExamSubjectRoute(val code: String, val classId: Int? = null)
@Serializable data class ExamDocumentRoute(val id: String)
/** One request of the board; [mine] names which board it was listed on. */
@Serializable data class ExamRequestRoute(val id: String, val mine: Boolean)

@Serializable data object PrintGuideRoute
/** The campus map, on a room string or on none to browse. */
@Serializable data class MapRoute(val room: String? = null)

/** 設定's pages below its root. Each is a destination of the tab's graph, so
 * system back and predictive back leave it as they leave any page, and a tab
 * switch keeps it. */
internal sealed interface SettingsPage {
    @Serializable data class Account(val profile: SchoolAuthProfile) : SettingsPage
    @Serializable data object Notifications : SettingsPage
    @Serializable data object AssignmentLeads : SettingsPage
    @Serializable data object StudyProfile : SettingsPage
    @Serializable data object DataUpdates : SettingsPage
    @Serializable data object Backup : SettingsPage
    @Serializable data object CloudBackups : SettingsPage
    @Serializable data object Language : SettingsPage
    @Serializable data object Web : SettingsPage
    @Serializable data object SiteStyles : SettingsPage
    /** One school site of [SiteStyles]. */
    @Serializable data class SiteStyle(val site: SchoolSite) : SettingsPage
    /** このアプリについて. */
    @Serializable data object About : SettingsPage
    @Serializable data class AboutDetail(val page: AboutSubPage) : SettingsPage
    @Serializable data object Widgets : SettingsPage
    @Serializable data object ResetChoices : SettingsPage
    @Serializable data class Reset(val kind: ResetKind) : SettingsPage
}
