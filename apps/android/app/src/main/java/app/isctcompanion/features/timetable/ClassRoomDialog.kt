package app.isctcompanion.features.timetable

import androidx.compose.foundation.clickable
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
import app.isctcompanion.core.RoomScope
import app.isctcompanion.core.RoomSlot
import app.isctcompanion.design.Choices
import app.isctcompanion.design.ConflictLabel
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.roomChangedText
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import kotlinx.coroutines.launch

/** The room of one class, for the classes Core's `ClassRoom` offers. An
 * empty room follows the school, or the weekly room. */
@Composable
internal fun ClassRoomDialog(block: Occurrence, dismiss: () -> Unit) {
    val model = LocalModel.current
    val launcher = rememberCoroutineScope()
    var form by remember { mutableStateOf<ClassRoom?>(null) }
    var room by remember { mutableStateOf("") }
    var scope by remember { mutableStateOf(RoomScope.ONCE) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(block.key) {
        val answer = model.classRoom(block.key) ?: return@LaunchedEffect dismiss()
        room = answer.room
        scope = answer.scope
        form = answer
    }
    val shown = form ?: return
    val conflict = shown.conflict
    fun save(room: String, chosen: RoomScope) {
        busy = true
        launcher.launch {
            val saved = model.setClassRoom(block.key, room, chosen)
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
                        // The school's room goes into the field.
                        supportingText = shown.schoolRoom?.let { school ->
                            {
                                Text(
                                    t("exam.sourceValue", "value" to school), color = Theme.colors.accent,
                                    modifier = Modifier.clickable(enabled = !busy) { room = school },
                                )
                            }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (shown.scopes.size > 1) {
                        Choices(shown.scopes.map { it.name to scopeLabel(it, shown.slot) }, scope.name) {
                            scope = RoomScope.valueOf(it)
                        }
                    }
                }
            }
        },
        confirmButton = {
            if (conflict != null) {
                TextButton(enabled = !busy, onClick = { save("", RoomScope.SLOT) }) { Text(t("exam.usePublished")) }
            } else {
                TextButton(enabled = !busy, onClick = { save(room, scope) }) { Text(t("common.save")) }
            }
        },
        dismissButton = {
            if (conflict != null) {
                TextButton(enabled = !busy, onClick = { save(shown.room, RoomScope.SLOT) }) { Text(t("exam.keepMine")) }
            } else {
                TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) }
            }
        },
    )
}

/** `每次`, `每周五 第 7–8 节`, `仅这一次` */
private fun scopeLabel(scope: RoomScope, slot: RoomSlot?): String = when {
    scope == RoomScope.COURSE -> t("timetable.everyClass")
    scope == RoomScope.SLOT && slot != null -> t(
        "timetable.everyWeekAt",
        "day" to Format.weekday(slot.day.toInt() % 7),
        "time" to (Format.periods(slot.periods) ?: "${slot.startTime}–${slot.endTime}"),
    )
    else -> t("timetable.thisLessonOnly")
}
