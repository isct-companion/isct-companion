package app.isctcompanion.features.timetable

import app.isctcompanion.design.errorText
import androidx.compose.runtime.saveable.rememberSaveable
import kotlinx.coroutines.CancellationException
import app.isctcompanion.design.UnreadDialog
import app.isctcompanion.core.rememberCoreRead
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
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
    val reading = rememberCoreRead(block.key) { it.timetable.classRoom(block.key) }
    val form = reading.value
    when {
        form != null -> ClassRoomForm(block.key, form, dismiss)
        reading.failure != null -> UnreadDialog(t("timetable.changeRoom"), reading, dismiss)
    }
}

@Composable
private fun ClassRoomForm(key: String, shown: ClassRoom, dismiss: () -> Unit) {
    val model = LocalModel.current
    val launcher = rememberCoroutineScope()
    var room by rememberSaveable { mutableStateOf(shown.room) }
    var scope by rememberSaveable { mutableStateOf(shown.scope) }
    var busy by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val conflict = shown.conflict
    fun save(room: String, chosen: RoomScope) {
        busy = true
        failure = null
        launcher.launch {
            try {
                model.timetable.setClassRoom(key, room, chosen)
                dismiss()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                failure = errorText(error)
            } finally {
                busy = false
            }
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
                failure?.let { Text(it, color = Theme.colors.danger) }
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
