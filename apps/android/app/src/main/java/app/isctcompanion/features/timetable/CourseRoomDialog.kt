package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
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
import app.isctcompanion.core.RoomSlot
import app.isctcompanion.core.TimetableSave
import app.isctcompanion.core.setCourseRoom
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus
import kotlinx.coroutines.launch

internal class CourseRoomRequest(val courseId: String, val title: String, val slot: RoomSlot)

/** The room of one weekly class, for when the school's is wrong or late: one
 * change holds for that class all quarter. */
@Composable
internal fun CourseRoomDialog(request: CourseRoomRequest, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val school = request.slot.schoolRoom
    var room by remember { mutableStateOf(request.slot.room) }
    var busy by remember { mutableStateOf(false) }
    var gone by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    if (gone) return DeletedElsewhere(dismiss)
    AlertDialog(
        // Not while saving: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t("timetable.changeRoom")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
                failure?.let { Text(it, color = Theme.colors.danger) }
                Text(request.title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
                OutlinedTextField(
                    room, { room = it }, enabled = !busy, singleLine = true,
                    label = { Text(t("common.room")) },
                    placeholder = { Text(school) },
                    modifier = Modifier.fillMaxWidth(),
                )
                if (school.isNotEmpty() && room != school) {
                    TextButton(enabled = !busy, onClick = { room = school }) { Text(t("courses.useSchoolRoom", "room" to school)) }
                }
                Text(t("timetable.roomForTheQuarter"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            }
        },
        confirmButton = {
            TextButton(enabled = !busy, onClick = {
                if (room == request.slot.room) return@TextButton dismiss()
                busy = true
                scope.launch {
                    val save = model.setCourseRoom(request.courseId, request.slot, room)
                    busy = false
                    when (save) {
                        TimetableSave.Saved -> dismiss()
                        TimetableSave.Gone -> gone = true
                        is TimetableSave.Failed -> failure = save.reason
                    }
                }
            }) { Text(t("common.save")) }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) } },
    )
}
