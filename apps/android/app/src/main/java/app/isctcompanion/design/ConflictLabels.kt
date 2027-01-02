package app.isctcompanion.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.RoomConflict
import app.isctcompanion.core.ExamConflict

/** Core's `ExamConflict` on an exam row: the published exam changed after the
 * user corrected it, or left the timetable. Resolving it stays on desktop. */
@Composable
fun ExamConflictLabel(conflict: ExamConflict) =
    ConflictLabel(if (conflict.removed) t("exam.noLongerInThePublished") else t("common.timetableChanged"), maxLines = 1)

/** The school changed something after the person set their own. */
@Composable
fun ConflictLabel(text: String, maxLines: Int = Int.MAX_VALUE) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Icon(Icons.Rounded.ErrorOutline, null, tint = Theme.colors.warn, modifier = Modifier.size(14.dp))
        Text(
            text, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = Theme.colors.warn,
            maxLines = maxLines, overflow = TextOverflow.Ellipsis,
        )
    }
}

fun roomChangedText(conflict: RoomConflict): String =
    t("courses.roomChangedBySchool", "room" to conflict.room, "school" to conflict.schoolRoom)
