package app.isctcompanion.features.timetable

import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.Skeleton
import app.isctcompanion.design.Loading
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.core.animate
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.Velocity
import kotlin.math.roundToInt
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.DatedAgenda
import app.isctcompanion.core.TimetablePage
import app.isctcompanion.core.TimetableAxis
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.design.Format
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import java.time.LocalDate
import kotlin.math.floor

private val periodWidth = 26.dp
private val columnSpacing = 3.dp
/** The narrowest day column a wide screen fits more days at. */
private val minimumColumn = 60.dp
/** Seconds of a throw's speed the days carry on for when they settle. */
private const val dayThrow = 0.15f

/** A week: the period column stays, the day columns beside it scroll when
 * the week has more days than one screen shows (five on a phone, more where
 * they fit at [minimumColumn]). The days rest on a whole column; a week
 * leaves its place scrolled back to Monday. */
@Composable
internal fun WeekGrid(
    monday: LocalDate,
    week: TimetablePage?,
    axis: TimetableAxis?,
    rowHeight: Dp,
    width: Dp,
    step: ((Long) -> Unit)?,
    focus: LocalDate?,
    focused: () -> Unit,
    addEvent: (LocalDate, ByteArray) -> Unit,
    openEvent: (String) -> Unit,
    modifier: Modifier,
) {
    val model = LocalModel.current
    val length = week?.agendas?.size ?: 5
    val days = (0L until length).map { monday.plusDays(it) }
    val height = rowHeight * (axis?.length ?: 12.5).toFloat()
    val today = Format.today()
    val current = model.records.today?.takeIf { it.phase == TodayPhase.IN_CLASS }?.hero?.occurrence?.key
    val dayArea = width - periodWidth - columnSpacing
    val shown = minOf(length, maxOf(5, ((dayArea + columnSpacing) / (minimumColumn + columnSpacing)).toInt()))
    val columnWidth = (dayArea - columnSpacing * (shown - 1)) / shown
    val stride = with(LocalDensity.current) { (columnWidth + columnSpacing).toPx() }
    val scroll = rememberScrollState()
    val snap = remember(scroll, stride) { ColumnSnap(scroll, stride) }
    LaunchedEffect(step == null) { if (step == null) scroll.scrollTo(0) }
    LaunchedEffect(focus, week) {
        val day = focus ?: return@LaunchedEffect
        week ?: return@LaunchedEffect
        val index = week.agendas.indexOfFirst { it.date == Format.civil(day) }
        if (index >= 0) scroll.scrollTo(((index - shown + 1).coerceAtLeast(0) * stride).roundToInt())
        focused()
    }
    // Only a week with days out of view scrolls; any other drag is the
    // pager's alone.
    val scrolls = length > shown
    // Only a drag that starts at the first or last day goes on to turn the
    // week; one that scrolls to that day stops there.
    var fromStart by remember { mutableStateOf(true) }
    var fromEnd by remember { mutableStateOf(true) }
    val edges = remember(scroll) {
        object : NestedScrollConnection {
            private fun held(x: Float) = (x > 0f && !fromStart) || (x < 0f && !fromEnd)

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
                if (held(available.x)) Offset(available.x, 0f) else Offset.Zero

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity =
                if (held(available.x)) Velocity(available.x, 0f) else Velocity.Zero
        }
    }
    val edgeHold = Modifier
        .nestedScroll(edges)
        .pointerInput(scroll) {
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                fromStart = scroll.value <= 0
                fromEnd = scroll.value >= scroll.maxValue
            }
        }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(Theme.space3)) {
        // On the shown week the days read as its range and carry, for a
        // screen reader, the neighbouring weeks a swipe turns to.
        Row(
            step?.let { turn ->
                Modifier.semantics(mergeDescendants = true) {
                    contentDescription = weekDateRange(monday, length)
                    customActions = listOf(
                        CustomAccessibilityAction(t("today.previousWeek")) {
                            turn(-1)
                            true
                        },
                        CustomAccessibilityAction(t("today.nextWeek")) {
                            turn(1)
                            true
                        },
                    )
                }
            } ?: Modifier,
            horizontalArrangement = Arrangement.spacedBy(columnSpacing),
        ) {
            Spacer(Modifier.width(periodWidth))
            // The weekday row moves with the columns under it.
            Row(
                Modifier
                    .width(dayArea)
                    .fadeEdges(scroll)
                    .clipToBounds()
                    .then(edgeHold)
                    .scrollable(scroll, Orientation.Horizontal, enabled = scrolls, reverseDirection = true, flingBehavior = snap),
            ) {
                Row(
                    Modifier
                        .wrapContentWidth(Alignment.Start, unbounded = true)
                        .offset { IntOffset(-scroll.value, 0) },
                    horizontalArrangement = Arrangement.spacedBy(columnSpacing),
                ) {
                    for (day in days) DayHeader(day, day == today, Modifier.width(columnWidth))
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(columnSpacing)) {
            PeriodColumn(axis, rowHeight, Modifier.width(periodWidth).height(height))
            Row(
                Modifier
                    .width(dayArea)
                    .fadeEdges(scroll)
                    .then(edgeHold)
                    .horizontalScroll(scroll, enabled = scrolls, flingBehavior = snap),
                horizontalArrangement = Arrangement.spacedBy(columnSpacing),
            ) {
                for (day in days) {
                    val agenda = week?.agendas?.firstOrNull { it.date == Format.civil(day) }
                    DayColumn(
                        agenda, day == today, week, axis, rowHeight, current,
                        addEvent = { periods -> addEvent(day, periods) },
                        openEvent = openEvent,
                        modifier = Modifier.width(columnWidth).height(height),
                    )
                }
            }
        }
    }
}

/** Brings the days to rest on a whole column, carried on a little the way
 * they were thrown. A throw past the first or last day goes on to the weeks. */
private class ColumnSnap(private val scroll: ScrollState, private val stride: Float) : FlingBehavior {
    override suspend fun ScrollScope.performFling(initialVelocity: Float): Float {
        val from = scroll.value.toFloat()
        val max = scroll.maxValue.toFloat()
        if (stride <= 0f || (from <= 0f && initialVelocity < 0f) || (from >= max && initialVelocity > 0f)) {
            return initialVelocity
        }
        val to = (((from + initialVelocity * dayThrow) / stride).roundToInt() * stride).coerceIn(0f, max)
        var last = from
        animate(from, to, initialVelocity, PageRelease.spring()) { value, _ ->
            scrollBy(value - last)
            last = value
        }
        return 0f
    }
}

/** An edge with more days past it fades a little, so the days out of view
 * read as there. */
private fun Modifier.fadeEdges(scroll: ScrollState): Modifier = this
    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
    .drawWithContent {
        drawContent()
        val fade = Theme.space6.toPx()
        val faint = Color.Black.copy(alpha = 0.3f)
        if (scroll.value > 0) {
            drawRect(
                Brush.horizontalGradient(listOf(faint, Color.Black), startX = 0f, endX = fade),
                size = Size(fade, size.height), blendMode = BlendMode.DstIn,
            )
        }
        if (scroll.value < scroll.maxValue) {
            drawRect(
                Brush.horizontalGradient(listOf(Color.Black, faint), startX = size.width - fade, endX = size.width),
                topLeft = Offset(size.width - fade, 0f), size = Size(fade, size.height), blendMode = BlendMode.DstIn,
            )
        }
    }

@Composable
private fun DayHeader(day: LocalDate, today: Boolean, modifier: Modifier) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
        Text(Format.weekday(day), style = MaterialTheme.typography.labelMedium, color = Theme.colors.muted)
        Box(
            Modifier.size(30.dp).clip(CircleShape).background(if (today) Theme.colors.accent else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                "${day.dayOfMonth}", style = MaterialTheme.typography.titleMedium.tabular(), fontWeight = FontWeight.SemiBold,
                color = if (today) Theme.colors.accentInk else Theme.colors.ink,
            )
        }
    }
}

/** Period numbers at their rows; each block's start time under its first
 * period and its end time under its last. */
@Composable
private fun PeriodColumn(axis: TimetableAxis?, rowHeight: Dp, modifier: Modifier) {
    Box(modifier) {
        for (row in axis?.rows.orEmpty()) {
            val periods = row.periods ?: continue
            if (periods.size != 2) continue
            val first = periods[0].toInt()
            val last = maxOf(first, periods[1].toInt())
            for (period in first..last) {
                Column(
                    Modifier.fillMaxWidth().offset(y = rowHeight * (row.top + (period - first)).toFloat()),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("$period", style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                    if (period == first) PeriodTime(row.startTime)
                    if (period == last) PeriodTime(row.endTime)
                }
            }
        }
    }
}

@Composable
private fun PeriodTime(time: String) {
    // A time of five characters is wider than the column: it shrinks to
    // fit, as iOS's minimumScaleFactor(0.8). The floor is in dp because the
    // column is: a floor in sp would grow past it with the system font size.
    val style = MaterialTheme.typography.labelSmall.tabular()
    Text(
        time.removePrefix("0"), style = style,
        color = Theme.colors.muted, maxLines = 1,
        autoSize = TextAutoSize.StepBased(
            minFontSize = with(LocalDensity.current) { (style.fontSize.value * 0.8f).dp.toSp() },
            maxFontSize = style.fontSize,
            stepSize = 0.25.sp,
        ),
    )
}

@Composable
private fun DayColumn(
    agenda: DatedAgenda?,
    today: Boolean,
    week: TimetablePage?,
    axis: TimetableAxis?,
    rowHeight: Dp,
    current: String?,
    addEvent: (ByteArray) -> Unit,
    openEvent: (String) -> Unit,
    modifier: Modifier,
) {
    val shape = RoundedCornerShape(Theme.radiusColumn)
    val holiday = agenda?.noClasses == true
    val blocks = agenda?.occurrences.orEmpty()
    // A day without classes is a flat grey column; stripes belong to the
    // classes that do not take place (slotledger `approach/timetable-exam-emphasis`).
    val background = if (holiday) courseMix(Theme.colors.muted, 0.08f, Theme.colors.surface) else Theme.colors.surface
    BoxWithConstraints(modifier.clip(shape).background(background)) {
        val width = maxWidth
        axis?.let { RowRules(it, rowHeight) }
        if (axis != null) {
            EmptyCells(axis, rowHeight, addEvent)
            // The first read of a week draws placeholder blocks, then fades in.
            Loading(week != null, placeholder = { DaySkeleton(axis, rowHeight) }) {
                Box(Modifier.fillMaxSize()) {
                    for (block in blocks) key(block.key) {
                        Block(block, axis, rowHeight, width, block.key == current, openEvent)
                    }
                }
            }
            if (today) NowLine(axis, rowHeight)
        }
    }
}

/** One cell per teaching block, under the classes. */
@Composable
private fun EmptyCells(axis: TimetableAxis, rowHeight: Dp, addEvent: (ByteArray) -> Unit) {
    Box(Modifier.fillMaxSize()) {
        for (row in axis.rows) {
            val periods = row.periods?.takeIf { it.size == 2 } ?: continue
            key(row.top) {
                val haptics = LocalHapticFeedback.current
                val addLabel = t("timetable.addWeeklyEventHere")
                Box(
                    Modifier
                        .offset(y = rowHeight * row.top.toFloat())
                        .fillMaxWidth()
                        .height(rowHeight * (row.bottom - row.top).toFloat())
                        // Taps and drags pass on to the pager; only a long press stays.
                        .pointerInput(Unit) {
                            detectTapGestures(onLongPress = {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                addEvent(periods)
                            })
                        }
                        // The gesture alone is out of TalkBack's reach, and
                        // this is the phones' only way to add a weekly event.
                        .semantics {
                            Format.periods(periods)?.let { contentDescription = it }
                            onLongClick(addLabel) {
                                addEvent(periods)
                                true
                            }
                        },
                )
            }
        }
    }
}

/** Placeholder blocks over every other teaching block while a week loads. */
@Composable
private fun DaySkeleton(axis: TimetableAxis, rowHeight: Dp) {
    Box(Modifier.fillMaxSize()) {
        axis.rows.filter { it.periods != null }.filterIndexed { index, _ -> index % 2 == 0 }.forEach { row ->
            Skeleton(
                Modifier
                    .padding(horizontal = laneGap)
                    .offset(y = rowHeight * row.top.toFloat() + 2.dp)
                    .fillMaxWidth()
                    .height(rowHeight * (row.bottom - row.top).toFloat() - 4.dp),
            )
        }
    }
}

/** One rule after each teaching block (1–2, 3–4, …), never inside one, so a
 * two-period class is not cut in half; the lunch band is shaded. */
@Composable
private fun RowRules(axis: TimetableAxis, rowHeight: Dp) {
    val line = Theme.colors.line
    val band = Theme.colors.surface2
    Canvas(Modifier.fillMaxSize()) {
        val row = rowHeight.toPx()
        for (each in axis.rows) {
            val top = (each.top * row).toFloat()
            val bottom = (each.bottom * row).toFloat()
            if (each.periods == null) {
                drawRect(band, Offset(0f, top), androidx.compose.ui.geometry.Size(size.width, bottom - top))
            } else if (bottom < size.height - 1) {
                drawLine(line, Offset(0f, bottom), Offset(size.width, bottom), strokeWidth = 1.dp.toPx())
            }
        }
    }
}

/** The current time across today's column, moving with the clock. */
@Composable
private fun NowLine(axis: TimetableAxis, rowHeight: Dp) {
    val now = rememberMinute()
    val offset = axis.now(now) ?: return
    val danger = Theme.colors.danger
    Canvas(Modifier.fillMaxSize()) {
        val y = (offset * rowHeight.toPx()).toFloat()
        drawCircle(danger, 4.dp.toPx(), Offset(4.dp.toPx(), y))
        drawLine(danger, Offset(0f, y), Offset(size.width, y), strokeWidth = 2.dp.toPx())
    }
}
