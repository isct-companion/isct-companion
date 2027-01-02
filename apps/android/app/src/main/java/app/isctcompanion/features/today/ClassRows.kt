package app.isctcompanion.features.today

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.OccurrenceKind
import app.isctcompanion.core.TodayClass
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.map.RoomMapButton
import java.time.Instant

/** How wide the time or date at a row's head is, here and in the work list. */
internal val leadWidth = 44.dp

/** The next classes, one row each: when, what, where, and the way there. */
@Composable
internal fun ClassRows(classes: List<TodayClass>, now: Instant) {
    if (classes.isEmpty()) return
    Card {
        classes.forEachIndexed { index, item ->
            if (index > 0) RowDivider(inset = Theme.rowX + leadWidth + Theme.rowGap)
            ClassRow(item, now, zoom = "next-$index")
        }
    }
}

@Composable
private fun ClassRow(item: TodayClass, now: Instant, zoom: String) {
    val navigator = LocalNavigator.current
    val block = item.occurrence
    val courseId = block.courseId
    val day = Format.civilDate(block.date)
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .courseZoomSource(zoom.takeIf { courseId != null })
            .then(if (courseId != null) Modifier.clickable { navigator.openCourse(courseId, zoom) } else Modifier)
            .padding(start = Theme.rowX, end = Theme.space2),
    ) {
        Column(Modifier.widthIn(min = leadWidth).padding(vertical = Theme.rowY)) {
            // Another day's class says which day first.
            if (day != null && day != Format.today(now)) {
                Text(
                    Format.weekday(day), style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted, maxLines = 1,
                )
            }
            Text(block.startTime, style = MaterialTheme.typography.bodyLarge.tabular(), fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
        }
        Box(
            Modifier.padding(vertical = Theme.rowY).width(4.dp).fillMaxHeight().clip(CircleShape)
                .background(courseColor(block.color)),
        )
        // A class can name two long rooms, so the room has a line of its own.
        Column(Modifier.weight(1f).padding(vertical = Theme.rowY)) {
            Text(
                block.title, style = MaterialTheme.typography.bodyLarge, color = Theme.colors.ink,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            if (block.roomLabel.isNotEmpty()) {
                Text(
                    block.roomLabel, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold,
                    color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        if (block.kind == OccurrenceKind.EXAM) {
            Tag(t(if (block.quiz == true) "common.quiz" else "common.exam"), color = Theme.colors.warn, soft = Theme.colors.warnSoft)
        }
        // The room keeps its place beside a room the map does not know.
        Box(Modifier.size(44.dp), Alignment.Center) { RoomMap(block.room) }
    }
}

/** The way to a class's room, once Core can place it. */
@Composable
internal fun RoomMap(room: String?) {
    // Without a room the button would open the whole campus.
    if (room.isNullOrEmpty()) return
    RoomMapButton(room, Modifier.size(44.dp).clip(CircleShape)) {
        Box(Modifier.size(44.dp), Alignment.Center) {
            Icon(Icons.Rounded.Map, null, tint = Theme.colors.accent, modifier = Modifier.size(20.dp))
        }
    }
}
