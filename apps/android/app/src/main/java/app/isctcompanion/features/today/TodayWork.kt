package app.isctcompanion.features.today

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.AssignmentBoard
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.assignments.SwipeRow
import app.isctcompanion.features.assignments.isOpenEmpty
import app.isctcompanion.features.assignments.upcomingGroups
import java.time.LocalDate

/** What stands at the head of a work row. */
private sealed interface WorkLead {
    /** The day it is due, on the first row of that day. */
    data class Day(val date: LocalDate, val missed: Boolean) : WorkLead
    data object Pinned : WorkLead
    /** The same day as the row above, or no deadline. */
    data object None : WorkLead
}

private class WorkRow(val item: DeadlineItem, val lead: WorkLead)

/** Core's groups in their order as one list, led by the day. */
private fun workRows(board: AssignmentBoard): List<WorkRow> {
    val today = board.today
    val pinned = today.pinned.map { WorkRow(it, WorkLead.Pinned) }
    val dated = today.pastRecent.map { it to true } + today.upcomingGroups().flatMap { (_, rows) -> rows }.map { it to false }
    var shown: LocalDate? = null
    val byDay = dated.map { (item, missed) ->
        val day = Format.date(item.dueAt)?.let { Format.tokyo(it).toLocalDate() }
        val lead = if (day == null || day == shown) WorkLead.None else WorkLead.Day(day, missed)
        shown = day
        WorkRow(item, lead)
    }
    return pinned + byDay + today.undated.map { WorkRow(it, WorkLead.None) }
}

/** What is left to do: the day leads, large, with that day's work beside it.
 * Swipe right pins, swipe left hides; everything else sits behind すべて. */
internal fun LazyListScope.todayWork(board: AssignmentBoard, openRecord: () -> Unit) {
    val rows = workRows(board)
    item(key = "work-header") {
        Row(Modifier.fillMaxWidth().padding(top = Theme.space4), verticalAlignment = Alignment.Bottom) {
            Box(Modifier.weight(1f).padding(bottom = Theme.space4)) { SectionLabel(t("common.assignments")) }
            TextButton(onClick = openRecord) { Text(t("assignments.seeAll")) }
        }
    }
    if (board.today.isOpenEmpty()) {
        item(key = "work-empty") { EmptyState(Icons.Rounded.CheckCircle, t("assignments.noUnsubmittedAssignments")) }
        return
    }
    item(key = "work-tip") {
        GuideTip("assignment-swipe", "guide.pinOrHide", "guide.swipeRightToPinAn", Modifier.padding(bottom = Theme.space4))
    }
    itemsIndexed(rows, key = { _, row -> "work-${row.item.assignmentId}" }) { index, row ->
        val top = if (index == 0) Theme.radiusSurface else 0.dp
        val bottom = if (index == rows.lastIndex) Theme.radiusSurface else 0.dp
        Column(Modifier.clip(RoundedCornerShape(top, top, bottom, bottom)).background(Theme.colors.surface)) {
            // A hairline between days only: a day's work reads as one.
            if (index > 0 && row.lead !is WorkLead.None) RowDivider(inset = Theme.rowX)
            SwipeRow(row.item) { WorkRowContent(row) }
        }
    }
}

@Composable
private fun WorkRowContent(row: WorkRow) {
    val item = row.item
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.space4),
    ) {
        Box(Modifier.widthIn(min = leadWidth)) { Lead(row.lead) }
        Column(Modifier.weight(1f)) {
            Text(
                item.title, style = MaterialTheme.typography.bodyLarge, color = Theme.colors.ink,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                CourseSquare(item.color)
                Text(
                    listOfNotNull(Format.date(item.dueAt)?.let(Format::time), item.courseTitle).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall.tabular(), color = Theme.colors.muted,
                    maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
        }
        DeadlineChip(item, quiet = true)
    }
}

@Composable
private fun Lead(lead: WorkLead) {
    when (lead) {
        WorkLead.None -> Unit
        WorkLead.Pinned -> Icon(Icons.Rounded.PushPin, t("common.pinned"), tint = Theme.colors.accent, modifier = Modifier.size(20.dp))
        is WorkLead.Day -> Column {
            Text(
                "${lead.date.dayOfMonth}", style = MaterialTheme.typography.titleLarge.tabular(), fontWeight = FontWeight.Bold,
                color = if (lead.missed || lead.date == Format.today()) Theme.colors.danger else Theme.colors.ink,
            )
            Text(Format.weekday(lead.date), style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted)
        }
    }
}
