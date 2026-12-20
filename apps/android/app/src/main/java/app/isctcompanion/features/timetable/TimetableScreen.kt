package app.isctcompanion.features.timetable

import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.Skeleton
import app.isctcompanion.design.Loading
import app.isctcompanion.design.Motion
import app.isctcompanion.design.LocalReducedMotion
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.core.Animatable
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
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.derivedStateOf
import java.time.temporal.ChronoUnit
import kotlin.math.abs
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DatedAgenda
import app.isctcompanion.core.TimetablePage
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.TimetableAxis
import app.isctcompanion.core.TimetableYear
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import java.time.LocalDate
import kotlin.math.floor
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

private val minimumRow = 30.dp
/** Space between two weeks while they pass: past the page's side margin, so
 * a neighbour never peeks in at rest. */
private val weekGap = 24.dp
/** Weekday letters and date circles above the columns, plus their gap. */
private val dayHeaderHeight = 54.dp
private val periodWidth = 26.dp
private val columnSpacing = 3.dp
/** The narrowest day column a wide screen fits more days at. */
private val minimumColumn = 60.dp
/** Seconds of a throw's speed the days carry on for when they settle. */
private const val dayThrow = 0.15f
/** Pages enough for any week a person reaches; the first one shown sits in
 * the middle. */
private const val weekPages = 20_000
private const val weekCenter = weekPages / 2

/** 時間割: a dated week. Blocks come from Core's `TimetablePage` for
 * Monday–Friday and the weekend days Core adds, whatever quarter the week is
 * in; a phone shows five days at a time and the rest scroll into view within
 * the week, a pull past the first or last day turning the week (slotledger
 * e6w43h). The week chip opens a picker that names each week's quarter
 * (`TimetableYear`). A long press marks one session as an exam, a quiz or
 * 休講 (choosing the checked mark again makes it a plain class); the header
 * exports the quarter as an .ics. A weekly event is added from 「＋」
 * (today) or a long press on an empty cell (that day and periods), and a
 * long press on one opens it to edit or delete; adding and planning courses
 * stay on desktop. */
@Composable
fun TimetableScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    // Weeks are a pager's pages around the week first shown; the shown week is
    // the page the pager rests on.
    val anchor = rememberSaveable { monday(Format.today()) }
    val pager = rememberPagerState(initialPage = weekCenter) { weekPages }
    fun mondayOf(page: Int): LocalDate = anchor.plusWeeks((page - weekCenter).toLong())
    fun pageOf(date: LocalDate): Int = weekCenter + ChronoUnit.WEEKS.between(anchor, monday(date)).toInt()
    val monday by remember { derivedStateOf { mondayOf(pager.settledPage) } }
    val weekRevision = model.timetableWeeks.revision
    val week = model.timetableWeeks[monday]
    val axis = week?.axis ?: model.lastTimetableAxis
    var yearSnapshot by remember { mutableStateOf<TimetableYearSnapshot?>(null) }
    var picker by remember { mutableStateOf(false) }
    var eventForm by remember { mutableStateOf<EventRequest?>(null) }
    // A day to bring into view once its week is read: today, or a date a
    // link opened.
    var focus by remember { mutableStateOf<LocalDate?>(null) }
    // The grid's fade for a jump, and for every week change when the system
    // asks for less motion (slotledger `approach/motion-course-zoom`).
    val fade = remember { Animatable(1f) }
    var jumps by remember { mutableIntStateOf(0) }
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { model.open(SyncView.Timetable) }
    // The page opens on Core's week for today, and follows it when that
    // changes (midnight, a weekend day the week now shows) unless the person
    // moved to another week.
    val opening = model.timetableMonday
    var followed by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(opening) {
        val last = followed?.let(LocalDate::parse)
        if (last == null || mondayOf(pager.settledPage) == last) {
            pager.scrollToPage(pageOf(opening))
            focus = Format.today()
        }
        followed = opening.toString()
    }
    LaunchedEffect(navigator.timetableDate) {
        val date = navigator.timetableDate?.let(LocalDate::parse) ?: return@LaunchedEffect
        pager.scrollToPage(pageOf(date))
        focus = date
        navigator.timetableDate = null
    }
    val requestedMonday = monday
    LaunchedEffect(requestedMonday, weekRevision) {
        if (monday != requestedMonday || model.timetableWeeks.revision != weekRevision) return@LaunchedEffect
        val loaded = model.week(requestedMonday) ?: return@LaunchedEffect
        currentCoroutineContext().ensureActive()
        if (monday != requestedMonday || model.timetableWeeks.revision != weekRevision) return@LaunchedEffect
        model.lastTimetableAxis = loaded.axis
        val number = model.academicYear(requestedMonday) ?: return@LaunchedEffect
        val snapshot = yearSnapshot
        if (snapshot == null || snapshot.calendar.year != number || snapshot.revision != weekRevision ||
            snapshot.calendar.quarters.isEmpty()
        ) {
            val calendar = model.timetableYear(number)
            currentCoroutineContext().ensureActive()
            if (monday == requestedMonday && model.timetableWeeks.revision == weekRevision && calendar != null) {
                yearSnapshot = TimetableYearSnapshot(calendar, weekRevision)
            }
        }
    }
    PageRelease.Ticks(pager)
    val haptics = LocalHapticFeedback.current
    // The neighbouring week glides in as a swipe would; a jump further (the
    // picker, 今日) or any change with less motion fades.
    fun go(to: LocalDate) {
        val page = pageOf(to)
        scope.launch {
            if (!reduced && abs(page - pager.targetPage) == 1) {
                pager.animateScrollToPage(page, animationSpec = PageRelease.spring())
            } else if (page != pager.targetPage) {
                val jump = ++jumps
                try {
                    fade.animateTo(0f, Motion.fast())
                    pager.scrollToPage(page)
                } finally {
                    // A drag or a glide that cuts the fade short still brings
                    // the grid back; a newer jump brings it back itself.
                    if (jump == jumps) scope.launch { fade.animateTo(1f, Motion.fast()) }
                }
            }
        }
    }
    // Weeks counted from the one the pager heads for; a turn ticks as a
    // swipe does.
    fun turn(weeks: Int) {
        if (weeks != 0) PageRelease.tick(haptics)
        go(mondayOf(pager.targetPage + weeks))
    }
    // One instance for every page, so a settle that only moves which week is
    // shown recomposes no unchanged week (strong skipping compares it by
    // identity).
    val latestTurn by rememberUpdatedState(::turn)
    val step = remember { { weeks: Long -> latestTurn(weeks.toInt()) } }
    val density = LocalDensity.current
    // With less motion the grid stays put under the finger and the release
    // fades to the week it chose.
    var travel by remember { mutableFloatStateOf(0f) }
    val still = rememberDraggableState { travel += it }
    // A pull past a scrolled week's first or last day reaches the weeks
    // through nested scrolling; with less motion it is counted here too.
    val pulls = remember(reduced) {
        object : NestedScrollConnection {
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (reduced) travel += available.x
                return Offset.Zero
            }

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
                if (reduced && travel != 0f) {
                    turn(PageRelease.step(travel, available.x, pager.layoutInfo.pageSize.toFloat(), density))
                    travel = 0f
                }
                return Velocity.Zero
            }
        }
    }
    val year = yearSnapshot?.calendar
    val shownWeek = year?.weeks?.firstOrNull { it.monday == Format.civil(monday) }
    val exportTerm = shownWeek?.term?.takeIf { yearSnapshot?.revision == weekRevision }

    // No pull to refresh: opening the page renews the grid's data, and a
    // vertical pull would fight the week swipe.
    Column(
        Modifier
            .fillMaxSize()
            .background(Theme.colors.bg)
            .windowInsetsPadding(WindowInsets.statusBars)
            .padding(bottom = Theme.space4),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        Column(Modifier.padding(horizontal = Theme.space6), verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
            TimetableHeader(
                monday, week?.agendas?.size ?: 5, year, exportTerm,
                openPicker = { picker = true },
                toToday = {
                    focus = Format.today()
                    go(model.timetableMonday)
                },
                addEvent = { eventForm = EventRequest.New(Format.today()) },
            )
            GuideTip("timetable-marks", "timetable.longPressAClassTo")
        }
        // Period rows share the height the screen leaves, so the week fits
        // without scrolling; past the floor (a tablet on its side, split
        // screen) the grid scrolls instead of cutting off the last periods.
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val gridHeight = maxHeight
            HorizontalPager(
                state = pager,
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer { alpha = fade.value }
                    .nestedScroll(pulls)
                    .draggable(
                        still, Orientation.Horizontal, enabled = reduced,
                        onDragStarted = { travel = 0f },
                        onDragStopped = { velocity ->
                            turn(PageRelease.step(travel, velocity, pager.layoutInfo.pageSize.toFloat(), density))
                        },
                    ),
                // Passing weeks reach the screen's edge (never the rail beside
                // the page on a tablet); at rest a neighbour never peeks in.
                contentPadding = PaddingValues(horizontal = Theme.space6),
                pageSpacing = weekGap,
                beyondViewportPageCount = 1,
                verticalAlignment = Alignment.Top,
                userScrollEnabled = !reduced,
                flingBehavior = PageRelease.flingBehavior(pager),
                key = { it },
            ) { page ->
                // The neighbours draw from the weeks already read around this
                // one (a skeleton otherwise), so a swipe shows the next week
                // coming in.
                val start = mondayOf(page)
                val data = model.timetableWeeks[start]
                val pageAxis = data?.axis ?: axis
                val length = pageAxis?.length ?: 12.5
                val rowHeight = maxOf(minimumRow, floor(((gridHeight - dayHeaderHeight).value / length)).dp)
                val shown = start == monday
                Grid(
                    start, data, pageAxis, rowHeight, maxWidth - Theme.space6 * 2,
                    step = step.takeIf { shown },
                    focus = focus.takeIf { shown },
                    focused = { focus = null },
                    addEvent = { day, periods -> eventForm = EventRequest.New(day, periods) },
                    openEvent = { eventForm = EventRequest.Stored(it) },
                    modifier = Modifier.verticalScroll(rememberScrollState()),
                )
            }
        }
    }
    if (picker) {
        WeekPicker(year, monday, dismiss = { picker = false }) { picked ->
            picker = false
            go(picked)
        }
    }
    eventForm?.let { request -> EventDialog(request) { eventForm = null } }
}

private data class TimetableYearSnapshot(val calendar: TimetableYear, val revision: Long)

/** The Monday of [date]'s week. Which week the page opens on for today is
 * Core's (`AppModel.timetableMonday`). */
fun monday(date: LocalDate): LocalDate = date.minusDays((date.dayOfWeek.value - 1).toLong())

/** A week: the period column stays, the day columns beside it scroll when
 * the week has more days than one screen shows (five on a phone, more where
 * they fit at [minimumColumn]). The days rest on a whole column; a week
 * leaves its place scrolled back to Monday. */
@Composable
private fun Grid(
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
    val current = model.today?.takeIf { it.phase == TodayPhase.IN_CLASS }?.hero?.occurrence?.key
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

/** One cell per teaching block under the classes: a long press offers a
 * weekly event there, as a right click on the desktop timetable does. */
@Composable
private fun EmptyCells(axis: TimetableAxis, rowHeight: Dp, addEvent: (ByteArray) -> Unit) {
    Box(Modifier.fillMaxSize()) {
        for (row in axis.rows) {
            val periods = row.periods?.takeIf { it.size == 2 } ?: continue
            key(row.top) {
                var menu by remember { mutableStateOf(false) }
                Box(
                    Modifier
                        .offset(y = rowHeight * row.top.toFloat())
                        .fillMaxWidth()
                        .height(rowHeight * (row.bottom - row.top).toFloat())
                        // Taps and drags pass on to the pager; only a long press stays.
                        .pointerInput(Unit) { detectTapGestures(onLongPress = { menu = true }) },
                ) {
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(
                            text = { Text(t("timetable.addWeeklyEventHere")) },
                            leadingIcon = { Icon(Icons.Rounded.Add, null) },
                            onClick = {
                                menu = false
                                addEvent(periods)
                            },
                        )
                    }
                }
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
