package app.isctcompanion.features.today

import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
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
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.MaterialItem
import app.isctcompanion.core.OccurrenceKind
import app.isctcompanion.core.TodayClass
import app.isctcompanion.design.CountingText
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.DeadlineLink
import app.isctcompanion.design.Format
import app.isctcompanion.design.MaterialRow
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.nowTint
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import java.time.Instant

private const val ZOOM = "hero"

/** The class in progress: what and where it is, how long it still runs and, under it,
 * its newest material and open work. */
@Composable
internal fun CurrentClassCard(
    item: TodayClass,
    materials: List<MaterialItem>,
    assignments: List<DeadlineItem>,
    now: Instant,
) {
    val navigator = LocalNavigator.current
    val block = item.occurrence
    val courseId = block.courseId
    val shape = RoundedCornerShape(Theme.radiusSurface)
    Column(
        Modifier
            .fillMaxWidth()
            .courseZoomSource(ZOOM.takeIf { courseId != null })
            .nowTint(courseColor(block.color), Theme.colors, shape)
            .clip(shape),
    ) {
        Box(if (courseId != null) Modifier.clickable { navigator.openCourse(courseId, ZOOM) } else Modifier) {
            ClassInProgress(item, now)
        }
        for (material in materials) {
            RowDivider(inset = Theme.rowX)
            MaterialRow(material)
        }
        for (assignment in assignments) {
            RowDivider(inset = Theme.rowX)
            ClassAssignmentRow(assignment)
        }
    }
}

@Composable
private fun ClassInProgress(item: TodayClass, now: Instant) {
    val block = item.occurrence
    val tint = courseColor(block.color)
    val starts = Format.date(item.startsAt) ?: now
    val ends = Format.date(item.endsAt) ?: now
    val length = (ends.toEpochMilli() - starts.toEpochMilli()).coerceAtLeast(1L)
    val progress = ((now.toEpochMilli() - starts.toEpochMilli()).toFloat() / length).coerceIn(0f, 1f)
    val status = when {
        block.kind != OccurrenceKind.EXAM -> t("today.inClass")
        block.quiz == true -> t("today.quizInProgress")
        else -> t("today.examInProgress")
    }
    Column(
        // The map button's own margin brings it in line with those below.
        Modifier.padding(start = Theme.rowX, end = Theme.space2, top = Theme.space6, bottom = Theme.space6),
        verticalArrangement = Arrangement.spacedBy(Theme.space2),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                Text(status, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = tint, maxLines = 1)
                Text(
                    block.title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold,
                    color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis,
                )
            }
            RoomMap(block.room)
        }
        // When it ends stands on the day's line above; only spoken here.
        val left = Format.minutes(ends, now).coerceAtLeast(0)
        val spoken = t("today.countMinLeft", "count" to left) + " " + t("today.untilTime", "time" to block.endTime)
        Row(Modifier.padding(end = Theme.space6), horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Text(
                block.roomLabel, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).alignByBaseline(),
            )
            MinutesLeft(left, Modifier.alignByBaseline().clearAndSetSemantics { contentDescription = spoken })
        }
        LinearProgressIndicator(
            progress = { progress }, color = tint, trackColor = tint.copy(alpha = 0.2f), drawStopIndicator = {},
            modifier = Modifier.fillMaxWidth().padding(end = Theme.space6, top = Theme.space2).height(3.dp),
        )
    }
}

/** The figure sits where the language puts the count: あと 45 分, 45 min left,
 * 还剩 45 分钟. */
@Composable
private fun MinutesLeft(minutes: Int, modifier: Modifier) {
    val (before, after) = t("today.countMinLeft").split("{{count}}").map { it.trim() }.let { it.first() to it.getOrElse(1) { "" } }
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(Theme.space1)) {
        if (before.isNotEmpty()) Text(before, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, modifier = Modifier.alignByBaseline())
        CountingText(
            "$minutes", fontWeight = FontWeight.Bold,
            style = MaterialTheme.typography.titleMedium.tabular(), color = Theme.colors.ink, modifier = Modifier.alignByBaseline(),
        )
        if (after.isNotEmpty()) Text(after, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, modifier = Modifier.alignByBaseline())
    }
}

@Composable
private fun ClassAssignmentRow(item: DeadlineItem) {
    DeadlineLink(item) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
            modifier = Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        ) {
            Icon(Icons.Rounded.Description, null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
            Text(
                item.title, style = MaterialTheme.typography.bodyLarge, color = Theme.colors.ink,
                maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
            )
            DeadlineChip(item)
        }
    }
}
