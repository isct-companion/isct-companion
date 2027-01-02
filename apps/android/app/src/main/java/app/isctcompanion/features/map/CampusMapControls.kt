package app.isctcompanion.features.map

import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.layout.height
import androidx.compose.material.icons.rounded.GpsFixed
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.core.CampusMapScene
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** The control rail: MapLibre's compass heads it, then the stack's button and
 * the floors, which scroll within what the card and the position button
 * leave. */
@Composable
internal fun FloorRail(scene: CampusMapScene, send: (CampusMapIntent) -> Unit, modifier: Modifier = Modifier) {
    val haptics = LocalHapticFeedback.current
    Column(modifier.width(Control)) {
        StackButton(scene.stacked) { send(CampusMapIntent.Stack(!scene.stacked)) }
        Spacer(Modifier.height(ControlGap))
        LevelPicker(scene.levels, scene.levelId, scene.markedLevelId, Modifier.weight(1f, fill = false)) {
            if (it != scene.levelId) {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                send(CampusMapIntent.Level(it))
            }
        }
    }
}

/** The building's floors as a stack seen at an angle, and back. */
@Composable
private fun StackButton(stacked: Boolean, toggle: () -> Unit) {
    val label = t(if (stacked) "campusMap.stackOff" else "campusMap.stackOn")
    Box(
        Modifier
            .size(Control)
            .floating(RoundedCornerShape(Theme.radiusChip))
            .background(if (stacked) Theme.colors.accent else Color.Transparent)
            .clickable(role = Role.Button, onClick = toggle)
            .semantics {
                contentDescription = label
                this.selected = stacked
            },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            Icons.Rounded.Layers, null,
            tint = if (stacked) Theme.colors.accentInk else Theme.colors.ink,
            modifier = Modifier.size(20.dp),
        )
    }
}

/** Shows where the person is; on the card's top edge, riding along with it. */
@Composable
internal fun PositionButton(allowed: Boolean, modifier: Modifier = Modifier, locate: () -> Unit) {
    val spoken = t("campusMap.position")
    Box(
        modifier
            .size(Control)
            .floating(CircleShape)
            .clickable(role = Role.Button, onClick = locate)
            .semantics { contentDescription = spoken },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            Icons.Rounded.GpsFixed, null,
            tint = if (allowed) Theme.colors.accent else Theme.colors.ink,
            modifier = Modifier.size(20.dp),
        )
    }
}

@Composable
internal fun MapAttribution(names: List<String>, modifier: Modifier = Modifier) {
    Text(
        names.joinToString(" · "),
        style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted,
        modifier = modifier
            .floating(CircleShape, elevation = 2)
            .padding(horizontal = Theme.space4, vertical = Theme.space1),
    )
}

/** The way out, the search bar, and its results while typing. */
@Composable
internal fun SearchPanel(
    map: CampusMapState,
    interaction: MutableInteractionSource,
    searching: Boolean,
    endSearch: () -> Unit,
    resultsHeight: Dp,
    modifier: Modifier = Modifier,
) {
    val navigator = LocalNavigator.current
    Column(modifier, verticalArrangement = Arrangement.spacedBy(ControlGap)) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(ControlGap),
        ) {
            Box(
                Modifier
                    .size(Control)
                    .floating(CircleShape)
                    .clickable(onClickLabel = t("common.close"), role = Role.Button) { navigator.back() },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.Close, t("common.close"), tint = Theme.colors.ink)
            }
            SearchBar(map.search, interaction, enabled = map.scene != null, Modifier.weight(1f))
            // On the same surface as the bar: bare text over the map does not read.
            if (searching) {
                TextButton(onClick = endSearch, modifier = Modifier.height(Control).floating(CircleShape)) {
                    Text(t("common.cancel"))
                }
            }
        }
        val answer = map.answer
        if (searching && answer != null) {
            Box(
                Modifier.fillMaxWidth().heightIn(max = resultsHeight)
                    .floating(RoundedCornerShape(Theme.radiusPanel), elevation = 8),
            ) {
                // The result list scrolls itself.
                // A second tap on a result only selects it again.
                Results(map.query, answer) { place ->
                    answer.getOrNull()?.let { map.select(it, place) }
                    endSearch()
                }
            }
        }
    }
}
