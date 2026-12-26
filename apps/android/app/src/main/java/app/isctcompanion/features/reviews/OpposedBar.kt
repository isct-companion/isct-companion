package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.isctcompanion.core.OpposedRow
import app.isctcompanion.core.Segment
import app.isctcompanion.design.Theme
import app.isctcompanion.design.tabular

/** Opposite answers on one bar around its centre line, each with its count.
 * Core gives the places. */
@Composable
internal fun OpposedBar(row: OpposedRow, modifier: Modifier = Modifier) {
    val label = listOfNotNull(row.left, row.middle, row.right).filter { it.count > 0u }
        .joinToString(", ") { "${ReviewLabels.tag(it.tag)} ${it.count}" }
    // The bar and the narrowest part grow with the text they hold.
    val (height, narrowest) = with(LocalDensity.current) { 22.sp.toDp() to 16.sp.toDp() }
    BoxWithConstraints(
        modifier.fillMaxWidth().height(height + Theme.space2)
            .clearAndSetSemantics { contentDescription = label },
        contentAlignment = Alignment.CenterStart,
    ) {
        val width = maxWidth
        Box(Modifier.offset(x = width / 2).width(1.dp).fillMaxHeight().background(Theme.colors.muted.copy(alpha = 0.5f)))
        row.left.takeIf { it.count > 0u }?.let {
            // One of many people still shows its count, growing away from the centre.
            val length = maxOf(narrowest, width * it.length)
            Part(it, Theme.colors.sideLeft, width * (it.start + it.length) - length, length, height)
        }
        row.middle?.let { Part(it, Theme.colors.sideMiddle, width * it.start, width * it.length, height) }
        row.right.takeIf { it.count > 0u }?.let {
            Part(it, Theme.colors.sideRight, width * it.start, maxOf(narrowest, width * it.length), height)
        }
    }
}

@Composable
private fun Part(part: Segment, color: Color, start: Dp, length: Dp, height: Dp) {
    Box(
        Modifier.offset(x = start).width(length).height(height)
            .background(color, RoundedCornerShape(Theme.radiusCourseMarker)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            part.count.toString(),
            style = MaterialTheme.typography.labelMedium.tabular(), color = Theme.colors.ink,
            maxLines = 1, softWrap = false,
        )
    }
}
