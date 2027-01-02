package app.isctcompanion.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

internal val tabular = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum")

@Composable
fun androidx.compose.ui.text.TextStyle.tabular() = merge(tabular)

/** How a [Tag] is drawn (slotledger `approach/chip-variants`). */
enum class TagVariant {
    /** The role's soft fill and its colour as text: the default. */
    Soft,
    /** A line in the role's colour, such as a quiz. */
    Outline,
    /** The role's colour as the fill: an exam only. */
    Solid,
}

/** The one small label (`今日`, `資料`, `採点済`, a deadline, 試験). A role
 * is [color] with its [soft] fill: neutral (muted / surface2), accent, ok,
 * warn, danger, or a course colour. [ink] is the text of an outline tag,
 * [onSolid] of a solid one. Never a bare count. `counting` rolls the figures
 * as they change (`CountingText`). */
@Composable
fun Tag(
    text: String,
    color: Color = Theme.colors.accent,
    soft: Color = Theme.colors.accentSoft,
    variant: TagVariant = TagVariant.Soft,
    ink: Color = color,
    onSolid: Color = Theme.onSolid,
    counting: Boolean = false,
    modifier: Modifier = Modifier,
    overflow: TextOverflow = TextOverflow.Clip,
) {
    val shape = RoundedCornerShape(Theme.radiusChip)
    val box = modifier
        .clip(shape)
        .then(
            when (variant) {
                TagVariant.Soft -> Modifier.background(soft)
                TagVariant.Outline -> Modifier.border(1.dp, color, shape)
                TagVariant.Solid -> Modifier.background(color)
            },
        )
        .padding(horizontal = Theme.space3, vertical = Theme.space1)
    val tone = when (variant) {
        TagVariant.Soft -> color
        TagVariant.Outline -> ink
        TagVariant.Solid -> onSolid
    }
    val style = MaterialTheme.typography.labelSmall.tabular()
    if (counting) {
        CountingText(text, box, style = style, color = tone, fontWeight = FontWeight.SemiBold)
    } else {
        Text(
            text, style = style, fontWeight = FontWeight.SemiBold, color = tone,
            maxLines = 1, overflow = overflow, modifier = box,
        )
    }
}
