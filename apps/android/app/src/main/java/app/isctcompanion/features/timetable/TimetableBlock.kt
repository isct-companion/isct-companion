package app.isctcompanion.features.timetable

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.LocationOn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.Occurrence
import app.isctcompanion.core.OccurrenceKind
import app.isctcompanion.core.SessionMark
import app.isctcompanion.core.TimetableAxis
import app.isctcompanion.design.Tag
import app.isctcompanion.design.TagVariant
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.t
import java.time.LocalDate
import kotlinx.coroutines.launch

/** Gap between blocks that share a time side by side. */
internal val laneGap = 2.dp

/** What the timetable's cells and blocks open, held by the screen. */
internal class BlockActions(
    val addEvent: (LocalDate, ByteArray) -> Unit,
    val editEvent: (Occurrence) -> Unit,
    val deleteEvent: (Occurrence) -> Unit,
    val changeRoom: (CourseRoomRequest) -> Unit,
)

@Composable
internal fun Block(
    block: Occurrence,
    axis: TimetableAxis,
    rowHeight: Dp,
    columnWidth: Dp,
    current: Boolean,
    actions: BlockActions,
) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    var showsExam by remember(block.key) { mutableStateOf(false) }
    // Core's grid: a block timed inside periods fills the periods it
    // touches, and overlapping blocks sit side by side.
    val grid = block.grid
    val top = rowHeight * axis.offset(grid?.startTime ?: block.startTime).toFloat()
    val bottom = rowHeight * axis.offset(grid?.endTime ?: block.endTime).toFloat()
    val lanes = maxOf(grid?.lanes?.toInt() ?: 1, 1)
    val lane = grid?.lane?.toInt() ?: 0
    val laneWidth = (columnWidth - laneGap * 2 - laneGap * (lanes - 1)) / lanes
    val planned = block.planned == true
    val cancelled = block.cancelled == true
    val exam = block.kind == OccurrenceKind.EXAM && !cancelled
    val quiz = exam && block.quiz == true
    val snapped = grid != null && (grid.startTime != block.startTime || grid.endTime != block.endTime)
    val usual = block.usualRoom
    val compactNotice = lanes == 1 && snapped && usual != null
    val details = if (exam && (lanes > 1 || snapped || usual != null)) examDetails(block) else null
    val tint = courseColor(block.color)
    val surface = Theme.colors.surface
    val shape = RoundedCornerShape(Theme.radiusBlock)
    val id = block.courseId
    // Core's current mark, checked in the long-press menu; none when the
    // block takes no mark.
    val state = block.mark
    val event = block.kind == OccurrenceKind.EVENT
    val slot = block.roomSlot
    val ink = when {
        cancelled -> Theme.colors.muted
        else -> courseMix(tint, Theme.tintInk, Theme.colors.ink)
    }
    val fill = when {
        cancelled -> courseMix(Theme.colors.muted, 0.10f, surface)
        planned -> surface
        exam && !quiz -> courseMix(tint, Theme.tintExam, surface)
        else -> courseMix(tint, Theme.tintFill, surface)
    }
    Box(
        Modifier
            .offset(x = laneGap + (laneWidth + laneGap) * lane, y = top + 2.dp)
            .width(laneWidth),
    ) {
        Column(
            Modifier
                .fillMaxWidth()
                .height(maxOf(bottom - top - 4.dp, 24.dp))
                .courseZoomSource(block.key.takeIf { id != null })
                .clip(shape)
                .background(fill)
                .then(if (cancelled) Modifier.stripes(Theme.colors.line) else Modifier)
                .then(
                    // A ring means the class in progress, nothing else
                    // (slotledger `approach/timetable-exam-emphasis`).
                    when {
                        current && !cancelled -> Modifier.border(2.dp, tint, shape)
                        planned -> Modifier.border(1.5.dp, courseMix(tint, 0.45f, surface), shape)
                        else -> Modifier
                    },
                )
                .combinedClickable(
                    enabled = details != null || id != null || event,
                    onClick = {
                        if (details != null) showsExam = true
                        else if (event) actions.editEvent(block)
                        else id?.let { navigator.openCourse(it, block.key) }
                    },
                    onLongClick = if (state == null && slot == null && !event) null else ({
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        menu = true
                    }),
                )
                .then(
                    if (details == null) Modifier
                    else Modifier.clearAndSetSemantics { contentDescription = details.accessibilityText },
                )
                .padding(Theme.space2),
        ) {
            val style = MaterialTheme.typography.labelSmall
            // Full-width exams with room for a heading use the exam or quiz tag.
            if (exam && lanes == 1 && !compactNotice) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                    ExamTag(quiz, tint)
                    if (block.sourceChanged == true) {
                        Icon(Icons.Rounded.Error, t("common.timetableChanged"), tint = Theme.colors.warn, modifier = Modifier.size(12.dp))
                    }
                }
            }
            Row(
                Modifier.weight(1f),
                horizontalArrangement = Arrangement.spacedBy(Theme.space1),
            ) {
                if (compactNotice) {
                    val size = with(LocalDensity.current) { style.fontSize.toDp() }
                    Icon(Icons.Rounded.LocationOn, null, tint = Theme.colors.warn, modifier = Modifier.size(size))
                }
                Text(
                    block.title, style = style, fontWeight = FontWeight.SemiBold, color = ink,
                    textDecoration = if (cancelled) TextDecoration.LineThrough else null,
                    maxLines = when {
                        compactNotice -> 1
                        lanes > 1 -> Int.MAX_VALUE
                        else -> 4
                    },
                    overflow = TextOverflow.Ellipsis,
                )
            }
            // Side by side there is room for the title only.
            if (lanes == 1) {
                val line = when {
                    planned -> t("timetable.planned")
                    cancelled -> t("common.noClass")
                    snapped -> "${block.startTime.removePrefix("0")}–${block.endTime.removePrefix("0")}"
                    usual != null -> null
                    else -> block.roomLabel
                }
                if (line != null) {
                    Text(
                        line, style = style, fontWeight = FontWeight.SemiBold, color = ink,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                } else if (usual != null) {
                    Tag(
                        block.roomLabel, color = Theme.colors.warn, soft = Theme.colors.warnSoft,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            if (event) {
                DropdownMenuItem(
                    text = { Text(t("common.edit")) },
                    leadingIcon = { Icon(Icons.Rounded.Edit, null) },
                    onClick = {
                        menu = false
                        actions.editEvent(block)
                    },
                )
                DropdownMenuItem(
                    text = { Text(t("common.delete"), color = Theme.colors.danger) },
                    leadingIcon = { Icon(Icons.Rounded.Delete, null, tint = Theme.colors.danger) },
                    onClick = {
                        menu = false
                        actions.deleteEvent(block)
                    },
                )
            }
            if (state != null) Text(
                t("timetable.thisLesson"), style = MaterialTheme.typography.labelMedium, color = Theme.colors.muted,
                modifier = Modifier.padding(horizontal = Theme.space6, vertical = Theme.space3),
            )
            if (state != null) HorizontalDivider()
            // Choosing the checked mark again sends `class`; Core decides
            // whether that clears the mark.
            if (state != null) for ((mark, value, label) in listOf(
                Triple(SessionMark.EXAM, "exam", t("common.markAsExam")),
                Triple(SessionMark.QUIZ, "quiz", t("common.markAsQuiz")),
                Triple(SessionMark.CANCELLED, "cancelled", t("common.markAsCancelled")),
            )) {
                DropdownMenuItem(
                    text = { Text(label) },
                    trailingIcon = { if (mark == state) Icon(Icons.Rounded.Check, null, tint = Theme.colors.accent) },
                    onClick = {
                        menu = false
                        val committed = model.markSession(block.key, if (mark == state) "class" else value)
                        scope.launch {
                            committed.join()
                            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                        }
                    },
                )
            }
            if (slot != null && id != null) {
                if (state != null) HorizontalDivider()
                DropdownMenuItem(
                    text = { Text(t("timetable.changeRoom")) },
                    leadingIcon = { Icon(Icons.Rounded.LocationOn, null) },
                    onClick = {
                        menu = false
                        actions.changeRoom(CourseRoomRequest(id, block.title, slot))
                    },
                )
            }
        }
    }
    if (showsExam && details != null) {
        TimetableExamDialog(
            details,
            dismiss = { showsExam = false },
            openCourse = id?.let { courseId ->
                {
                    showsExam = false
                    navigator.openCourse(courseId, block.key)
                }
            },
        )
    }
}

/** 試験 above an exam block's title, solid in the course colour; a quiz's
 * 小テスト is outlined. Also a class day's (`ClassDayChip`). */
@Composable
internal fun ExamTag(quiz: Boolean, tint: Color) {
    if (quiz) {
        Tag(t("common.quiz"), color = tint, variant = TagVariant.Outline, ink = courseMix(tint, Theme.tintInk, Theme.colors.ink))
    } else {
        Tag(t("common.exam"), color = tint, variant = TagVariant.Solid)
    }
}

/** Diagonal stripes over a class that does not take place, in the
 * timetable and on a class day (`ClassDayChip`). */
internal fun Modifier.stripes(color: Color): Modifier = drawBehind {
    val step = 8.dp.toPx()
    var x = -size.height
    while (x < size.width) {
        drawLine(color, Offset(x, size.height), Offset(x + size.height, 0f), strokeWidth = 3.dp.toPx())
        x += step
    }
}
