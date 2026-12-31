package app.isctcompanion.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneOffset

/** A value picked elsewhere, drawn as an outlined field like the typed ones
 * beside it; a tap anywhere on it calls [pick]. */
@Composable
private fun PickerField(
    label: String,
    value: String,
    modifier: Modifier,
    enabled: Boolean,
    role: Role = Role.Button,
    trailingIcon: (@Composable () -> Unit)? = null,
    pick: () -> Unit,
) {
    Box(modifier) {
        OutlinedTextField(
            value, {}, readOnly = true, singleLine = true, enabled = enabled,
            label = { Text(label) },
            trailingIcon = trailingIcon,
            modifier = Modifier.fillMaxWidth(),
        )
        // A read-only field still takes the tap for its cursor; this layer
        // takes it instead, and covers the field for a screen reader too, so
        // it says what the field shows.
        Box(
            Modifier.matchParentSize()
                .clickable(enabled = enabled, role = role, onClick = pick)
                .semantics { contentDescription = "$label, $value" },
        )
    }
}

/** A day in a form: a [PickerField] that opens the calendar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DateField(label: String, date: LocalDate, enabled: Boolean = true, change: (LocalDate) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    PickerField(label, Format.dayTitle(Format.civil(date)), Modifier.fillMaxWidth(), enabled) { picking = true }
    if (picking) {
        // The calendar counts its days in UTC.
        val state = rememberDatePickerState(date.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
        DatePickerDialog(
            onDismissRequest = { picking = false },
            // The date can be typed too.
            modifier = Modifier.tapClearsFocus(),
            confirmButton = {
                TextButton(enabled = state.selectedDateMillis != null, onClick = {
                    state.selectedDateMillis?.let { change(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate()) }
                    picking = false
                }) { Text(t("common.done")) }
            },
            dismissButton = { TextButton({ picking = false }) { Text(t("common.cancel")) } },
        ) { DatePicker(state) }
    }
}

/** A time of day in a form: a [PickerField] that opens the 24-hour clock. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TimeField(label: String, time: LocalTime, modifier: Modifier = Modifier, enabled: Boolean = true, change: (LocalTime) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    PickerField(label, "%02d:%02d".format(time.hour, time.minute), modifier, enabled) { picking = true }
    if (picking) {
        val state = rememberTimePickerState(time.hour, time.minute, is24Hour = true)
        AlertDialog(
            onDismissRequest = { picking = false },
            text = { TimePicker(state) },
            confirmButton = {
                TextButton({
                    change(LocalTime.of(state.hour, state.minute))
                    picking = false
                }) { Text(t("common.done")) }
            },
            dismissButton = { TextButton({ picking = false }) { Text(t("common.cancel")) } },
        )
    }
}

/** One of many or long choices in a form: a [PickerField] that opens their
 * menu. A few short ones sit side by side (`Choices`). [hint] stands in the
 * field while nothing is chosen. */
@Composable
internal fun <T> MenuField(
    label: String,
    options: List<Pair<T, String>>,
    selected: T,
    enabled: Boolean = true,
    hint: String? = null,
    choose: (T) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val chosen = options.firstOrNull { it.first == selected }?.second
    Box {
        PickerField(
            label, chosen ?: hint.orEmpty(), Modifier.fillMaxWidth(), enabled,
            role = Role.DropdownList,
            trailingIcon = { Icon(Icons.Rounded.ArrowDropDown, null) },
        ) { open = true }
        DropdownMenu(open, { open = false }) {
            options.forEach { (value, text) ->
                DropdownMenuItem(
                    text = { Text(text) },
                    trailingIcon = { if (value == selected) Icon(Icons.Rounded.Check, null, tint = Theme.colors.accent) },
                    onClick = { open = false; choose(value) },
                )
            }
        }
    }
}
