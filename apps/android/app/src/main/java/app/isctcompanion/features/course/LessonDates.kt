package app.isctcompanion.features.course

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.InputChip
import androidx.compose.material3.InputChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ClassDayDraft
import app.isctcompanion.core.ClassDaysView
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.ClassStatus
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.LessonContent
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

    /** Saves the class-days draft at once; Undo saves its inverse. */
    suspend fun saveDays(draft: ClassDayDraft): Boolean = model.editLessons(
        WorkspaceIntent.EditClassDays(courseId, draft),
        t("lessonDates.saved"),
        WorkspaceIntent.EditClassDays(courseId, draft.inverse()),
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

private val emptyDraft = ClassDayDraft(emptyList(), emptyList(), emptyList(), emptyList())

/** Core's `ClassDayDraft::inverse`: what puts back what a draft changed. */
internal fun ClassDayDraft.inverse() = ClassDayDraft(cancel = hold, hold = cancel, add = remove, remove = add)

private fun ClassDayDraft.isEmpty() = cancel.isEmpty() && hold.isEmpty() && add.isEmpty() && remove.isEmpty()

/** The draft once `day` is switched: a day that takes place is cancelled,
 * any other held; switching it back to how it was saved drops the change. */
private fun ClassDayDraft.toggled(day: ClassLesson, saved: ClassDaysView?): ClassDayDraft {
    val cancel = cancel - day.keys.toSet()
    val hold = hold - day.keys.toSet()
    val ranBefore = saved?.classes?.firstOrNull { it.occurrence == day.occurrence }?.takesPlace() ?: true
    val runs = !day.takesPlace()
    return when {
        runs == ranBefore -> copy(cancel = cancel, hold = hold)
        runs -> copy(cancel = cancel, hold = hold + day.keys)
        else -> copy(cancel = cancel + day.keys, hold = hold)
    }
}

/** The draft with an added day taken away again. */
private fun ClassDayDraft.removed(day: ClassLesson): ClassDayDraft {
    val rest = copy(cancel = cancel - day.keys.toSet(), hold = hold - day.keys.toSet())
    return if (day.date in add) rest.copy(add = add - day.date) else rest.copy(remove = remove + day.date)
}

private fun ClassDayDraft.added(date: String): ClassDayDraft =
    if (date in remove) copy(remove = remove - date) else copy(add = add + date)

/** The course's class days as chips (slotledger `3eb157`): tap one to cancel
 * it or hold it again, add a day (or Quick add the next one), undo or redo a
 * step, and Save writes it all at once. Core previews the draft, so the
 * lessons follow the days that take place before anything is saved. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun LessonDatesSheet(
    courseId: String,
    edit: (suspend (LessonEdits) -> Unit) -> Unit,
    onDismiss: () -> Unit,
) {
    val model = LocalModel.current
    var draft by remember { mutableStateOf(emptyDraft) }
    var undo by remember { mutableStateOf<ClassDayDraft?>(null) }
    var redo by remember { mutableStateOf<ClassDayDraft?>(null) }
    var saved by remember { mutableStateOf<ClassDaysView?>(null) }
    var view by remember { mutableStateOf<ClassDaysView?>(null) }
    var adding by remember { mutableStateOf(false) }
    LaunchedEffect(courseId) { saved = model.classDays(courseId, emptyDraft) }
    // Core previews the draft; the last answer stays on screen meanwhile.
    LaunchedEffect(courseId, draft) { model.classDays(courseId, draft)?.let { view = it } }
    val shown = view ?: saved
    val change = { next: ClassDayDraft ->
        undo = draft
        redo = null
        draft = next
    }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Theme.colors.bg) {
        Column(
            Modifier.padding(horizontal = Theme.space8).padding(bottom = Theme.space8),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    t("lessonDates.title"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.weight(1f),
                )
                IconButton(enabled = undo != null, onClick = { undo?.let { redo = draft; draft = it; undo = null } }) {
                    Icon(Icons.AutoMirrored.Rounded.Undo, t("common.undo"))
                }
                IconButton(enabled = redo != null, onClick = { redo?.let { undo = draft; draft = it; redo = null } }) {
                    Icon(Icons.AutoMirrored.Rounded.Redo, t("lessonDates.redo"))
                }
                TextButton(enabled = !draft.isEmpty(), onClick = {
                    val saving = draft
                    edit { it.saveDays(saving) }
                    onDismiss()
                }) { Text(t("common.save"), fontWeight = FontWeight.SemiBold) }
            }
            Text(t("lessonDates.intro"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            val classes = shown?.classes.orEmpty()
            if (shown != null && classes.isEmpty()) {
                EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty"))
            }
            val savedStatus = saved?.classes.orEmpty().associate { it.occurrence to it.status }
            FlowRow(
                Modifier.verticalScroll(rememberScrollState()).weight(1f, fill = false),
                horizontalArrangement = Arrangement.spacedBy(Theme.space3),
                verticalArrangement = Arrangement.spacedBy(Theme.space3),
            ) {
                for (day in classes) {
                    ClassDayChip(
                        day,
                        edited = savedStatus[day.occurrence] != day.status,
                        toggle = { change(draft.toggled(day, saved)) },
                        remove = { change(draft.removed(day)) },
                    )
                }
            }
            shown?.let { counts ->
                val lessons = counts.lessons
                if (lessons != null && counts.held > lessons) {
                    Text(
                        t("lessonDates.tooMany", "held" to counts.held, "lessons" to lessons),
                        style = MaterialTheme.typography.bodySmall, color = Theme.colors.warn,
                    )
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                OutlinedButton(onClick = { adding = true }) {
                    Icon(Icons.Rounded.Add, null)
                    Text(t("lessonDates.addDate"), Modifier.padding(start = Theme.space2))
                }
                shown?.quickAdd?.let { next ->
                    OutlinedButton(onClick = { change(draft.added(next)) }) {
                        Text(t("lessonDates.quickAdd", "date" to Format.dayTitle(next)))
                    }
                }
            }
        }
    }
    if (adding) {
        shown?.let { current ->
            AddClassDateDialog(current, pick = { date -> adding = false; change(draft.added(date)) }) { adding = false }
        }
    }
}

/** One class day: the day over its lesson. A cancelled or closed day is
 * struck through; an added day takes the accent and a remove button; an
 * unsaved change shows selected. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ClassDayChip(day: ClassLesson, edited: Boolean, toggle: () -> Unit, remove: () -> Unit) {
    val off = !day.takesPlace()
    val decoration = if (off) TextDecoration.LineThrough else null
    InputChip(
        selected = edited,
        onClick = toggle,
        label = {
            Column(Modifier.padding(vertical = Theme.space2)) {
                Text(
                    classDay(day), style = MaterialTheme.typography.labelSmall.tabular(),
                    color = Theme.colors.muted, textDecoration = decoration,
                )
                Text(
                    day.label?.let(::lessonName) ?: statusText(day),
                    style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
                    color = if (off) Theme.colors.muted else Theme.colors.ink, textDecoration = decoration,
                )
            }
        },
        trailingIcon = if (day.status == ClassStatus.ADDED) {
            {
                Icon(
                    Icons.Rounded.Close, t("lessonDates.removeDate", "date" to classDay(day)),
                    Modifier.size(InputChipDefaults.IconSize).clickable(onClick = remove),
                )
            }
        } else {
            null
        },
        border = if (day.status == ClassStatus.ADDED) {
            InputChipDefaults.inputChipBorder(enabled = true, selected = edited, borderColor = Theme.colors.accent)
        } else {
            InputChipDefaults.inputChipBorder(enabled = true, selected = edited)
        },
    )
}

/** A day of the course's quarters without a class yet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddClassDateDialog(view: ClassDaysView, pick: (String) -> Unit, onDismiss: () -> Unit) {
    val from = view.classFrom?.let(LocalDate::parse)
    val to = view.classTo?.let(LocalDate::parse)
    val taken = view.classes.map { it.date }.toSet()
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
