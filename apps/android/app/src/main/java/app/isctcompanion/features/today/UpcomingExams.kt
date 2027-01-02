package app.isctcompanion.features.today

import app.isctcompanion.design.InlineDisclosure
import app.isctcompanion.design.t
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamView
import app.isctcompanion.design.Card
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.ExamConflictLabel
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme

/** Exams in the next two weeks, as Core lists them; a row opens its course. */
@Composable
internal fun UpcomingExams(exams: List<ExamView>) {
    if (exams.isEmpty()) return
    SectionLabel(t("common.exam"))
    ExamCard(exams.take(FOLDED_EXAMS))
    if (exams.size > FOLDED_EXAMS) {
        InlineDisclosure(t("common.countMore", "count" to exams.size - FOLDED_EXAMS)) {
            ExamCard(exams.drop(FOLDED_EXAMS))
        }
    }
}

/** Today shows the first three exams and folds the rest, on every platform
 * (desktop TodayPage, iOS TodayScreen). */
private const val FOLDED_EXAMS = 3

@Composable
private fun ExamCard(exams: List<ExamView>) {
    val navigator = LocalNavigator.current
    Card {
        exams.forEachIndexed { index, exam ->
            if (index > 0) RowDivider()
            val id = exam.courseId
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
                modifier = Modifier
                    .fillMaxWidth()
                    .then(if (id != null) Modifier.clickable { navigator.openCourse(id) } else Modifier)
                    .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
            ) {
                CourseSquare(exam.color)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                    Text(exam.title.ifEmpty { exam.code }, color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(examDetail(exam), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    exam.conflict?.let { ExamConflictLabel(it) }
                }
                if (id != null) RowChevron()
            }
        }
    }
}

/** `10月26日（月） · 3–4限 · W531`, or the time when no period is given; a
 * quiz says 小テスト first. */
private fun examDetail(exam: ExamView): String {
    val time = Format.periods(exam.periods) ?: exam.startTime?.let { start -> listOfNotNull(start, exam.endTime).joinToString("–") }
    return listOfNotNull(if (exam.kind == "quiz") t("common.quiz") else null, Format.dayTitle(exam.date), time, exam.roomLabel).filter { it.isNotEmpty() }.joinToString(" · ")
}
