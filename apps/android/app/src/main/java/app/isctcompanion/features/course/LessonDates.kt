package app.isctcompanion.features.course

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.LessonContent
import app.isctcompanion.core.LessonSource
import app.isctcompanion.core.WorkspaceIntent
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

/** A rail label as the shells word it: a bare number in the UI language,
 * another series (演習 3) as Core labels it. */
internal fun lessonName(label: String): String =
    if (label.isNotEmpty() && label.all(Char::isDigit)) t("lms.lessonNumber", "number" to label) else label

/** A class's day as the lists and messages name it: `2026/10/05 (Mon)`. */
private fun classDay(lesson: ClassLesson): String = Format.dayTitle(lesson.date)

private fun sourceText(source: LessonSource?): String = when (source) {
    LessonSource.MARKED -> t("lessonDates.sourceMarked")
    LessonSource.PLAN -> t("lessonDates.sourcePlan")
    LessonSource.COUNTED -> t("lessonDates.sourceCounted")
    null -> ""
}

/** The lesson changes Core offers for one course, each confirmed with Undo,
 * which puts back the marks Core read before it (`CourseContent.marks`). */
internal class LessonEdits(
    private val model: AppModel,
    private val courseId: String,
    private val content: CourseContent,
) {
    private val undo = WorkspaceIntent.SetLessonMarks(courseId, content.marks)

    /** `lesson` is the lesson of the class at `occurrence`. */
    suspend fun set(occurrence: String, lesson: LessonContent): Boolean {
        val sectionId = lesson.sectionId ?: return false
        val name = lessonName(lesson.label)
        val at = Format.date(occurrence)
        val day = content.classes.firstOrNull { it.occurrence == occurrence }?.let(::classDay).orEmpty()
        // The shortcut's class says whether it is today's or the next one.
        val text = when {
            occurrence != content.classAt || at == null -> t("lessonDates.classSetTo", "date" to day, "lesson" to name)
            Format.tokyo(at).toLocalDate() == Format.today() ->
                t("app.todaysTimeClassIsRecorded", "time" to Format.time(at), "lesson" to name)
            else -> t("app.yourNextClassDateIs", "date" to "$day ${Format.time(at)}", "lesson" to name)
        }
        return model.editLessons(WorkspaceIntent.RecordLesson(courseId, occurrence, sectionId), text, undo)
    }

    suspend fun reset(lesson: ClassLesson): Boolean = model.editLessons(
        WorkspaceIntent.RemoveLessonMark(courseId, lesson.occurrence),
        t("lessonDates.markRemoved", "date" to classDay(lesson)),
        undo,
    )

    suspend fun clear(): Boolean = model.editLessons(
        WorkspaceIntent.SetLessonMarks(courseId, emptyList()),
        t("lessonDates.marksCleared"),
        undo,
    )
}

@Composable
private fun ClassWhen(lesson: ClassLesson, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text(
            classDay(lesson), style = MaterialTheme.typography.bodyLarge.tabular(),
            fontWeight = if (lesson.held) FontWeight.Normal else FontWeight.Medium,
            color = if (lesson.held) Theme.colors.muted else Theme.colors.ink,
        )
        Text(
            "${lesson.startTime}–${lesson.endTime}", style = MaterialTheme.typography.bodySmall.tabular(),
            color = Theme.colors.muted,
        )
    }
}

/** The course's classes over its quarters with the lesson each is, every one
 * editable: Core matches them from the calendar and the course's schedule,
 * and a lesson set here carries on to the classes after it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LessonDatesSheet(
    content: CourseContent,
    lessons: List<LessonContent>,
    edit: (suspend (LessonEdits) -> Unit) -> Unit,
    onDismiss: () -> Unit,
) {
    val rail = lessons.filter { it.number != null && it.sectionId != null }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Theme.colors.bg) {
        Column(Modifier.padding(horizontal = Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space3)) {
            Text(t("lessonDates.title"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Text(t("lessonDates.intro"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        if (content.classes.isEmpty()) {
            EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty"))
            return@ModalBottomSheet
        }
        LazyColumn(Modifier.fillMaxWidth().padding(top = Theme.space5)) {
            items(content.classes, key = { it.occurrence }) { lesson ->
                var picking by remember { mutableStateOf(false) }
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = Theme.space8, vertical = Theme.space3),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Theme.space4),
                ) {
                    ClassWhen(lesson, Modifier.weight(1f))
                    Column(horizontalAlignment = Alignment.End) {
                        Box {
                            TextButton(onClick = { picking = true }) {
                                Text(lesson.label?.let(::lessonName) ?: t("lessonDates.noLesson"))
                                Icon(Icons.Rounded.ArrowDropDown, null)
                            }
                            DropdownMenu(expanded = picking, onDismissRequest = { picking = false }) {
                                for (option in rail) {
                                    DropdownMenuItem(
                                        text = { Text(lessonName(option.label)) },
                                        onClick = {
                                            picking = false
                                            edit { it.set(lesson.occurrence, option) }
                                        },
                                    )
                                }
                            }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(sourceText(lesson.source), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                            if (lesson.source == LessonSource.MARKED) {
                                TextButton(onClick = { edit { it.reset(lesson) } }) { Text(t("lessonDates.reset")) }
                            }
                        }
                    }
                }
                RowDivider()
            }
            if (content.marks.isNotEmpty()) {
                item {
                    TextButton(
                        onClick = { edit { it.clear() } },
                        modifier = Modifier.padding(horizontal = Theme.space6, vertical = Theme.space5),
                    ) { Text(t("lessonDates.resetAll")) }
                }
            }
        }
    }
}

/** Which class a lesson was: the course's class dates only, so a day without
 * its class cannot be chosen. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ClassDatePickerSheet(
    lesson: LessonContent,
    classes: List<ClassLesson>,
    pick: (ClassLesson) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Theme.colors.bg) {
        Text(
            t("lessonDates.pickClass", "lesson" to lessonName(lesson.label)),
            style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = Theme.space8),
        )
        if (classes.isEmpty()) {
            EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty"))
            return@ModalBottomSheet
        }
        LazyColumn(Modifier.fillMaxWidth().padding(top = Theme.space5)) {
            items(classes, key = { it.occurrence }) { item ->
                Row(
                    Modifier.fillMaxWidth().clickable { pick(item) }
                        .padding(horizontal = Theme.space8, vertical = Theme.space5),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ClassWhen(item, Modifier.weight(1f))
                    Text(
                        item.label?.let(::lessonName).orEmpty(),
                        style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                    )
                }
                RowDivider()
            }
        }
    }
}
