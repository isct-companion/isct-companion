package app.isctcompanion.features.today

import app.isctcompanion.core.isQuiz
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamView
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.ExamConflictLabel
import app.isctcompanion.design.Format
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import java.time.Instant
import java.time.temporal.ChronoUnit

/** Exams in the next two weeks, as Core lists them, by how many days are
 * left; the ones past the edge scroll in. */
@Composable
internal fun UpcomingExams(exams: List<ExamView>, now: Instant) {
    if (exams.isEmpty()) return
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        SectionLabel(t("common.exam"))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            items(exams, key = { it.key }) { ExamTile(it, now) }
        }
    }
}

@Composable
private fun ExamTile(exam: ExamView, now: Instant) {
    val navigator = LocalNavigator.current
    val courseId = exam.courseId
    val day = Format.civilDate(exam.date)
    val days = day?.let { ChronoUnit.DAYS.between(Format.today(now), it) } ?: 0
    val time = Format.periods(exam.periods) ?: exam.startTime.orEmpty()
    Column(
        Modifier
            // Grows with the text, so a large size still fits a word or two.
            .width(132.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.6f))
            .clip(RoundedCornerShape(Theme.radiusSurface))
            .background(Theme.colors.surface)
            .then(if (courseId != null) Modifier.clickable { navigator.openCourse(courseId) } else Modifier)
            .padding(Theme.space6),
        verticalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            Text(
                if (days <= 0) t("common.today") else t("format.durationDays", "count" to days),
                style = MaterialTheme.typography.titleLarge.tabular(), fontWeight = FontWeight.Bold,
                color = if (days <= 1) Theme.colors.danger else Theme.colors.ink, maxLines = 1, modifier = Modifier.weight(1f),
            )
            CourseSquare(exam.color)
        }
        Text(
            exam.title.ifEmpty { exam.code }, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink,
            maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        Text(
            listOfNotNull(day?.let { "${it.monthValue}/${it.dayOfMonth}" }, time, t("common.quiz").takeIf { exam.isQuiz })
                .filter { it.isNotEmpty() }.joinToString(" "),
            style = MaterialTheme.typography.labelMedium.tabular(), color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        Text(
            exam.roomLabel, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold,
            color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        exam.conflict?.let { ExamConflictLabel(it) }
    }
}
