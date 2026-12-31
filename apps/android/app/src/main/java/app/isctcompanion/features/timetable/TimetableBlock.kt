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
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.EditCalendar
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
import kotlinx.coroutines.launch

/** Gap between blocks that share a time side by side. */
internal val laneGap = 2.dp

@Composable
internal fun Block(
    block: Occurrence,
    axis: TimetableAxis,
    rowHeight: Dp,
    columnWidth: Dp,
    current: Boolean,
    /** Opens a weekly event's form, for a long press on one. */
    openEvent: (String) -> Unit,
) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    var menu by remember { mutableStateOf(false) }
    var showsExam by remember(block.key) { mutableStateOf(false) }
    var changesRoom by remember(block.key) { mutableStateOf(false) }
    var editsExam by remember(block.key) { mutableStateOf(false) }
    // An exam or a quiz keeps its date, times and room in a form of its own.
    val takesExamForm = block.mark == SessionMark.EXAM || block.mark == SessionMark.QUIZ
    // Core's review of the change to this class that waits, and the one open.
    val waiting = block.review
    var review by remember(block.key) { mutableStateOf<String?>(null) }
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
                    // A tap views (an exam's details, the course); a long
                    // press changes (a class's marks and room, a weekly
                    // event's form).
                    enabled = details != null || id != null || state != null || waiting != null || block.kind == OccurrenceKind.EVENT,
                    onLongClickLabel = if (block.kind == OccurrenceKind.EVENT) t("courses.editWeeklyEvent") else null,
                    onClick = {
                        if (details != null) showsExam = true
                        else id?.let { navigator.openCourse(it, block.key) }
                    },
                    onLongClick = when {
                        state != null || waiting != null -> ({
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            menu = true
                        })
                        block.kind == OccurrenceKind.EVENT -> ({
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            openEvent(block.id)
                        })
                        else -> null
                    },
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
                    usual != null || block.sourceChanged == true -> null
                    else -> block.roomLabel
                }
                if (line != null) {
                    Text(
                        line, style = style, fontWeight = FontWeight.SemiBold, color = ink,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                } else {
                    Tag(
                        block.roomLabel, color = Theme.colors.warn, soft = Theme.colors.warnSoft,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            if (waiting != null) {
                DropdownMenuItem(
                    text = { Text(t("sessionReview.open")) },
                    leadingIcon = { Icon(Icons.Rounded.Error, null, tint = Theme.colors.warn) },
                    onClick = {
                        menu = false
                        review = waiting
                    },
                )
                if (state != null) HorizontalDivider()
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
            if (block.roomEditable == true) {
                HorizontalDivider()
                DropdownMenuItem(
                    text = { Text(t("timetable.changeRoom")) },
                    leadingIcon = { Icon(Icons.Rounded.LocationOn, null) },
                    onClick = {
                        menu = false
                        changesRoom = true
                    },
                )
            }
            if (takesExamForm) {
                HorizontalDivider()
                DropdownMenuItem(
                    text = { Text(t("exam.editExam")) },
                    leadingIcon = { Icon(Icons.Rounded.EditCalendar, null) },
                    onClick = {
                        menu = false
                        editsExam = true
                    },
                )
            }
        }
    }
    if (changesRoom) ClassRoomDialog(block) { changesRoom = false }
    if (editsExam) ExamSheet(block) { editsExam = false }
    review?.let { opened -> SessionReviewsSheet(opened) { review = null } }
    if (showsExam && details != null) {
        TimetableExamDialog(
            details,
            dismiss = { showsExam = false },
            openReview = waiting?.let { { showsExam = false; review = it } },
            editExam = if (takesExamForm) ({ showsExam = false; editsExam = true }) else null,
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
