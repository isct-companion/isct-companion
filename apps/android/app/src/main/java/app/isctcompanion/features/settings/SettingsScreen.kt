package app.isctcompanion.features.settings

import androidx.compose.ui.graphics.vector.ImageVector
import app.isctcompanion.design.t
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import app.isctcompanion.LocalNavigator
import app.isctcompanion.design.Theme

/** 設定, the last tab: the desktop settings that apply on a phone, a row each
 * with its value, on about one screen; what takes more than one choice opens
 * a page. Planning, calendars, folders and developer settings stay on desktop,
 * and what one does rather than sets is a tool of Today. */
@Composable
fun SettingsScreen() {
    val navigator = LocalNavigator.current
    SettingsFrame(t("common.settings"), back = null) {
        RootPage { navigator.open(it) }
    }
}

@Composable
internal fun Page(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Theme.gutter).padding(bottom = Theme.space11),
        verticalArrangement = Arrangement.spacedBy(Theme.space4),
        content = content,
    )
}

/** An action row; with an icon it reads as a settings row, as on iOS. */
@Composable
internal fun ActionRow(title: String, icon: ImageVector? = null, enabled: Boolean = true, detail: String? = null, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = onClick).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        icon?.let { SettingsIcon(it) }
        Text(
            title,
            color = when {
                !enabled -> Theme.colors.muted
                icon != null -> Theme.colors.ink
                else -> Theme.colors.accent
            },
            modifier = if (detail == null) Modifier.weight(1f) else Modifier,
        )
        detail?.let { RowValue(it) }
    }
}

/** A heading inside a card, with its settings icon. */
@Composable
internal fun IconHeading(title: String, icon: ImageVector, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.rowGap)) {
        SettingsIcon(icon)
        Text(title, color = Theme.colors.ink)
    }
}

@Composable
internal fun Footer(text: String, color: Color = Theme.colors.muted) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.padding(horizontal = Theme.space8))
}
