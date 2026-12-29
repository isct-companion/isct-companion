package app.isctcompanion.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import app.isctcompanion.core.AppModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** The person's value beside the published one, and the two ways to settle
 * it. The caller saves the choice and closes what holds this once it is
 * stored; a choice that fails says why here. */
@Composable
internal fun ConflictChoice(
    label: String,
    mine: String,
    published: String,
    onKeep: suspend () -> Unit,
    onFollow: suspend () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    fun run(settle: suspend () -> Unit) {
        if (busy) return
        busy = true
        problem = null
        scope.launch {
            try {
                settle()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                problem = AppModel.describe(error)
            } finally {
                busy = false
            }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(label, style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
        Text(t("exam.yourEditValue", "value" to mine))
        Text(t("sessionReview.now", "value" to published))
        problem?.let { Text(it, color = Theme.colors.danger) }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Theme.space2, Alignment.End)) {
            TextButton(enabled = !busy, onClick = { run(onKeep) }) { Text(t("exam.keepMine")) }
            TextButton(enabled = !busy, onClick = { run(onFollow) }) { Text(t("exam.usePublished")) }
        }
    }
}
