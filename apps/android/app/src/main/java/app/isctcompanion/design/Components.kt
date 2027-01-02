package app.isctcompanion.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.MaterialItem

/** Stays open when the person comes back from a page opened inside it. */
@Composable
fun InlineDisclosure(label: String, content: @Composable () -> Unit) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    TextButton(onClick = { expanded = !expanded }) {
        Text(if (expanded) t("common.showLess") else label)
    }
    if (expanded) content()
}

/** A card row that pushes a page ends in this, as iOS's `CardLink` does;
 * hero cards, which open as a whole, carry none. */
@Composable
fun RowChevron(modifier: Modifier = Modifier) {
    Icon(Icons.Rounded.ChevronRight, null, tint = Theme.colors.muted, modifier = modifier.size(18.dp))
}

/** A material listed outside its lesson (今日); Core opens it through the
 * course's folder Today names. */
@Composable
fun MaterialRow(item: MaterialItem) {
    val opening = rememberMaterialOpening()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = !opening.busy) { opening.open(item.courseId, item.url, item.title) }
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Icon(materialIcon(item.kind), null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(item.title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            item.sectionLabel?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 1)
            }
        }
        if (opening.busy) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
        } else if (item.addedToday) {
            Tag(t("common.addedToday"))
        }
    }
    opening.Banner()
}

/** An empty list or page: a muted system icon, one line, and at most one
 * action (slotledger `approach/loading-skeleton`). */
@Composable
fun EmptyState(icon: ImageVector, text: String, modifier: Modifier = Modifier, action: Pair<String, () -> Unit>? = null) {
    Column(
        modifier.fillMaxWidth().padding(vertical = Theme.space11, horizontal = Theme.gutter),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        Icon(icon, null, tint = Theme.colors.muted, modifier = Modifier.size(40.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, textAlign = TextAlign.Center)
        action?.let { (title, run) -> ActionButton(title, run, level = ButtonLevel.Secondary) }
    }
}

/** The muted row that folds a secondary part of a list open and shut, the
 * phone's counterpart of the desktop `FoldToggle`. TalkBack reads its state
 * from the expand or collapse action, as the desktop's `aria-expanded`. */
@Composable
fun FoldToggle(open: Boolean, label: String, onToggle: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onToggle)
            .semantics { if (open) collapse { onToggle(); true } else expand { onToggle(); true } }
            .padding(vertical = Theme.space4),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space2),
    ) {
        Icon(if (open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null, tint = Theme.colors.muted)
        Text(label, color = Theme.colors.muted)
    }
}
