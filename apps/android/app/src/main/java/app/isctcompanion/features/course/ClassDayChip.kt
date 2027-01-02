package app.isctcompanion.features.course

import app.isctcompanion.design.classDay
import app.isctcompanion.design.lessonTitle
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.ClassStatus
import app.isctcompanion.core.SessionMark
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.timetable.ExamTag
import app.isctcompanion.features.timetable.stripes

/** A class day's types, worded as the timetable's menu words its marks. */
internal val dayTypes = listOf(
    SessionMark.CLASS to "common.markAsClass",
    SessionMark.EXAM to "common.markAsExam",
    SessionMark.QUIZ to "common.markAsQuiz",
    SessionMark.CANCELLED to "common.markAsCancelled",
)

/** What a class day's tag says, when it does not simply take place. */
private fun statusText(lesson: ClassLesson): String = when (lesson.status) {
    ClassStatus.ADDED -> t("lessonDates.added")
    ClassStatus.QUIZ -> t("lessonDates.quiz")
    ClassStatus.EXAM -> t("lessonDates.exam")
    ClassStatus.CANCELLED -> t("lessonDates.cancelled")
    ClassStatus.CLOSED -> lesson.closed ?: t("lessonDates.closed")
    ClassStatus.CLASS -> ""
}

/** One class day: the day over its lesson, in the timetable's terms
 * (`TimetableBlock`): an exam takes the deeper fill and a solid tag, a quiz
 * an outlined tag, a cancelled or closed day is grey, striped and struck
 * through. An added day takes the accent and a remove button; an unsaved
 * change takes the ink border, a picked day the accent.
 * Touch and hold opens the timetable's type menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ClassDayChip(
    day: ClassLesson,
    edited: Boolean,
    picked: Boolean,
    tap: () -> Unit,
    setType: (SessionMark) -> Unit,
    remove: () -> Unit,
) {
    // An exam meets, only not as a lesson (Core's `meets`).
    val off = !day.meets
    val exam = day.status == ClassStatus.EXAM
    val quiz = day.status == ClassStatus.QUIZ
    val decoration = if (off) TextDecoration.LineThrough else null
    val added = day.status == ClassStatus.ADDED
    var menu by remember { mutableStateOf(false) }
    Box {
        Surface(
            shape = RoundedCornerShape(Theme.radiusChip),
            color = when {
                added || picked -> Theme.colors.accentSoft
                off -> courseMix(Theme.colors.muted, 0.10f, Theme.colors.surface)
                exam -> courseMix(Theme.colors.accent, Theme.tintExam, Theme.colors.surface)
                else -> Theme.colors.surface
            },
            border = BorderStroke(
                Dp.Hairline,
                when {
                    picked -> Theme.colors.accent
                    edited -> Theme.colors.ink
                    added -> Theme.colors.accent
                    else -> Theme.colors.line
                },
            ),
        ) {
            Row(
                Modifier.then(if (off && !picked) Modifier.stripes(Theme.colors.line) else Modifier)
                    .combinedClickable(onClick = tap, onLongClick = { menu = true })
                    .padding(horizontal = Theme.space4, vertical = Theme.space2),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Text(
                        classDay(day), style = MaterialTheme.typography.labelSmall.tabular(),
                        color = Theme.colors.muted, textDecoration = decoration,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(Theme.space2), verticalAlignment = Alignment.CenterVertically) {
                        if (exam || quiz) ExamTag(quiz = quiz, tint = Theme.colors.accent)
                        val text = if (exam) null else day.lessonTitle ?: if (quiz) null else statusText(day)
                        if (text != null) {
                            Text(
                                text,
                                style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
                                color = if (off) Theme.colors.muted else Theme.colors.ink, textDecoration = decoration,
                            )
                        }
                    }
                }
                if (added) {
                    Icon(
                        Icons.Rounded.Close, t("lessonDates.removeDate", "date" to classDay(day)),
                        Modifier.padding(start = Theme.space2).size(Theme.space7).clickable(onClick = remove),
                        tint = Theme.colors.accent,
                    )
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            for ((mark, label) in dayTypes) {
                DropdownMenuItem(
                    text = { Text(t(label)) },
                    leadingIcon = { if (day.mark == mark) Icon(Icons.Rounded.Check, null) },
                    onClick = { menu = false; setType(mark) },
                )
            }
        }
    }
}
