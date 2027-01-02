package app.isctcompanion.features.today

import app.isctcompanion.LocalModel
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.heightIn
import app.isctcompanion.design.RowDivider
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.material3.TextButton
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.rounded.Close
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.FiberNew
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.AnnouncementSeverity
import app.isctcompanion.core.AnnouncementView
import app.isctcompanion.core.RecentItem
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

/** One line that says what there is and how much of it. Opened, the same card
 * goes on below it with the rest, so the two read as one. */
@Composable
private fun Strip(
    icon: ImageVector,
    label: String,
    first: String,
    count: Int,
    tint: Color,
    fill: Color,
    startsOpen: Boolean = false,
    /** Beside the name while it is open, in place of the count. */
    action: (@Composable () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    var open by rememberSaveable { mutableStateOf(startsOpen) }
    val toggle = { open = !open }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Theme.radiusSurface)).background(Theme.colors.surface)) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.space4),
            modifier = Modifier
                .fillMaxWidth()
                .background(fill)
                .clickable(onClick = toggle)
                .semantics { if (open) collapse { toggle(); true } else expand { toggle(); true } }
                .heightIn(min = 44.dp)
                .padding(horizontal = Theme.rowX),
        ) {
            Icon(icon, label, tint = tint, modifier = Modifier.size(20.dp))
            // Opened, the rows say it themselves; the line names them.
            Text(
                if (open) label else first, style = MaterialTheme.typography.bodyMedium,
                fontWeight = if (open) FontWeight.SemiBold else null, color = Theme.colors.ink,
                maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
            )
            if (open && action != null) {
                action()
            } else if (count > 1) {
                Text("$count", style = MaterialTheme.typography.labelLarge.tabular(), fontWeight = FontWeight.SemiBold, color = tint)
            }
            Icon(if (open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null, tint = Theme.colors.muted, modifier = Modifier.size(20.dp))
        }
        AnimatedVisibility(open) { Column { content() } }
    }
}

/** The announcements on one line, coloured by the gravest; a critical one
 * starts open. */
@Composable
internal fun AnnouncementStrip(items: List<AnnouncementView>, dismiss: (String) -> Unit) {
    val first = items.firstOrNull() ?: return
    val gravest = items.maxOf { it.severity }
    val (tint, fill) = severityColors(gravest)
    Strip(
        Icons.Rounded.Campaign, t("lms.announcement"), first.title, items.size, tint, fill,
        startsOpen = gravest == AnnouncementSeverity.CRITICAL,
    ) {
        items.forEachIndexed { index, item ->
            if (index > 0) RowDivider(inset = Theme.rowX)
            AnnouncementRow(item, dismiss)
        }
    }
}

@Composable
private fun severityColors(severity: AnnouncementSeverity): Pair<Color, Color> = with(Theme.colors) {
    when (severity) {
        AnnouncementSeverity.INFO -> accent to accentSoft
        AnnouncementSeverity.WARNING -> warn to warnSoft
        AnnouncementSeverity.CRITICAL -> danger to dangerSoft
    }
}

/** One announcement whole: its title in its severity's colour, its text and
 * link, and the close button when Core says it may be closed. */
@Composable
private fun AnnouncementRow(item: AnnouncementView, dismiss: (String) -> Unit) {
    val uriHandler = LocalUriHandler.current
    Row(Modifier.padding(start = Theme.rowX, end = Theme.space2, top = Theme.space5, bottom = Theme.space5)) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Text(
                item.title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold,
                color = severityColors(item.severity).first,
            )
            Text(item.body, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
            item.action?.let { link ->
                Text(
                    link.label, style = MaterialTheme.typography.labelLarge, color = Theme.colors.accent,
                    modifier = Modifier.clickable(role = Role.Button) { uriHandler.openUri(link.url) }.padding(vertical = Theme.space4),
                )
            }
        }
        if (item.closable) {
            IconButton(onClick = { dismiss(item.id) }) {
                Icon(Icons.Rounded.Close, t("common.close"), tint = Theme.colors.muted)
            }
        }
    }
}

/** New grades and materials on one line, the newest first. */
@Composable
internal fun RecentStrip(recent: List<RecentItem>, more: List<RecentItem>) {
    val model = LocalModel.current
    val first = recent.firstOrNull() ?: return
    val title = when (first) {
        is RecentItem.Grade -> listOfNotNull(first.v1.title, first.v1.grade).joinToString(" · ")
        is RecentItem.Material -> first.v1.title
    }
    Strip(
        Icons.Rounded.FiberNew, t("today.new"), title, recent.size + more.size, Theme.colors.accent, Theme.colors.surface,
        action = { TextButton(onClick = { model.courses.markAllRecentSeen() }) { Text(t("today.markAllAsRead")) } },
    ) { RecentFeed(recent + more) }
}
