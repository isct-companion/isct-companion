package app.isctcompanion.features.timetable

import app.isctcompanion.design.errorText
import kotlinx.coroutines.CancellationException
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
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalModel
import app.isctcompanion.core.EditedRow
import app.isctcompanion.core.EventCheck
import app.isctcompanion.core.EventProblem
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.TimeField
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import java.time.LocalDate
import java.time.LocalTime
import kotlinx.coroutines.launch

/** What a weekly event's form opens on: a new event from a long press on an
 * empty cell (that day and its periods), or the stored event a long press on
 * its block names. */
internal sealed interface EventRequest : java.io.Serializable {
    class New(val day: LocalDate, val periods: ByteArray) : EventRequest
    class Stored(val id: String) : EventRequest
}

// Preserve the version the person edited. Reading it again after rotating
// could silently accept an intervening change from another device.
private val editedEventSaver = listSaver<EditedRow?, String>(
    save = { row -> row?.let { listOf(it.id, it.version) }.orEmpty() },
    restore = { EditedRow(it[0], it[1]) },
)
private val weekdaysSaver = listSaver<Set<Int>, Int>(save = { it.toList() }, restore = { it.toSet() })

/** A weekly event's form, laid out as the desktop's event editor: title,
 * room, the weekdays it repeats on and its times. Core gives what it opens
 * with (`NewEventDraft` for a new event: the day, the times and the quarter;
 * `EventDraft` for a stored one) and saves it (`SaveEvent`); a stored event
 * can also be deleted (`DeleteEvent`). */
@Composable
internal fun EventDialog(request: EventRequest, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var term by rememberSaveable { mutableStateOf<String?>(null) }
    // The stored event and its colour, kept when it is saved again.
    var editing by rememberSaveable(stateSaver = editedEventSaver) { mutableStateOf<EditedRow?>(null) }
    var color by rememberSaveable { mutableStateOf<String?>(null) }
    var title by rememberSaveable { mutableStateOf("") }
    var room by rememberSaveable { mutableStateOf("") }
    var days by rememberSaveable(stateSaver = weekdaysSaver) { mutableStateOf(emptySet<Int>()) }
    var ready by rememberSaveable { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    suspend fun attempt(work: suspend () -> Unit) {
        failure = null
        try {
            work()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            failure = errorText(error)
        }
    }
    /** Keeps what was entered when Core does not take it. */
    fun write(change: suspend () -> Unit) = scope.launch {
        busy = true
        attempt {
            change()
            dismiss()
        }
        busy = false
    }
    var start by rememberSaveable { mutableStateOf(LocalTime.MIDNIGHT) }
    var end by rememberSaveable { mutableStateOf(LocalTime.MIDNIGHT) }
    var retry by remember { mutableStateOf(0) }
    LaunchedEffect(request, retry) {
        if (ready) return@LaunchedEffect
        attempt {
            when (request) {
                is EventRequest.New -> {
                    val draft = model.timetable.newEventDraft(request.day, request.periods)
                    term = draft.termId
                    days = draft.days.map { it.toInt() }.toSet()
                    start = LocalTime.parse(draft.startTime)
                    end = LocalTime.parse(draft.endTime)
                }
                is EventRequest.Stored -> {
                    val draft = model.timetable.eventDraft(request.id)
                    editing = draft.editing
                    color = draft.color
                    term = draft.termId
                    title = draft.title
                    room = draft.room
                    days = draft.days.map { it.toInt() }.toSet()
                    start = LocalTime.parse(draft.startTime)
                    end = LocalTime.parse(draft.endTime)
                }
            }
            ready = true
        }
    }
    // Core says whether the form can be saved, as saving judges it.
    var check by remember(ready, title, days, start, end, retry) { mutableStateOf<EventCheck?>(null) }
    // A whole minute prints as Core stores it, `HH:mm`.
    LaunchedEffect(ready, title, days, start, end, retry) {
        if (ready) attempt { check = model.timetable.eventCheck(title, days.sorted(), start.toString(), end.toString()) }
    }
    val editable = ready && !busy
    val canSave = editable && term != null && check != null && check?.problem == null
    AlertDialog(
        // Not while saving: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t(if (request is EventRequest.Stored) "courses.editWeeklyEvent" else "courses.newWeeklyEvent")) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                OutlinedTextField(
                    title, { title = it }, enabled = editable, singleLine = true,
                    label = { Text(t("courses.title")) }, modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    room, { room = it }, enabled = editable, singleLine = true,
                    label = { Text(t("common.room")) }, modifier = Modifier.fillMaxWidth(),
                )
                Text(t("courses.everyWeekOn"), style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
                WeekdayToggles(days, editable) { days = it }
                Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                    TimeField(t("courses.starts"), start, Modifier.weight(1f), enabled = editable) { start = it }
                    TimeField(t("courses.ends"), end, Modifier.weight(1f), enabled = editable) { end = it }
                }
                if (ready && check?.problem == EventProblem.ORDER) Text(t("courses.theEventMustEndAfter"), color = Theme.colors.danger)
                failure?.let {
                    Text(it, color = Theme.colors.danger)
                    if (!ready || check == null) {
                        TextButton(onClick = { retry++ }) { Text(t("common.retry")) }
                    }
                }
                term?.let { Text(it.replace("-", " "), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted) }
                editing?.let { row ->
                    TextButton(
                        enabled = !busy,
                        onClick = {
                            model.notices.confirm(
                                t("courses.deleteTitle", "title" to title), t("common.delete"),
                                t("courses.removeThisEventFromYour"), destructive = true,
                            ) {
                                write { model.timetable.deleteEvent(row) }
                            }
                        },
                    ) { Text(t("courses.deleteEvent"), color = Theme.colors.danger) }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = canSave, onClick = {
                val quarter = term ?: return@TextButton
                write {
                    model.timetable.saveEvent(quarter, title.trim(), room.trim(), days.sorted(), start.toString(), end.toString(), color, editing)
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
