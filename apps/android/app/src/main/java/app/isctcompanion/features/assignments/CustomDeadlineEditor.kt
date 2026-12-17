package app.isctcompanion.features.assignments

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.KeyboardType
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.DeadlineCourseSearch
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.Tokyo
import app.isctcompanion.design.t
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** What a deadline the person added holds, to edit it; null adds one. */
data class CustomDeadlineValue(
    val assignmentId: String,
    val title: String,
    val dueAt: String?,
    val course: DeadlineCourseChoice?,
    val url: String?,
)

/** The course a deadline names: one of the person's ([courseId]) or of the
 * school catalog ([code]), with the title it shows under. */
data class DeadlineCourseChoice(val courseId: String?, val code: String?, val title: String)

private fun course(courseId: String?, title: String?, code: String?) =
    courseId?.let { DeadlineCourseChoice(it, null, title.orEmpty()) }
        ?: code?.let { DeadlineCourseChoice(null, it, title ?: it) }

fun DeadlineItem.customValue() =
    CustomDeadlineValue(assignmentId, title, dueAt, course(courseId, courseTitle, courseCode), sourceUrl)

fun AssignmentDetail.customValue() =
    CustomDeadlineValue(assignmentId, title, dueAt, course(courseId.ifEmpty { null }, courseTitle, courseCode), sourceUrl)

/** Asks before deleting a deadline the person added; [deleted] runs once it
 * is gone. */
fun AppModel.confirmDeleteCustomDeadline(
    title: String,
    assignmentId: String,
    scope: CoroutineScope,
    deleted: () -> Unit = {},
) {
    notices.confirm(
        t("courses.deleteTitle", "title" to title), t("common.delete"),
        t("assignments.deleteDeadlineDetail"), destructive = true,
    ) {
        scope.launch { if (deleteCustomDeadline(assignmentId)) deleted() }
    }
}

/** Adds or edits a deadline the person sets: due date and time in Japan time
 * (required), a name, an optional course and an optional link. The course
 * list is this quarter's (`AssignmentBoard.courseChoices`) and the
 * deadline's own; 其他… searches the person's other courses and the school
 * catalog. Core validates it; on a refusal the dialog stays open and the
 * reason shows as the app's problem notice. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CustomDeadlineEditor(existing: CustomDeadlineValue?, course: DeadlineCourseChoice? = null, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val due = Format.date(existing?.dueAt)?.atZone(Tokyo)
    var date by remember { mutableStateOf(due?.toLocalDate() ?: LocalDate.now(Tokyo)) }
    var time by remember { mutableStateOf(due?.toLocalTime() ?: LocalTime.of(23, 59)) }
    var title by remember { mutableStateOf(existing?.title.orEmpty()) }
    val choices = model.board?.courseChoices.orEmpty()
    val courses = choices.map { DeadlineCourseChoice(it.courseId, null, it.title) }
    var chosen by remember {
        // A new one from a course page starts with that course. Core names
        // the course of an existing one, of any quarter.
        mutableStateOf(
            (existing?.course ?: course)?.let { start ->
                start.courseId?.let { id -> courses.firstOrNull { it.courseId == id } } ?: start
            },
        )
    }
    var searching by remember { mutableStateOf(false) }
    var url by remember { mutableStateOf(existing?.url.orEmpty()) }
    var busy by remember { mutableStateOf(false) }
    var pickingDate by remember { mutableStateOf(false) }
    var pickingTime by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = { if (!busy) dismiss() },
        // With a course it is that course's assignment.
        title = {
            Text(
                t(
                    when {
                        chosen == null -> if (existing == null) "assignments.newDeadline" else "assignments.editDeadline"
                        existing == null -> "assignments.newAssignment"
                        else -> "assignments.editAssignment"
                    },
                ),
            )
        },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                Text(t("assignments.deadlineCourseHint"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                    PickerField(t("assignments.dueDate"), Format.civil(date), Modifier.weight(1f)) { pickingDate = true }
                    PickerField(t("assignments.dueTime"), "%02d:%02d".format(time.hour, time.minute), Modifier.weight(1f)) {
                        pickingTime = true
                    }
                }
                OutlinedTextField(
                    title, { title = it },
                    label = { Text(t("assignments.deadlineName")) }, singleLine = true, modifier = Modifier.fillMaxWidth(),
                )
                Box {
                    var open by remember { mutableStateOf(false) }
                    PickerField(
                        t("assignments.course"),
                        if (searching) t("assignments.otherCourse") else chosen?.title ?: t("assignments.noCourse"),
                        Modifier.fillMaxWidth(),
                        dropdown = true,
                    ) { open = true }
                    DropdownMenu(open, { open = false }) {
                        val pick = { course: DeadlineCourseChoice? -> open = false; searching = false; chosen = course }
                        DropdownMenuItem({ Text(t("assignments.noCourse")) }, { pick(null) })
                        // One found through 其他… stays listed once picked.
                        (courses + listOfNotNull(chosen?.takeIf { it !in courses })).forEach { course ->
                            DropdownMenuItem({ Text(course.title) }, { pick(course) })
                        }
                        DropdownMenuItem({ Text(t("assignments.otherCourse")) }, { open = false; searching = true })
                    }
                }
                if (searching) OtherCourseSearch { chosen = it; searching = false }
                OutlinedTextField(
                    url, { url = it },
                    label = { Text(t("assignments.deadlineLink")) }, placeholder = { Text("https://") }, singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri), modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && title.isNotBlank(),
                onClick = {
                    busy = true
                    scope.launch {
                        val dueAt = "${Format.civil(date)}T%02d:%02d:00+09:00".format(time.hour, time.minute)
                        val catalog = chosen?.takeIf { it.courseId == null }
                        val saved = model.saveCustomDeadline(
                            title.trim(), dueAt, chosen?.courseId, catalog?.code, catalog?.title,
                            url.trim().ifEmpty { null }, existing?.assignmentId,
                        )
                        busy = false
                        if (saved) dismiss()
                    }
                },
            ) { Text(t("common.save")) }
        },
        dismissButton = { TextButton(onClick = dismiss, enabled = !busy) { Text(t("common.cancel")) } },
    )
    if (pickingDate) {
        // The picker counts days in UTC midnights.
        val state = rememberDatePickerState(date.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
        DatePickerDialog(
            onDismissRequest = { pickingDate = false },
            confirmButton = {
                TextButton({
                    state.selectedDateMillis?.let { date = Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate() }
                    pickingDate = false
                }) { Text(t("common.done")) }
            },
            dismissButton = { TextButton({ pickingDate = false }) { Text(t("common.cancel")) } },
        ) { DatePicker(state) }
    }
    if (pickingTime) {
        val state = rememberTimePickerState(time.hour, time.minute, is24Hour = true)
        AlertDialog(
            onDismissRequest = { pickingTime = false },
            text = { TimePicker(state) },
            confirmButton = {
                TextButton({
                    time = LocalTime.of(state.hour, state.minute)
                    pickingTime = false
                }) { Text(t("common.done")) }
            },
            dismissButton = { TextButton({ pickingTime = false }) { Text(t("common.cancel")) } },
        )
    }
}

/** 其他…: the person's courses of any quarter, then the school catalog's for
 * a class they sit in on, as Core finds them for the typed words. */
@Composable
private fun OtherCourseSearch(pick: (DeadlineCourseChoice) -> Unit) {
    val model = LocalModel.current
    var input by remember { mutableStateOf("") }
    val found by produceState<DeadlineCourseSearch?>(null, input) { value = model.deadlineCourses(input) }
    val groups = listOf(
        t("assignments.myCourses") to found?.own.orEmpty(),
        t("assignments.schoolCatalog") to found?.catalog.orEmpty(),
    )
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        OutlinedTextField(
            input, { input = it },
            placeholder = { Text(t("assignments.searchCourses")) }, singleLine = true, modifier = Modifier.fillMaxWidth(),
            leadingIcon = { Icon(Icons.Rounded.Search, null) },
        )
        if (input.isNotBlank() && groups.all { it.second.isEmpty() }) {
            Text(t("courses.notFound"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        for ((heading, options) in groups) {
            if (options.isEmpty()) continue
            Text(heading, style = MaterialTheme.typography.labelMedium, color = Theme.colors.muted)
            for (option in options) {
                // A filled row, so each result reads as something to tap.
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(Theme.radiusControl))
                        .background(Theme.colors.accentSoft)
                        .clickable {
                            pick(DeadlineCourseChoice(option.courseId, option.code.takeIf { option.courseId == null }, option.title))
                        }
                        .padding(horizontal = Theme.space5, vertical = Theme.space3),
                ) {
                    Text(option.title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
                    Text(
                        listOf(option.code, option.term).filter { it.isNotEmpty() }.joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                    )
                }
            }
        }
    }
}

/** A value picked elsewhere (a date, a time, a course), drawn as an outlined
 * field with its label like the typed ones beside it, so it reads as part of
 * the form; a tap anywhere on it calls [pick]. */
@Composable
private fun PickerField(label: String, value: String, modifier: Modifier = Modifier, dropdown: Boolean = false, pick: () -> Unit) {
    Box(modifier) {
        OutlinedTextField(
            value, {}, readOnly = true, singleLine = true,
            label = { Text(label) },
            trailingIcon = if (dropdown) ({ Icon(Icons.Rounded.ArrowDropDown, null) }) else null,
            modifier = Modifier.fillMaxWidth(),
        )
        // A read-only field still takes the tap for its cursor; this layer
        // takes it instead.
        Box(Modifier.matchParentSize().clickable(onClick = pick))
    }
}
