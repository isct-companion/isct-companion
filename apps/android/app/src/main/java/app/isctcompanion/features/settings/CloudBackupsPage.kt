package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.CloudHistoryEntry
import app.isctcompanion.core.RestorePreview
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

private class Offer(val id: String, val title: String, val preview: RestorePreview)

/** 云端备份: the versions the clouds keep, newest first, to restore one. Core
 * merges the clouds' copies and thins them (cloud_sync::history). */
@Composable
internal fun CloudBackupsPage() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    // The version being compared with this device.
    var comparing by remember { mutableStateOf<String?>(null) }
    // The compared version, for the person to restore or leave.
    var offer by remember { mutableStateOf<Offer?>(null) }
    val state = model.backup.state
    LaunchedEffect(Unit) { model.backup.refresh() }
    fun run(work: suspend () -> Unit) {
        scope.launch {
            busy = true
            try {
                work()
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                model.notices.show(AppModel.describe(error))
            } finally {
                busy = false
                comparing = null
            }
        }
    }
    // Shows what would change before anything does.
    fun compare(version: CloudHistoryEntry) = run {
        comparing = version.id
        val preview = model.backup.previewRestore(version.id) ?: return@run
        val title = t("restorePreview.title", "date" to Format.due(version.savedAt))
        val changes = preview.changes
        if (changes.returned.isEmpty() && changes.changed.isEmpty() && changes.removed.isEmpty()) {
            model.notices.inform(title, t("restorePreview.same"), t("restorePreview.close"))
        } else {
            offer = Offer(version.id, title, preview)
        }
    }
    offer?.let { shown ->
        RestoreDiffDialog(shown.title, shown.preview, dismiss = { offer = null }) {
            offer = null
            run {
                model.backup.restore(shown.id)
                model.notices.show(t("settings.backup.restoredTheEarlierVersion"))
            }
        }
    }

    Page {
        val history = state?.history.orEmpty()
        if (history.isNotEmpty()) {
            Card {
                history.forEachIndexed { index, version ->
                    if (index > 0) RowDivider(inset = Theme.rowX)
                    // Core refuses a restore while a transfer is unfinished.
                    VersionRow(version, comparing == version.id, enabled = !busy && state?.syncing != true) { compare(version) }
                }
            }
        }
        Footer(t("settings.backup.historyKeepsRecentDailyWeekly"))
    }
}

@Composable
private fun VersionRow(version: CloudHistoryEntry, comparing: Boolean, enabled: Boolean, onRestore: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth().padding(start = Theme.rowX, end = Theme.space2, top = Theme.space2, bottom = Theme.space2),
    ) {
        Column(Modifier.weight(1f)) {
            Text(Format.due(version.savedAt), color = Theme.colors.ink)
            Text(
                (listOf(version.device) + version.providers.map(::providerName)).joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = Theme.colors.muted,
            )
        }
        TextButton(onClick = onRestore, enabled = enabled) {
            Text(t(if (comparing) "restorePreview.comparing" else "common.restore"))
        }
    }
}
