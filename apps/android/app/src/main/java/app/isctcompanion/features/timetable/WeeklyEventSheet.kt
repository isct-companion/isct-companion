package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePickerState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AxisRow
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

/** Where a new event starts: the weekday (1 = Monday … 5 = Friday, as Core
 * numbers them) and period band long-pressed on the timetable, or what `+`
 * picks. */
data class NewEventSlot(val term: String, val day: Int, val startTime: String, val endTime: String) {
    companion object {
        /** Keeps an open sheet through rotation or unfolding. */
        val saver = Saver<NewEventSlot?, ArrayList<String>>(
            save = { slot -> slot?.run { arrayListOf(term, "$day", startTime, endTime) } },
            restore = { (term, day, start, end) -> NewEventSlot(term, day.toInt(), start, end) },
        )
    }
}

/** New weekly event: the one timetable editor on mobile
 * (`approach/course-editing-desktop-only`). It sends the desktop event
 * editor's fields to `saveEvent`; period chips fill the time from Core's
 * axis, and Core validates the event and gives it a colour. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
internal fun WeeklyEventSheet(slot: NewEventSlot, periods: List<AxisRow>, done: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    // The draft outlives rotation and unfolding, as the time pickers do.
    var title by rememberSaveable { mutableStateOf("") }
    var room by rememberSaveable { mutableStateOf("") }
    var days by rememberSaveable { mutableStateOf(listOf(slot.day)) }
    val start = rememberTimePickerState(hour(slot.startTime), minute(slot.startTime), is24Hour = true)
    val end = rememberTimePickerState(hour(slot.endTime), minute(slot.endTime), is24Hour = true)
    var busy by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val problem = when {
        days.isEmpty() -> t("courses.pickAtLeastOneWeekday")
        clock(start) >= clock(end) -> t("courses.theEventMustEndAfter")
        else -> null
    }
    fun save() = scope.launch {
        busy = true
        val draft = JSONObject()
            .put("title", title.trim())
            .put("room", room.trim())
            .put("days", JSONArray(days.sorted()))
            .put("startTime", clock(start))
            .put("endTime", clock(end))
        if (model.addWeeklyEvent(draft.toString(), slot.term)) done() else failure = model.problem
        busy = false
    }

    ModalBottomSheet(
        // A save in flight keeps the sheet: the result closes it or shows why
        // it failed.
        onDismissRequest = { if (!busy) done() },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { it != SheetValue.Hidden || !busy }),
    ) {
        Column(
            Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState())
                .padding(horizontal = Theme.gutter).padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space6),
        ) {
            Column {
                Text(t("courses.newWeeklyEvent"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                Text(slot.term.replace("-", " "), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            }
            OutlinedTextField(
                title, { title = it }, singleLine = true, enabled = !busy,
                label = { Text(t("courses.title")) }, placeholder = { Text(t("courses.eventTitleExample")) },
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                room, { room = it }, singleLine = true, enabled = !busy,
                label = { Text(t("common.room")) }, modifier = Modifier.fillMaxWidth(),
            )
            Label(t("courses.everyWeekOn"))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                for (day in 1..5) {
                    FilterChip(
                        selected = day in days,
                        onClick = { days = if (day in days) days - day else days + day },
                        enabled = !busy,
                        label = { Text(Format.weekday(day)) },
                    )
                }
            }
            if (periods.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                    for (row in periods) {
                        FilterChip(
                            selected = clock(start) == row.startTime && clock(end) == row.endTime,
                            onClick = {
                                start.hour = hour(row.startTime); start.minute = minute(row.startTime)
                                end.hour = hour(row.endTime); end.minute = minute(row.endTime)
                            },
                            label = { Text(Format.periods(row.periods) ?: row.startTime) },
                            enabled = !busy,
                        )
                    }
                }
            }
            Label(t("courses.starts"))
            TimeInput(start)
            Label(t("courses.ends"))
            TimeInput(end)
            (problem ?: failure)?.let { Text(it, color = Theme.colors.danger, style = MaterialTheme.typography.bodySmall) }
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(Theme.space4, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                TextButton(onClick = done, enabled = !busy) { Text(t("common.cancel")) }
                ActionButton(
                    t("common.save"), { save() },
                    enabled = !busy && problem == null && title.isNotBlank(),
                )
            }
        }
    }
}

@Composable
private fun Label(text: String) {
    Text(text, style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
}

private fun hour(clock: String) = clock.substringBefore(':').toInt()
private fun minute(clock: String) = clock.substringAfter(':').toInt()

@OptIn(ExperimentalMaterial3Api::class)
private fun clock(state: TimePickerState) = String.format(Locale.ROOT, "%02d:%02d", state.hour, state.minute)
