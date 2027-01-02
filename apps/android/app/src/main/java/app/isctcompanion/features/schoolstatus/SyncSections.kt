package app.isctcompanion.features.schoolstatus

import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.DataState
import app.isctcompanion.core.RunView
import app.isctcompanion.core.SourceView
import app.isctcompanion.core.SyncPriority
import app.isctcompanion.core.RetryPlan

/** Sources with their last update, then the runs underway, for the sheet and
 * データ更新. */
@Composable
fun ColumnScope.SyncSections() {
    val snapshot = LocalModel.current.sync.snapshot ?: return
    if (snapshot.sources.isNotEmpty()) {
        SectionLabel(t("syncStatus.lastUpdated"))
        Card {
            snapshot.sources.forEachIndexed { index, source ->
                if (index > 0) RowDivider(inset = Theme.rowX)
                SourceRow(source)
            }
        }
    }
    if (snapshot.resetting || snapshot.runs.isNotEmpty()) {
        Card(Modifier.padding(top = Theme.space4)) {
            if (snapshot.resetting) {
                Row(Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalAlignment = Alignment.CenterVertically) {
                    Text(t("syncStatus.resetting"), color = Theme.colors.ink, modifier = Modifier.weight(1f))
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                }
            }
            snapshot.runs.forEachIndexed { index, run ->
                if (index > 0 || snapshot.resetting) RowDivider(inset = Theme.rowX)
                RunRow(run)
            }
        }
    }
}

/** One source and Core's one status for it (`SourceView.status`). */
@Composable
private fun SourceRow(source: SourceView) {
    val name = sourceName(source.source)
    val state = source.status.state
    val text = dataStatusText(source.status, name)
    Column(Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(name, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink, modifier = Modifier.weight(1f))
            if (state is DataState.Checking) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
        }
        when (state) {
            is DataState.Failed -> FailureLine(text, source.retry)
            is DataState.Maintenance, is DataState.NeedsYou -> Small(text, Theme.colors.warn)
            else -> Small(text)
        }
    }
}

/** One run: a bar only when Core knows its total, a spinner otherwise. */
@Composable
private fun RunRow(run: RunView) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        val total = run.total
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label(run.label), color = Theme.colors.ink, modifier = Modifier.weight(1f))
            if (total != null) {
                Small("${run.done}/$total")
            } else if (run.held == null && run.failure == null) {
                CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            }
        }
        if (total != null && run.failure == null) {
            val fraction = minOf(run.done.toLong(), total.toLong()).toFloat() / maxOf(total.toLong(), 1L)
            LinearProgressIndicator(
                progress = { fraction }, modifier = Modifier.fillMaxWidth(),
                color = if (run.priority == SyncPriority.BACKGROUND) Theme.colors.muted else Theme.colors.accent,
            )
        }
        run.current?.let { Small(label(it)) }
        val failure = run.failure
        val held = run.held
        if (failure != null) {
            FailureLine(failureText(failure, dataset(run.dataset)), run.retry)
            // Core's diagnostic text, selectable to quote in a report.
            failure.detail?.let { SelectionContainer { Small(it) } }
        } else if (held != null) {
            Small(heldText(held))
        }
    }
}

@Composable
private fun FailureLine(text: String, retry: RetryPlan?) {
    val model = LocalModel.current
    Row(verticalAlignment = Alignment.CenterVertically) {
        Small(text, Theme.colors.danger, Modifier.weight(1f))
        if (retry != null) {
            TextButton(onClick = { model.sync.retry(retry) }) { Text(t("common.retry"), fontWeight = FontWeight.SemiBold) }
        }
    }
}

@Composable
private fun Small(text: String, color: androidx.compose.ui.graphics.Color = Theme.colors.muted, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = modifier)
}
