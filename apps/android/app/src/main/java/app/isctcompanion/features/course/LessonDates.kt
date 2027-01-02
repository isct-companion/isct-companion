package app.isctcompanion.features.course

import app.isctcompanion.design.errorText
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import kotlinx.coroutines.CancellationException
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import app.isctcompanion.LocalModel
import app.isctcompanion.core.ClassDayDraft
import app.isctcompanion.core.ClassDayEdit
import app.isctcompanion.core.ClassDaysView
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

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
            failure = errorText(error)
        }
    }
    // Core previews the draft; the last answer stays on screen meanwhile.
    LaunchedEffect(courseId, draft) {
        attempt { view = model.courses.classDays(courseId, draft) }.join()
    }
    val shown = view
    // Core makes each change to the draft (`ClassDayEdit`); the sheet keeps
    // the drafts it gets back for Undo and Redo.
    val apply = { edit: ClassDayEdit ->
        val from = draft
        attempt {
            val next = model.courses.classDays(courseId, from, edit)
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
            model.courses.saveClassDays(courseId, draft)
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
