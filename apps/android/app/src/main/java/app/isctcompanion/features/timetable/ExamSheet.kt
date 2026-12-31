package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.ExamView
import app.isctcompanion.core.Occurrence
import app.isctcompanion.design.ConflictChoice
import app.isctcompanion.design.DateField
import app.isctcompanion.design.FormSheet
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.TimeField
import app.isctcompanion.design.t
import java.time.LocalDate
import java.time.LocalTime
import kotlinx.coroutines.launch

/** An exam's or quiz's own date, times and room, for one of the timetable
 * exam's or of a class the person marked. Core keeps what differs from the
 * published exam (`EditExam`). Linking an exam to a course stays on desktop. */
@Composable
internal fun ExamSheet(block: Occurrence, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var exam by remember { mutableStateOf<ExamView?>(null) }
    var date by remember { mutableStateOf(LocalDate.parse(block.date)) }
    var start by remember { mutableStateOf(LocalTime.parse(block.startTime)) }
    var end by remember { mutableStateOf(LocalTime.parse(block.endTime)) }
    var room by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(block.key) {
        val answer = model.exam(block) ?: return@LaunchedEffect dismiss()
        date = LocalDate.parse(answer.date)
        answer.startTime?.let { start = LocalTime.parse(it) }
        answer.endTime?.let { end = LocalTime.parse(it) }
        room = answer.room
        exam = answer
    }
    val shown = exam ?: return
    val source = shown.source
    val conflict = shown.conflict
    val published = facts(source.date, source.startTime, source.endTime, source.room)
    // Nothing given follows the published exam, or the class, again.
    fun save(date: String?, start: String?, end: String?, room: String?) {
        if (busy) return
        busy = true
        scope.launch {
            val saved = model.editExam(block.key, date, start, end, room)
            busy = false
            if (saved) dismiss()
        }
    }
    FormSheet(
        t("exam.editExam"), dismiss, busy,
        actions = {
            TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) }
            Button(enabled = !busy, onClick = {
                // A whole minute prints as Core stores it, `HH:mm`.
                save(Format.civil(date), start.toString(), end.toString(), room)
            }) { Text(t("common.save")) }
        },
    ) {
        if (conflict != null) {
            if (conflict.removed) {
                Text(t("exam.noLongerInThePublished"))
            } else {
                ConflictChoice(
                    t("exam.thePublishedTimetableChangedAfter"),
                    facts(shown.date, shown.startTime, shown.endTime, shown.room), published, busy,
                    onKeep = { save(shown.date, shown.startTime, shown.endTime, shown.room) },
                    onFollow = { save(null, null, null, null) },
                )
            }
        }
        DateField(t("common.date"), date, enabled = !busy) { date = it }
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            TimeField(t("common.startTime"), start, Modifier.weight(1f), enabled = !busy) { start = it }
            TimeField(t("common.endTime"), end, Modifier.weight(1f), enabled = !busy) { end = it }
        }
        OutlinedTextField(
            room, { room = it }, enabled = !busy, singleLine = true,
            label = { Text(t("common.room")) }, modifier = Modifier.fillMaxWidth(),
        )
        if (shown.edited) {
            Text(t("exam.sourceValue", "value" to published), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            TextButton(enabled = !busy, onClick = { save(null, null, null, null) }) { Text(t("exam.resetToSource")) }
        }
    }
}

private fun facts(date: String, start: String?, end: String?, room: String): String =
    listOf(Format.shownDate(date), listOfNotNull(start, end).joinToString("–"), room)
        .filter { it.isNotEmpty() }.joinToString(" · ")
