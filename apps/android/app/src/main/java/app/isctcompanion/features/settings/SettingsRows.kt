package app.isctcompanion.features.settings

import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.layout.RowScope
import app.isctcompanion.design.RowChevron
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.isctcompanion.design.Theme
import androidx.compose.material3.Switch

/** A setting with a switch and optional supporting text. */
@Composable
internal fun SwitchRow(
    title: String,
    checked: Boolean,
    detail: String? = null,
    enabled: Boolean = true,
    detailColor: Color = Theme.colors.muted,
    compact: Boolean = true,
    onChange: (Boolean) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = if (compact) Arrangement.Start else Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = if (compact) 8.dp else Theme.rowY),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, color = Theme.colors.ink)
            detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = detailColor) }
        }
        Switch(checked, onChange, enabled = enabled)
    }
}

/** A labelled choice that opens a menu of `options`, the Form picker row. */
@Composable
internal fun <T> PickerRow(
    title: String,
    selected: T,
    options: List<Pair<T, String>>,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    choose: (T) -> Unit,
) {
    var menu by remember(enabled) { mutableStateOf(false) }
    Box {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
            modifier = Modifier.fillMaxWidth().clickable(enabled = enabled) { menu = true }.padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        ) {
            icon?.let { SettingsIcon(it) }
            Text(title, color = Theme.colors.ink)
            RowValue(options.firstOrNull { it.first == selected }?.second.orEmpty())
            Icon(Icons.Rounded.UnfoldMore, null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, modifier = Modifier.align(Alignment.TopEnd)) {
            for ((value, label) in options) {
                DropdownMenuItem(
                    text = { Text(label) },
                    trailingIcon = { if (value == selected) Icon(Icons.Rounded.Check, null, tint = Theme.colors.accent) },
                    enabled = enabled,
                    onClick = {
                        menu = false
                        if (value != selected) choose(value)
                    },
                )
            }
        }
    }
}

/** A settings row's icon: one quiet colour for all, so the words and values
 * lead; only what deletes takes another. */
@Composable
internal fun SettingsIcon(icon: ImageVector, tint: Color = Theme.colors.muted) {
    Icon(icon, null, tint = tint, modifier = Modifier.size(SETTINGS_ICON))
}

private val SETTINGS_ICON = 22.dp

/** Where a divider starts under a row with a settings icon: at its text. */
internal val ICON_ROW_INSET = Theme.rowX + SETTINGS_ICON + Theme.rowGap

/** A row's current value, at its end, in the room its title leaves. */
@Composable
internal fun RowScope.RowValue(text: String, color: Color = Theme.colors.muted) {
    Text(
        text, style = MaterialTheme.typography.bodyMedium, color = color, textAlign = TextAlign.End,
        maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
    )
}

/** A row that opens a page: title, its current value, a chevron. A [detail]
 * is a sentence and stands under the title. */
@Composable
internal fun NavRow(
    title: String,
    detail: String? = null,
    icon: ImageVector? = null,
    value: String? = null,
    /** The value is a problem to see to. */
    alert: Boolean = false,
    danger: Boolean = false,
    onClick: () -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        icon?.let { SettingsIcon(it, if (danger) Theme.colors.danger else Theme.colors.muted) }
        Column(if (value == null) Modifier.weight(1f) else Modifier) {
            Text(title, color = if (danger) Theme.colors.danger else Theme.colors.ink)
            detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted) }
        }
        value?.let { RowValue(it, if (alert) Theme.colors.danger else Theme.colors.muted) }
        RowChevron()
    }
}
