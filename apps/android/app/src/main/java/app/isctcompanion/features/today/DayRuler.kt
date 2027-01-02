package app.isctcompanion.features.today

import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.TodayDay
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.tabular
import java.time.Instant

private val barHeight = 10.dp
private val nowOverhang = 4.dp
private val nowWidth = 3.dp
private val labelGap = 6.dp

/** A time under the line, its words starting or ending where it falls. */
private class RulerTime(val at: Instant, val ends: Boolean = false, val strong: Boolean = false)

/** Today on one line: each class where it falls and as long as it lasts, in
 * its course's colour, and where the day stands now. Under it the times that
 * matter next: when the class in progress ends and when the others start. The
 * rows below say the same in words, so a screen reader passes over it. */
@Composable
internal fun DayRuler(day: TodayDay, now: Instant) {
    val starts = Format.date(day.startsAt) ?: return
    val ends = Format.date(day.endsAt) ?: return
    val length = (ends.toEpochMilli() - starts.toEpochMilli()).toFloat()
    if (length <= 0f) return
    fun place(at: Instant) = ((at.toEpochMilli() - starts.toEpochMilli()) / length).coerceIn(0f, 1f)

    val classes = day.classes.mapNotNull { item ->
        val from = Format.date(item.startsAt) ?: return@mapNotNull null
        val to = Format.date(item.endsAt) ?: return@mapNotNull null
        Triple(from, to, courseColor(item.occurrence.color))
    }
    // The first to claim a place keeps it; one that would touch it is left out.
    val times = classes.filter { (from, to) -> now in from..<to }.map { RulerTime(it.second, ends = true, strong = true) } +
        classes.filter { it.first > now }.map { RulerTime(it.first) } +
        listOf(RulerTime(starts), RulerTime(ends, ends = true))
    val colors = Theme.colors
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelSmall.tabular()
    val labels = times.map { it to measurer.measure(Format.time(it.at), if (it.strong) style.copy(fontWeight = FontWeight.Bold) else style) }
    val line = barHeight + nowOverhang * 2
    val textHeight = with(LocalDensity.current) { labels.maxOf { it.second.size.height }.toDp() }
    Canvas(Modifier.fillMaxWidth().height(line + textHeight).clearAndSetSemantics {}) {
        val top = nowOverhang.toPx()
        val height = barHeight.toPx()
        val round = CornerRadius(height / 2)
        drawRoundRect(colors.line, Offset(0f, top), Size(size.width, height), round)
        for ((from, to, color) in classes) {
            val left = place(from) * size.width
            drawRoundRect(
                color, Offset(left, top), Size(place(to) * size.width - left, height), round,
                alpha = if (to > now) 1f else 0.35f,
            )
        }
        if (now in starts..ends) {
            val width = nowWidth.toPx()
            val x = (place(now) * size.width - width / 2).coerceIn(0f, size.width - width)
            drawRoundRect(colors.danger, Offset(x, 0f), Size(width, line.toPx()), CornerRadius(width / 2))
        }
        val taken = mutableListOf<ClosedFloatingPointRange<Float>>()
        val gap = labelGap.toPx()
        for ((time, text) in labels) {
            val width = text.size.width
            val at = place(time.at) * size.width
            val left = (if (time.ends) at - width else at).coerceIn(0f, size.width - width)
            if (taken.any { left < it.endInclusive + gap && left + width > it.start - gap }) continue
            taken += left..left + width
            drawText(text, if (time.strong) colors.ink else colors.muted, Offset(left, line.toPx()))
        }
    }
}
