package app.isctcompanion.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.AnnouncementSeverity
import app.isctcompanion.core.AnnouncementView

@Composable
fun NoticeBanner(
    color: Color,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(Theme.radiusSurface))
            .background(color).padding(Theme.space7),
        verticalArrangement = Arrangement.spacedBy(Theme.space3),
    ) { content() }
}

@Composable
fun NoticeBanner(text: String, color: Color, modifier: Modifier = Modifier, actions: @Composable () -> Unit = {}) {
    NoticeBanner(color, modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
            actions()
        }
    }
}

@Composable
fun AnnouncementBanners(items: List<AnnouncementView>, dismiss: (String) -> Unit) {
    val first = items.firstOrNull() ?: return
    AnnouncementBanner(first, dismiss)
    if (items.size > 1) {
        InlineDisclosure(t("announcements.more", "count" to items.size - 1)) {
            items.drop(1).forEach { AnnouncementBanner(it, dismiss) }
        }
    }
}

/** One alert: the severity's tint and icon leading, the bold title with the
 * body below, the link, and the close button at the far right when Core
 * says it may be closed. */
@Composable
private fun AnnouncementBanner(item: AnnouncementView, dismiss: (String) -> Unit) {
    val uriHandler = LocalUriHandler.current
    val (tint, soft, icon) = when (item.severity) {
        AnnouncementSeverity.INFO -> Triple(Theme.colors.accent, Theme.colors.accentSoft, Icons.Rounded.Info)
        AnnouncementSeverity.WARNING -> Triple(Theme.colors.warn, Theme.colors.warnSoft, Icons.Rounded.Warning)
        AnnouncementSeverity.CRITICAL -> Triple(Theme.colors.danger, Theme.colors.dangerSoft, Icons.Rounded.Error)
    }
    NoticeBanner(soft) {
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space5)) {
            Icon(icon, contentDescription = null, tint = tint)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                Text(item.title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                Text(item.body, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
                item.action?.let { link ->
                    TextButton(onClick = { uriHandler.openUri(link.url) }, contentPadding = PaddingValues(0.dp)) { Text(link.label) }
                }
            }
            if (item.closable) {
                IconButton(onClick = { dismiss(item.id) }) {
                    Icon(Icons.Rounded.Close, t("common.close"), tint = Theme.colors.muted)
                }
            }
        }
    }
}
