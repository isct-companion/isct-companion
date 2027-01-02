package app.isctcompanion.features.course

import app.isctcompanion.design.classDay
import app.isctcompanion.design.name
import app.isctcompanion.design.lessonTitle
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import kotlinx.coroutines.CancellationException
import app.isctcompanion.core.saveClassDays
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ClassDayDraft
import app.isctcompanion.core.ClassDayEdit
import app.isctcompanion.core.ClassDaysView
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.ClassStatus
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.LessonContent
import app.isctcompanion.core.SessionMark
import app.isctcompanion.core.WorkspaceIntent
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.design.tapClearsFocus
import app.isctcompanion.features.timetable.ExamTag
import app.isctcompanion.features.timetable.stripes
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset
import kotlinx.coroutines.launch

/** A class day's types, worded as the timetable's menu words its marks. */
private val dayTypes = listOf(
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

@Composable
private fun ClassWhen(lesson: ClassLesson, modifier: Modifier = Modifier) {
    val off = !lesson.takesPlace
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

private val emptyDraft = ClassDayDraft(emptyList(), emptyList(), emptyList())

/** The course's class days as chips (slotledger `3eb157`): tap one to switch
 * it between class and cancelled, touch and hold for the timetable's type
 * menu, Select to set several, add a day (or Quick add the next one), undo or
 * redo a step, and Save writes it all at once. Core previews the draft, so the
 * lessons follow the days that take place before anything is saved. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun LessonDatesSheet(
    courseId: String,
    onDismiss: () -> Unit,
) {
    val model = LocalModel.current
    var draft by remember { mutableStateOf(emptyDraft) }
    var undo by remember { mutableStateOf<ClassDayDraft?>(null) }
    var redo by remember { mutableStateOf<ClassDayDraft?>(null) }
    var view by remember { mutableStateOf<ClassDaysView?>(null) }
    var adding by remember { mutableStateOf(false) }
    // Select mode and the days picked in it.
    var selecting by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    var saving by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    fun attempt(work: suspend () -> Unit) = scope.launch {
        failure = null
        try {
            work()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            failure = AppModel.describe(error)
        }
    }
    // Core previews the draft; the last answer stays on screen meanwhile.
    LaunchedEffect(courseId, draft) {
        attempt { view = model.classDays(courseId, draft) }.join()
    }
    val shown = view
    // Core makes each change to the draft (`ClassDayEdit`); the sheet keeps
    // the drafts it gets back for Undo and Redo.
    val apply = { edit: ClassDayEdit ->
        val from = draft
        attempt {
            val next = model.classDays(courseId, from, edit)
            if (draft != from) return@attempt
            undo = from
            redo = null
            draft = next.draft
            view = next
        }
        Unit
    }
    fun save() = attempt {
        saving = true
        try {
            model.saveClassDays(courseId, draft)
        } finally {
            saving = false
        }
        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
        onDismiss()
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
                TextButton(enabled = shown?.unsaved == true && !saving, onClick = { save() }) { Text(t("common.save"), fontWeight = FontWeight.SemiBold) }
            }
            failure?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.danger) }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    t("lessonDates.introTouch"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = { selecting = !selecting; picked = emptySet() }) {
                    Text(t(if (selecting) "common.done" else "lessonDates.select"))
                }
            }
            val classes = shown?.classes.orEmpty()
            if (shown != null && classes.isEmpty()) {
                EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty"))
            }
            FlowRow(
                Modifier.verticalScroll(rememberScrollState()).weight(1f, fill = false),
                horizontalArrangement = Arrangement.spacedBy(Theme.space3),
                verticalArrangement = Arrangement.spacedBy(Theme.space3),
            ) {
                for (day in classes) {
                    ClassDayChip(
                        day,
                        edited = day.edited,
                        picked = day.occurrence in picked,
                        tap = {
                            if (selecting) {
                                picked = if (day.occurrence in picked) picked - day.occurrence else picked + day.occurrence
                            } else {
                                apply(ClassDayEdit.Toggle(day.occurrence))
                            }
                        },
                        setType = { mark -> apply(ClassDayEdit.Mark(listOf(day.occurrence), mark)) },
                        remove = { apply(ClassDayEdit.Remove(day.occurrence)) },
                    )
                }
            }
            if (selecting && picked.isNotEmpty()) {
                Text(
                    t("lessonDates.picked", "count" to picked.size),
                    style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                    for ((mark, label) in dayTypes) {
                        OutlinedButton(onClick = {
                            apply(ClassDayEdit.Mark(classes.filter { it.occurrence in picked }.map { it.occurrence }, mark))
                            picked = emptySet()
                        }) { Text(t(label)) }
                    }
                }
            }
            shown?.let { counts ->
                val lessons = counts.lessons
                if (counts.tooMany && lessons != null) {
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
                    OutlinedButton(onClick = { apply(ClassDayEdit.Add(next)) }) {
                        Text(t("lessonDates.quickAdd", "date" to Format.dayTitle(next)))
                    }
                }
            }
        }
    }
    if (adding) {
        shown?.let { current ->
            AddClassDateDialog(current, pick = { date -> adding = false; apply(ClassDayEdit.Add(date)) }) { adding = false }
        }
    }
}

/** One class day: the day over its lesson, in the timetable's terms
 * (`TimetableBlock`): an exam takes the deeper fill and a solid tag, a quiz
 * an outlined tag, a cancelled or closed day is grey, striped and struck
 * through. An added day takes the accent and a remove button; an unsaved
 * change takes the ink border, a picked day the accent.
 * Touch and hold opens the timetable's type menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ClassDayChip(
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

/** A day of the course's quarters without a class yet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddClassDateDialog(view: ClassDaysView, pick: (String) -> Unit, onDismiss: () -> Unit) {
    val from = view.classFrom?.let(LocalDate::parse)
    val to = view.classTo?.let(LocalDate::parse)
    val taken = view.takenDates.toSet()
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
        // The date can be typed too.
        modifier = Modifier.tapClearsFocus(),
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
            t("lessonDates.pickClass", "lesson" to lesson.name),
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
                        item.lessonTitle.orEmpty(),
                        style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                    )
                }
                RowDivider()
            }
        }
    }
}
