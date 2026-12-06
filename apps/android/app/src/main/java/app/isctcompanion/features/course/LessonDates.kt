package app.isctcompanion.features.course

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.ClassStatus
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
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

/** A rail label as the shells word it: a bare number in the UI language,
 * another series (演習 3) as Core labels it. */
internal fun lessonName(label: String): String =
    if (label.isNotEmpty() && label.all(Char::isDigit)) t("lms.lessonNumber", "number" to label) else label

/** A class's day as the lists and messages name it: `2026/10/05 (Mon)`. */
private fun classDay(lesson: ClassLesson): String = Format.dayTitle(lesson.date)

internal fun ClassLesson.takesPlace(): Boolean = status == ClassStatus.CLASS || status == ClassStatus.ADDED

/** What a class day's tag says, when it does not simply take place. */
private fun statusText(lesson: ClassLesson): String = when (lesson.status) {
    ClassStatus.ADDED -> t("lessonDates.added")
    ClassStatus.CANCELLED -> t("lessonDates.cancelled")
    ClassStatus.CLOSED -> lesson.closed ?: t("lessonDates.closed")
    ClassStatus.CLASS -> ""
}

/** The class-day and lesson changes Core offers for one course, each
 * confirmed with Undo (slotledger `3eb157`). */
internal class LessonEdits(
    private val model: AppModel,
    private val courseId: String,
    private val content: CourseContent,
) {
    // A lesson change is undone by the marks Core read before it.
    private val undoMarks = WorkspaceIntent.SetLessonMarks(courseId, content.marks)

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
        return model.editLessons(WorkspaceIntent.RecordLesson(courseId, occurrence, sectionId), text, undoMarks)
    }

    suspend fun reset(lesson: ClassLesson): Boolean = model.editLessons(
        WorkspaceIntent.RemoveLessonMark(courseId, lesson.occurrence),
        t("lessonDates.markRemoved", "date" to classDay(lesson)),
        undoMarks,
    )

    /** A class day that takes place is cancelled; any other is held. */
    suspend fun toggle(lesson: ClassLesson): Boolean {
        val cancel = lesson.takesPlace()
        return model.editLessons(
            WorkspaceIntent.SetClassCancelled(lesson.keys, cancel),
            t(if (cancel) "lessonDates.cancelledOn" else "lessonDates.heldOn", "date" to classDay(lesson)),
            WorkspaceIntent.SetClassCancelled(lesson.keys, !cancel),
        )
    }

    suspend fun add(date: String): Boolean = model.editLessons(
        WorkspaceIntent.AddClassDate(courseId, date),
        t("lessonDates.addedOn", "date" to Format.dayTitle(date)),
        WorkspaceIntent.RemoveClassDate(courseId, date),
    )

    suspend fun remove(date: String): Boolean = model.editLessons(
        WorkspaceIntent.RemoveClassDate(courseId, date),
        t("lessonDates.removedOn", "date" to Format.dayTitle(date)),
        WorkspaceIntent.AddClassDate(courseId, date),
    )
}

@Composable
private fun ClassWhen(lesson: ClassLesson, modifier: Modifier = Modifier) {
    val off = !lesson.takesPlace()
    Column(modifier) {
        Text(
            classDay(lesson), style = MaterialTheme.typography.bodyLarge.tabular(),
            fontWeight = if (lesson.held || off) FontWeight.Normal else FontWeight.Medium,
            color = if (lesson.held || off) Theme.colors.muted else Theme.colors.ink,
            textDecoration = if (off) TextDecoration.LineThrough else null,
        )
        Text(
            "${lesson.startTime}–${lesson.endTime}", style = MaterialTheme.typography.bodySmall.tabular(),
            color = Theme.colors.muted,
        )
    }
}

/** The course's class days over its quarters (slotledger `3eb157`): tap one
 * to cancel it or hold it again, add a day the course meets, and the lessons
 * follow the classes that take place. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LessonDatesSheet(
    content: CourseContent,
    edit: (suspend (LessonEdits) -> Unit) -> Unit,
    onDismiss: () -> Unit,
) {
    var adding by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Theme.colors.bg) {
        Column(Modifier.padding(horizontal = Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space3)) {
            Text(t("lessonDates.title"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Text(t("lessonDates.intro"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        LazyColumn(Modifier.fillMaxWidth().padding(top = Theme.space5)) {
            if (content.classes.isEmpty()) {
                item { EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty")) }
            }
            items(content.classes, key = { it.occurrence }) { lesson ->
                Row(
                    Modifier.fillMaxWidth().clickable { edit { it.toggle(lesson) } }
                        .padding(horizontal = Theme.space8, vertical = Theme.space3),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Theme.space4),
                ) {
                    ClassWhen(lesson, Modifier.weight(1f))
                    Column(horizontalAlignment = Alignment.End) {
                        lesson.label?.let {
                            Text(lessonName(it), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold)
                        }
                        val tag = statusText(lesson)
                        if (tag.isNotEmpty()) {
                            Text(tag, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                        }
                    }
                    when {
                        lesson.status == ClassStatus.ADDED -> IconButton(onClick = { edit { it.remove(lesson.date) } }) {
                            Icon(Icons.Rounded.Close, t("lessonDates.removeDate", "date" to classDay(lesson)))
                        }
                        lesson.source == LessonSource.MARKED ->
                            TextButton(onClick = { edit { it.reset(lesson) } }) { Text(t("lessonDates.reset")) }
                    }
                }
                RowDivider()
            }
            item {
                TextButton(
                    onClick = { adding = true },
                    modifier = Modifier.padding(horizontal = Theme.space6, vertical = Theme.space5),
                ) {
                    Icon(Icons.Rounded.Add, null)
                    Text(t("lessonDates.addDate"), Modifier.padding(start = Theme.space3))
                }
            }
        }
    }
    if (adding) {
        AddClassDateDialog(content, pick = { date -> adding = false; edit { it.add(date) } }) { adding = false }
    }
}

/** A day of the course's quarters without a class yet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddClassDateDialog(content: CourseContent, pick: (String) -> Unit, onDismiss: () -> Unit) {
    val from = content.classFrom?.let(LocalDate::parse)
    val to = content.classTo?.let(LocalDate::parse)
    val taken = content.classes.map { it.date }.toSet()
    val day = { millis: Long -> Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate() }
    val state = rememberDatePickerState(
        initialSelectedDateMillis = null,
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long): Boolean {
                val date = day(utcTimeMillis)
                return (from == null || date >= from) && (to == null || date <= to) && date.toString() !in taken
            }

            override fun isSelectableYear(year: Int): Boolean =
                (from == null || year >= from.year) && (to == null || year <= to.year)
        },
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                enabled = state.selectedDateMillis != null,
                onClick = { state.selectedDateMillis?.let { pick(day(it).toString()) } },
            ) { Text(t("lessonDates.addDate")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("common.cancel")) } },
    ) { DatePicker(state) }
}

/** Which class a lesson was: the course's classes that take place only, so a
 * day without its class cannot be chosen. */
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
