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
import androidx.compose.runtime.mutableIntStateOf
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
import app.isctcompanion.core.EventForm
import app.isctcompanion.core.EventProblem
import app.isctcompanion.core.deleteEvent
import app.isctcompanion.core.TimetableSave
import app.isctcompanion.core.eventCheck
import app.isctcompanion.core.eventForm
import app.isctcompanion.core.newEventDraft
import app.isctcompanion.core.saveEvent
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import java.time.LocalDate
import java.util.Locale
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

/** The weekly event a form opens on: a new one at the empty cell pressed (its
 * day and periods), or a stored one. */
internal sealed interface EventRequest {
    class New(val day: LocalDate, val periods: ByteArray) : EventRequest

    class Edit(val id: String) : EventRequest
}

/** A weekly event's form, laid out as the desktop's event editor: title,
 * room, the weekdays it repeats on and its times. Core gives what it starts
 * with (`NewEventDraft`, `EventForm`) and saves what changed (`SaveEvent`),
 * giving a new event a colour. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun WeeklyEventDialog(request: EventRequest, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    // The stored event as the form opened on it; none for a new one.
    var shown by remember { mutableStateOf<EventForm?>(null) }
    var term by remember { mutableStateOf<String?>(null) }
    var title by remember { mutableStateOf("") }
    var room by remember { mutableStateOf("") }
    var days by remember { mutableStateOf(emptySet<Int>()) }
    var phase by remember { mutableStateOf(FormPhase.LOADING) }
    val ready = phase == FormPhase.READY
    var attempt by remember { mutableIntStateOf(0) }
    var failure by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    var confirmsDelete by remember { mutableStateOf(false) }
    val start = rememberTimePickerState(is24Hour = true)
    val end = rememberTimePickerState(is24Hour = true)
    LaunchedEffect(request, attempt) {
        phase = FormPhase.LOADING
        when (request) {
            is EventRequest.New -> {
                val draft = model.newEventDraft(request.day, request.periods)
                if (draft == null) {
                    phase = FormPhase.UNREAD
                    return@LaunchedEffect
                }
                term = draft.termId
                days = draft.days.map { it.toInt() }.toSet()
                start.set(draft.startTime)
                end.set(draft.endTime)
            }
            is EventRequest.Edit -> {
                val answer = model.eventForm(request.id)
                val form = answer?.v1
                if (form == null) {
                    phase = if (answer == null) FormPhase.UNREAD else FormPhase.GONE
                    return@LaunchedEffect
                }
                shown = form
                term = form.termId
                title = form.title
                room = form.room
                days = form.days.map { it.toInt() }.toSet()
                start.set(form.startTime)
                end.set(form.endTime)
            }
        }
        phase = FormPhase.READY
    }
    // Core says whether the form can be saved, as saving judges it.
    var check by remember { mutableStateOf<EventCheck?>(null) }
    val startTime = clock(start)
    val endTime = clock(end)
    LaunchedEffect(title, days, startTime, endTime) {
        check = model.eventCheck(title, days.sorted(), startTime, endTime)
    }
    val canSave = ready && !busy && term != null && check != null && check?.problem == null
    if (phase == FormPhase.GONE) return DeletedElsewhere(dismiss)
    if (confirmsDelete && request is EventRequest.Edit) {
        return AlertDialog(
            onDismissRequest = { confirmsDelete = false },
            title = { Text(t("courses.deleteTitle", "title" to (shown?.title ?: title))) },
            confirmButton = {
                TextButton(onClick = {
                    scope.launch {
                        model.deleteEvent(request.id)
                        dismiss()
                    }
                }) { Text(t("common.delete"), color = Theme.colors.danger) }
            },
            dismissButton = { TextButton(onClick = { confirmsDelete = false }) { Text(t("common.cancel")) } },
        )
    }
    if (phase == FormPhase.UNREAD) {
        return AlertDialog(
            onDismissRequest = dismiss,
            text = { Text(t("today.scheduleLoadFailed")) },
            confirmButton = { TextButton(onClick = { attempt++ }) { Text(t("common.retry")) } },
            dismissButton = { TextButton(onClick = dismiss) { Text(t("common.cancel")) } },
        )
    }
    AlertDialog(
        // Not while saving: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t(if (request is EventRequest.New) "courses.newWeeklyEvent" else "courses.editWeeklyEvent")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                failure?.let { Text(it, color = Theme.colors.danger) }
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
                if (request is EventRequest.Edit) TextButton(
                    enabled = ready && !busy, onClick = { confirmsDelete = true },
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(t("common.delete"), color = Theme.colors.danger) }
            }
        },
        confirmButton = {
            TextButton(enabled = canSave, onClick = {
                val quarter = term ?: return@TextButton
                // What the form changed, or all of a new event's fields. The
                // days and times say one thing together, so they go together.
                val before = shown
                val fields = JSONObject()
                if (title != before?.title) fields.put("title", title)
                if (room != before?.room) fields.put("room", room)
                if (days != before?.days?.map { it.toInt() }?.toSet() ||
                    startTime != before?.startTime || endTime != before?.endTime
                ) {
                    fields.put("days", JSONArray(days.sorted())).put("startTime", startTime).put("endTime", endTime)
                }
                if (fields.length() == 0) return@TextButton dismiss()
                busy = true
                scope.launch {
                    val save = model.saveEvent(quarter, fields, (request as? EventRequest.Edit)?.id)
                    busy = false
                    when (save) {
                        TimetableSave.Saved -> dismiss()
                        TimetableSave.Gone -> phase = FormPhase.GONE
                        is TimetableSave.Failed -> failure = save.reason
                    }
                }
            }) { Text(t("common.save")) }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) } },
    )
}

private enum class FormPhase { LOADING, UNREAD, GONE, READY }

/** In place of a form whose subject was deleted while it was open. */
@Composable
internal fun DeletedElsewhere(dismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        text = { Text(t("timetable.deletedElsewhere")) },
        confirmButton = { TextButton(onClick = dismiss) { Text(t("common.close")) } },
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
