package app.isctcompanion.design

import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** Text style with tabular figures, for times and countdowns. */
@Composable
fun BackButton(onBack: () -> Unit) {
    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("common.back")) }
}

/** One choice of a few, side by side. A label that wraps (「每周五 第 5–6 节」)
 * makes the whole row taller, so every segment keeps the row's outline. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun <T> Choices(options: List<Pair<T, String>>, selected: T, choose: (T) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { if (value != selected) choose(value) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
                modifier = Modifier.fillMaxHeight(),
            ) { Text(label, textAlign = TextAlign.Center) }
        }
    }
}

/** A button's level (slotledger `approach/button-hierarchy`). */
enum class ButtonLevel {
    /** Accent fill: at most one on a screen. */
    Primary,
    /** Accent-soft fill, such as 今日 on the timetable. */
    Secondary,
    /** Accent text alone. */
    Text,
}

/** Buttons side by side when each fits at its own width; otherwise one per
 * line, each as wide as the space, as iOS's `ViewThatFits` picks between an
 * `HStack` and a `VStack`. Compose has no fit-or-stack layout (`FlowRow`
 * leaves a wrapped button at its own width), so this measures them itself. */
@Composable
fun RowOrStack(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val spacing = Theme.space4
    Layout(content, modifier) { measurables, constraints ->
        val gap = spacing.roundToPx()
        val gaps = gap * (measurables.size - 1).coerceAtLeast(0)
        val natural = measurables.sumOf { it.maxIntrinsicWidth(constraints.maxHeight) }
        if (natural + gaps <= constraints.maxWidth) {
            val buttons = measurables.map { it.measure(constraints.copy(minWidth = 0, minHeight = 0)) }
            val height = buttons.maxOfOrNull { it.height } ?: 0
            layout(buttons.sumOf { it.width } + gaps, height) {
                var x = 0
                buttons.forEach {
                    it.placeRelative(x, (height - it.height) / 2)
                    x += it.width + gap
                }
            }
        } else {
            val width = constraints.maxWidth
            val buttons = measurables.map { it.measure(constraints.copy(minWidth = width, minHeight = 0)) }
            layout(width, buttons.sumOf { it.height } + gaps) {
                var y = 0
                buttons.forEach {
                    it.placeRelative(0, y)
                    y += it.height + gap
                }
            }
        }
    }
}

/** The app's capsule button. [danger] puts the danger role in the accent's
 * place for a destructive action. [onClickLabel] says what a tap does when
 * the title is a value (the shown week), so TalkBack reads both. */
@Composable
fun ActionButton(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    level: ButtonLevel = ButtonLevel.Primary,
    icon: ImageVector? = null,
    danger: Boolean = false,
    enabled: Boolean = true,
    maxLines: Int = 1,
    onClickLabel: String? = null,
) {
    val colors = Theme.colors
    val role = if (danger) colors.danger else colors.accent
    val (fill, ink) = when (level) {
        ButtonLevel.Primary -> role to (if (danger) colors.surface else colors.accentInk)
        ButtonLevel.Secondary -> (if (danger) colors.dangerSoft else colors.accentSoft) to role
        ButtonLevel.Text -> Color.Transparent to role
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space3, Alignment.CenterHorizontally),
        modifier = modifier
            .clip(CircleShape)
            .background(fill)
            .clickable(enabled = enabled, onClickLabel = onClickLabel, onClick = onClick)
            .padding(horizontal = Theme.space8, vertical = Theme.space5)
            .alpha(if (enabled) 1f else 0.35f),
    ) {
        icon?.let { Icon(it, null, tint = ink, modifier = Modifier.size(18.dp)) }
        Text(title, color = ink, fontWeight = FontWeight.SemiBold, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
    }
}
