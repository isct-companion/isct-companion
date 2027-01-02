package app.isctcompanion.features.today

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
import app.isctcompanion.design.AnnouncementBanners
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

/** One line that says what there is and how much of it; the rest folds out
 * under it. */
@Composable
private fun Strip(
    icon: ImageVector,
    label: String,
    first: String,
    count: Int,
    tint: Color,
    fill: Color,
    startsOpen: Boolean = false,
    content: @Composable () -> Unit,
) {
    var open by rememberSaveable { mutableStateOf(startsOpen) }
    val toggle = { open = !open }
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.space4),
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Theme.radiusSurface))
                .background(fill)
                .clickable(onClick = toggle)
                .semantics { if (open) collapse { toggle(); true } else expand { toggle(); true } }
                .padding(horizontal = Theme.rowX, vertical = Theme.space5),
        ) {
            Icon(icon, label, tint = tint, modifier = Modifier.size(20.dp))
            Text(
                first, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink,
                maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
            )
            if (count > 1) {
                Text("$count", style = MaterialTheme.typography.labelLarge.tabular(), fontWeight = FontWeight.SemiBold, color = tint)
            }
            Icon(if (open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null, tint = Theme.colors.muted, modifier = Modifier.size(20.dp))
        }
        AnimatedVisibility(open) { Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) { content() } }
    }
}

/** The announcements on one line, coloured by the gravest; a critical one
 * starts open. */
@Composable
internal fun AnnouncementStrip(items: List<AnnouncementView>, dismiss: (String) -> Unit) {
    val first = items.firstOrNull() ?: return
    val colors = Theme.colors
    val gravest = items.maxOf { it.severity }
    val (tint, fill) = when (gravest) {
        AnnouncementSeverity.INFO -> colors.accent to colors.accentSoft
        AnnouncementSeverity.WARNING -> colors.warn to colors.warnSoft
        AnnouncementSeverity.CRITICAL -> colors.danger to colors.dangerSoft
    }
    Strip(
        Icons.Rounded.Campaign, t("lms.announcement"), first.title, items.size, tint, fill,
        startsOpen = gravest == AnnouncementSeverity.CRITICAL,
    ) { AnnouncementBanners(items, dismiss) }
}

/** New grades and materials on one line, the newest first. */
@Composable
internal fun RecentStrip(recent: List<RecentItem>, more: List<RecentItem>) {
    val first = recent.firstOrNull() ?: return
    val title = when (first) {
        is RecentItem.Grade -> listOfNotNull(first.v1.title, first.v1.grade).joinToString(" · ")
        is RecentItem.Material -> first.v1.title
    }
    Strip(
        Icons.Rounded.FiberNew, t("today.new"), title, recent.size + more.size, Theme.colors.accent, Theme.colors.surface,
    ) {
        RecentLabel()
        RecentFeed(recent, more)
    }
}
