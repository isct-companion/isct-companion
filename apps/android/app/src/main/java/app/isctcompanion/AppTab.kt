package app.isctcompanion

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.LibraryBooks
import androidx.compose.material.icons.rounded.CalendarToday
import androidx.compose.material.icons.rounded.FileCopy
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.ui.graphics.vector.ImageVector
import kotlinx.serialization.Serializable

// A tab's graph: its own pages, its first page last among them to leave.
@Serializable data object TodayTab
@Serializable data object TimetableTab
@Serializable data object LecturesTab
@Serializable data object WebTab
@Serializable data object PastExamsTab
@Serializable data object SettingsTab

/** Phones have five tabs; tablets add 授業 and show all six in a side rail,
 * as the iPad and the desktop do. */
enum class AppTab(val graph: Any, val start: Any, val label: String, val icon: ImageVector, val wideOnly: Boolean = false) {
    Today(TodayTab, TodayRoute, "common.today", Icons.Rounded.CalendarToday),
    Timetable(TimetableTab, TimetableRoute, "common.timetable", Icons.Rounded.GridView),
    Lectures(LecturesTab, LecturesRoute, "common.courses", Icons.AutoMirrored.Rounded.LibraryBooks, wideOnly = true),
    Web(WebTab, WebRoute, "common.web", Icons.Rounded.Language),
    PastExams(PastExamsTab, PastExamsRoute, "examShare.title", Icons.Rounded.FileCopy),
    Settings(SettingsTab, SettingsRoute, "common.settings", Icons.Rounded.Settings),
}
