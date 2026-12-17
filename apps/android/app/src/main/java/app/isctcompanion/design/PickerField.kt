package app.isctcompanion.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import java.time.LocalTime

/** A value picked elsewhere (a date, a time, a course), drawn as an outlined
 * field with its label like the typed ones beside it, so it reads as part of
 * the form; a tap anywhere on it calls [pick]. */
@Composable
internal fun PickerField(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    dropdown: Boolean = false,
    enabled: Boolean = true,
    pick: () -> Unit,
) {
    Box(modifier) {
        OutlinedTextField(
            value, {}, readOnly = true, singleLine = true, enabled = enabled,
            label = { Text(label) },
            trailingIcon = if (dropdown) ({ Icon(Icons.Rounded.ArrowDropDown, null) }) else null,
            modifier = Modifier.fillMaxWidth(),
        )
        // A read-only field still takes the tap for its cursor; this layer
        // takes it instead.
        Box(Modifier.matchParentSize().clickable(enabled = enabled, onClick = pick))
    }
}

/** A time of day in a form: a [PickerField] that opens the 24-hour clock. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TimeField(label: String, time: LocalTime, modifier: Modifier = Modifier, enabled: Boolean = true, change: (LocalTime) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    PickerField(label, "%02d:%02d".format(time.hour, time.minute), modifier, enabled = enabled) { picking = true }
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
