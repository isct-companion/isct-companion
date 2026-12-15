package app.isctcompanion.features.timetable

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalModel
import app.isctcompanion.core.EventCheck
import app.isctcompanion.core.EventProblem
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import java.time.LocalDate
import java.util.Locale
import kotlinx.coroutines.launch

/** Where a new weekly event was asked for: the 「＋」 above the week (today),
 * or a long press on an empty cell (that day and its periods). */
internal class NewEventRequest(val day: LocalDate, val periods: ByteArray? = null)

/** A new weekly event, laid out as the desktop's event editor: title, room,
 * the weekdays it repeats on and its times. Core gives the day, the times
 * and the quarter it starts with (`NewEventDraft`) and saves it
 * (`SaveEvent`), giving it a colour. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NewEventDialog(request: NewEventRequest, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var term by remember { mutableStateOf<String?>(null) }
    var title by remember { mutableStateOf("") }
    var room by remember { mutableStateOf("") }
    var days by remember { mutableStateOf(emptySet<Int>()) }
    var ready by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val start = rememberTimePickerState(is24Hour = true)
    val end = rememberTimePickerState(is24Hour = true)
    LaunchedEffect(request) {
        // Without Core's answer the form still opens, with nothing chosen and
        // no quarter to save to.
        model.newEventDraft(request.day, request.periods)?.let { draft ->
            term = draft.termId
            days = draft.days.map { it.toInt() }.toSet()
            start.set(draft.startTime)
            end.set(draft.endTime)
        }
        ready = true
    }
    // Core says whether the form can be saved, as saving judges it.
    var check by remember { mutableStateOf<EventCheck?>(null) }
    val startTime = clock(start)
    val endTime = clock(end)
    LaunchedEffect(title, days, startTime, endTime) {
        check = model.eventCheck(title, days.sorted(), startTime, endTime)
    }
    val canSave = ready && !busy && term != null && check != null && check?.problem == null
    AlertDialog(
        // Not while saving: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t("courses.newWeeklyEvent")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                OutlinedTextField(
                    title, { title = it }, enabled = ready, singleLine = true,
                    label = { Text(t("courses.title")) }, modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    room, { room = it }, enabled = ready, singleLine = true,
                    label = { Text(t("common.room")) }, modifier = Modifier.fillMaxWidth(),
                )
                Text(t("courses.everyWeekOn"), style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
                WeekdayToggles(days, ready) { days = it }
                Text(t("courses.starts"), style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
                TimeInput(start)
                Text(t("courses.ends"), style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
                TimeInput(end)
                if (ready && check?.problem == EventProblem.ORDER) Text(t("courses.theEventMustEndAfter"), color = Theme.colors.danger)
                term?.let { Text(it.replace("-", " "), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted) }
            }
        },
        confirmButton = {
            TextButton(enabled = canSave, onClick = {
                val quarter = term ?: return@TextButton
                busy = true
                scope.launch {
                    val saved = model.addEvent(quarter, title.trim(), room.trim(), days.sorted(), clock(start), clock(end))
                    busy = false
                    if (saved) dismiss()
                }
            }) { Text(t("common.save")) }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) } },
    )
}

/** Monday to Sunday as capsules; Core's days are 1 = Monday … 7 = Sunday. */
@Composable
private fun WeekdayToggles(days: Set<Int>, enabled: Boolean, change: (Set<Int>) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        for (day in 1..7) {
            val on = day in days
            Box(
                Modifier
                    .weight(1f)
                    .clip(CircleShape)
                    .background(if (on) Theme.colors.accent else Theme.colors.surface2)
                    .toggleable(on, enabled = enabled, role = Role.Checkbox) {
                        change(if (it) days + day else days - day)
                    }
                    .padding(vertical = Theme.space3),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    Format.weekday(day % 7), maxLines = 1, overflow = TextOverflow.Clip,
                    style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                    color = if (on) Theme.colors.accentInk else Theme.colors.ink,
                )
            }
        }
    }
}

/** A picker's time as Core stores it, `HH:mm`. */
@OptIn(ExperimentalMaterial3Api::class)
private fun clock(state: TimePickerState): String = String.format(Locale.ROOT, "%02d:%02d", state.hour, state.minute)

/** Sets a picker to Core's `HH:mm`. */
@OptIn(ExperimentalMaterial3Api::class)
private fun TimePickerState.set(clock: String) {
    val parts = clock.split(":").mapNotNull { it.toIntOrNull() }
    if (parts.size != 2) return
    hour = parts[0]
    minute = parts[1]
}
