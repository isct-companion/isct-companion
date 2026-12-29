package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import app.isctcompanion.core.Occurrence
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** The tapped session as rendered by the week, including past exams. */
internal data class TimetableExamDetails(
    val kind: String,
    val title: String,
    val date: String,
    val time: String,
    val room: String,
    val roomPlace: String?,
    val roomNote: String?,
    val sourceNote: String?,
) {
    val accessibilityText: String
        get() = listOfNotNull(kind, title, date, time, room, roomPlace, roomNote, sourceNote)
            .filter { it.isNotEmpty() }.joinToString(", ")
}

@Composable
internal fun examDetails(block: Occurrence): TimetableExamDetails = TimetableExamDetails(
    kind = t(if (block.quiz == true) "common.quiz" else "common.exam"),
    title = block.title,
    date = Format.dayTitle(block.date),
    time = "${block.startTime}–${block.endTime}",
    room = block.roomLabel,
    roomPlace = block.roomPlace,
    roomNote = block.usualRoom?.let { t("timetable.notTheUsualRoom", "room" to it) },
    sourceNote = if (block.sourceChanged == true) t("common.timetableChanged") else null,
)

@Composable
internal fun TimetableExamDialog(
    details: TimetableExamDetails,
    dismiss: () -> Unit,
    openReview: (() -> Unit)?,
    editExam: (() -> Unit)?,
    openCourse: (() -> Unit)?,
) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(details.title) },
        text = {
            Column(
                Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(Theme.space3),
            ) {
                Text(details.kind, style = MaterialTheme.typography.labelLarge)
                Text("${details.date} · ${details.time}")
                if (details.room.isNotEmpty()) {
                    Column {
                        Text(t("common.room"), style = MaterialTheme.typography.labelLarge)
                        Text(details.room)
                        details.roomPlace?.let {
                            Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                        }
                    }
                }
                details.roomNote?.let { Text(it, color = Theme.colors.warn) }
                details.sourceNote?.let { Text(it, color = Theme.colors.warn) }
                openReview?.let { TextButton(onClick = it) { Text(t("sessionReview.open")) } }
                editExam?.let { TextButton(onClick = it) { Text(t("exam.editExam")) } }
            }
        },
        confirmButton = {
            TextButton(onClick = openCourse ?: dismiss) {
                Text(t(if (openCourse == null) "common.close" else "common.openCourse"))
            }
        },
        dismissButton = openCourse?.let {
            { TextButton(onClick = dismiss) { Text(t("common.close")) } }
        },
    )
}
