package app.isctcompanion.features.course

import app.isctcompanion.core.isQuiz
import app.isctcompanion.SchoolPageRoute
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.FileCopy
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.CourseDetail
import app.isctcompanion.core.ExamView
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.map.RoomMapButton

/** `CSC.T273 · 月 3–4限 · W5-101`, `CSC.T273 · Mon Periods 3–4 · W5-101` */
internal fun subtitle(detail: CourseDetail?): String {
    val parts = listOfNotNull(detail?.code).toMutableList()
    val meeting = detail?.meetings?.firstOrNull()
    if (meeting != null) {
        val periods = meeting.periods?.takeIf { it.isNotEmpty() }
            ?.let { Format.periods(byteArrayOf(it.first(), it.last())) }
        val day = meeting.days.firstOrNull()?.toInt() ?: 0
        parts.add("${Format.weekday(day)} ${periods ?: "${meeting.startTime}–${meeting.endTime}"}")
        meeting.roomLabel.takeIf { it.isNotEmpty() }?.let { parts.add(it) }
    }
    return parts.joinToString(" · ")
}

/** `試験 · 2026/11/27 5–6限 · W9-202`, one line per exam or quiz of this course. */
internal fun examLine(exam: ExamView): String {
    var time = Format.shownDate(exam.date)
    val periods = Format.periods(exam.periods)
    val start = exam.startTime
    val end = exam.endTime
    if (periods != null) time += " $periods" else if (start != null && end != null) time += " $start–$end"
    return (listOf(if (exam.isQuiz) t("common.quiz") else t("common.exam"), time) + listOfNotNull(exam.roomLabel.ifEmpty { null })).joinToString(" · ")
}

@Composable
internal fun Links(detail: CourseDetail?, title: String, courseId: String) {
    if (detail == null) return
    val navigator = LocalNavigator.current
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        detail.lmsUrl?.let { url ->
            LinkChip("LMS", Icons.Rounded.Language) { navigator.open(SchoolPageRoute(SchoolSite.SCIENCE_LMS, url, title)) }
        }
        detail.syllabusUrl?.let { url ->
            LinkChip(t("common.syllabus"), Icons.Rounded.Description) { navigator.open(SchoolPageRoute(SchoolSite.SYLLABUS, url, title)) }
        }
        LinkChip(t("examShare.openCourse"), Icons.Rounded.FileCopy) { navigator.openPastExams(courseId) }
    }
}

/** Where each room is. */
@Composable
internal fun RoomPlaces(detail: CourseDetail?) {
    for (room in detail?.rooms.orEmpty()) {
        room.line?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
    }
}

/** The way to the campus map, one chip per room; a chip shows only once Core
 * can place it. */
@Composable
internal fun RoomLinks(detail: CourseDetail?) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        for (room in detail?.rooms.orEmpty()) {
            RoomMapButton(room.room, Modifier.clip(CircleShape)) { LinkChip(room.label, Icons.Rounded.Map) }
        }
    }
}

/** A capsule link; without [onClick] it is the label of a button around it. */
@Composable
private fun LinkChip(title: String, icon: ImageVector, onClick: (() -> Unit)? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space2),
        modifier = Modifier
            .clip(CircleShape)
            .background(Theme.colors.accentSoft)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = Theme.space5, vertical = Theme.space3),
    ) {
        Icon(icon, null, tint = Theme.colors.accent, modifier = Modifier.size(14.dp))
        Text(
            title, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
            color = Theme.colors.accent, maxLines = 1,
        )
    }
}
