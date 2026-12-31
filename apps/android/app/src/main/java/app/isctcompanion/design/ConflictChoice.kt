package app.isctcompanion.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier

/** The person's value beside the published one, and the two ways to settle
 * it. What holds this saves the choice, and is [busy] as a whole meanwhile. */
@Composable
internal fun ConflictChoice(
    label: String,
    mine: String,
    published: String,
    busy: Boolean,
    onKeep: () -> Unit,
    onFollow: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(label, style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
        Text(t("exam.yourEditValue", "value" to mine))
        Text(t("sessionReview.now", "value" to published))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Theme.space2, Alignment.End)) {
            TextButton(enabled = !busy, onClick = onKeep) { Text(t("exam.keepMine")) }
            TextButton(enabled = !busy, onClick = onFollow) { Text(t("exam.usePublished")) }
        }
    }
}
