package app.isctcompanion.features.today

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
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

/** Today on one line: each class where it falls and as long as it lasts, in
 * its course's colour, and where the day stands now. The rows under it say
 * the same in words, so a screen reader passes over it. */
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
        Triple(place(from), place(to), courseColor(item.occurrence.color).copy(alpha = if (to > now) 1f else 0.35f))
    }
    val current = place(now).takeIf { now in starts..ends }
    val colors = Theme.colors
    Column(
        Modifier.fillMaxWidth().clearAndSetSemantics {},
        verticalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        Canvas(Modifier.fillMaxWidth().height(barHeight + nowOverhang * 2)) {
            val top = nowOverhang.toPx()
            val height = barHeight.toPx()
            val round = CornerRadius(height / 2)
            drawRoundRect(colors.line, Offset(0f, top), Size(size.width, height), round)
            for ((from, to, color) in classes) {
                drawRoundRect(color, Offset(from * size.width, top), Size((to - from) * size.width, height), round)
            }
            current?.let {
                val width = nowWidth.toPx()
                val x = (it * size.width - width / 2).coerceIn(0f, size.width - width)
                drawRoundRect(colors.danger, Offset(x, 0f), Size(width, size.height), CornerRadius(width / 2))
            }
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            for (at in listOf(starts, ends)) {
                Text(Format.time(at), style = MaterialTheme.typography.labelSmall.tabular(), color = Theme.colors.muted)
            }
        }
    }
}
