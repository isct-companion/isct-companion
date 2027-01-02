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

/** 設定, the last tab: the desktop settings sections that apply on a phone —
 * school accounts, reminders, study profile, data updates, language and
 * reset. A group with more than two controls gets a page. Planning,
 * calendars, folders and developer settings stay on desktop. */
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
        icon?.let { SettingsIcon(it, Theme.colors.muted) }
        Text(
            title,
            color = when {
                !enabled -> Theme.colors.muted
                icon != null -> Theme.colors.ink
                else -> Theme.colors.accent
            },
            modifier = Modifier.weight(1f),
        )
        detail?.let { Text(it, color = Theme.colors.muted) }
    }
}

/** A heading inside a card, with its settings icon. */
@Composable
internal fun IconHeading(title: String, icon: ImageVector, tint: Color, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
        SettingsIcon(icon, tint)
        Text(title, color = Theme.colors.ink)
    }
}

@Composable
internal fun Footer(text: String, color: Color = Theme.colors.muted) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.padding(horizontal = Theme.space8))
}
