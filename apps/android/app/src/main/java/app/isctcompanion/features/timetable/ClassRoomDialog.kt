package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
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
import app.isctcompanion.core.ClassRoom
import app.isctcompanion.core.Occurrence
import app.isctcompanion.design.Choices
import app.isctcompanion.design.ConflictLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.roomChangedText
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import kotlinx.coroutines.launch

/** The room of one class, every week or this once, as Core's `ClassRoom` has
 * it. An empty room follows the school, or the weekly room. */
@Composable
internal fun ClassRoomDialog(block: Occurrence, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var form by remember { mutableStateOf<ClassRoom?>(null) }
    var room by remember { mutableStateOf("") }
    var once by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(block.key) {
        val answer = model.classRoom(block.key) ?: return@LaunchedEffect dismiss()
        room = answer.room
        once = answer.once
        form = answer
    }
    val shown = form ?: return
    val conflict = shown.conflict
    fun save(room: String, everyWeek: Boolean) {
        busy = true
        scope.launch {
            val saved = model.setClassRoom(block.key, room, everyWeek)
            busy = false
            if (saved) dismiss()
        }
    }
    AlertDialog(
        // Not while saving: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t("timetable.changeRoom")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                if (conflict != null) {
                    ConflictLabel(roomChangedText(conflict))
                } else {
                    OutlinedTextField(
                        room, { room = it }, enabled = !busy, singleLine = true,
                        label = { Text(t("common.room")) },
                        supportingText = shown.schoolRoom?.let { { Text(t("exam.sourceValue", "value" to it)) } },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (shown.everyWeek) {
                        Choices(
                            listOf("everyWeek" to t("timetable.everyWeek"), "once" to t("timetable.thisLessonOnly")),
                            if (once) "once" else "everyWeek",
                        ) { once = it == "once" }
                    }
                }
            }
        },
        confirmButton = {
            if (conflict != null) {
                TextButton(enabled = !busy, onClick = { save("", true) }) { Text(t("exam.usePublished")) }
            } else {
                TextButton(enabled = !busy, onClick = { save(room, !once) }) { Text(t("common.save")) }
            }
        },
        dismissButton = {
            if (conflict != null) {
                TextButton(enabled = !busy, onClick = { save(shown.room, true) }) { Text(t("exam.keepMine")) }
            } else {
                TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) }
            }
        },
    )
}
