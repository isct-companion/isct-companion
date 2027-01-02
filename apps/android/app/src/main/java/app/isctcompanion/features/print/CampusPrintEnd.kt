package app.isctcompanion.features.print

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusPrintProgress
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

@Composable
internal fun ColumnScope.SendingView(title: String, onClose: () -> Unit) {
    Column(
        Modifier
            .weight(1f)
            .padding(horizontal = Theme.gutter),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        PrintCard {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 3.dp, color = Theme.colors.accent)
                Text(t("campusPrint.window.sending"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
            }
            Text(title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Text(
            t("campusPrint.screen.leaveNote"),
            modifier = Modifier.padding(horizontal = Theme.space2),
            style = MaterialTheme.typography.bodySmall,
            color = Theme.colors.muted,
        )
    }
    BottomBar(summary = "") {
        ActionButton(t("campusPrint.screen.inBackground"), onClose, Modifier.fillMaxWidth(), ButtonLevel.Secondary)
    }
}

@Composable
internal fun ColumnScope.EndedView(ended: CampusPrintProgress.Ended, onClose: () -> Unit, onAgain: (() -> Unit)?) {
    Column(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = Theme.space10, vertical = Theme.space11),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Theme.space8),
    ) {
        Box(
            Modifier
                .size(88.dp)
                .clip(CircleShape)
                .background(if (ended.report.printed) Theme.colors.okSoft else Theme.colors.warnSoft),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (ended.report.printed) Icons.Rounded.Check else Icons.Rounded.ErrorOutline,
                contentDescription = null,
                tint = if (ended.report.printed) Theme.colors.ok else Theme.colors.warn,
                modifier = Modifier.size(44.dp),
            )
        }
        Text(text(ended.report.message), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Theme.colors.ink, textAlign = TextAlign.Center)
        Text(ended.title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    BottomBar(summary = "", plain = true) {
        ActionButton(t("common.done"), onClose, Modifier.fillMaxWidth())
        onAgain?.let { ActionButton(t("campusPrint.screen.printAgain"), it, Modifier.fillMaxWidth(), ButtonLevel.Secondary) }
    }
}
