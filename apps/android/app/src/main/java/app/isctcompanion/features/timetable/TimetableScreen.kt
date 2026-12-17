package app.isctcompanion.features.timetable

import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.Skeleton
import app.isctcompanion.design.Loading
import app.isctcompanion.design.Motion
import app.isctcompanion.design.LocalReducedMotion
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.core.Animatable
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
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DatedAgenda
import app.isctcompanion.core.Occurrence
import app.isctcompanion.core.TimetablePage
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.TimetableAxis
import app.isctcompanion.core.TimetableYear
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.core.deleteEvent
import app.isctcompanion.core.timetableHome
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.temporal.TemporalAdjusters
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
/** Pages enough for any week a person reaches; the first one shown sits in
 * the middle. */
private const val weekPages = 20_000
private const val weekCenter = weekPages / 2

/** 時間割: a dated week of classes and weekly events. Blocks come from Core's
 * `TimetablePage`, whatever quarter the week is in: Monday to Friday, and the
 * weekend when something is on it. The week chip opens a picker that names
 * each week's quarter (`TimetableYear`). A long press on a class marks one
 * session as an exam, a quiz or 休講 (choosing the checked mark again makes
 * it a plain class) or changes its room; on an empty cell it adds a weekly
 * event there, on an event it edits or deletes it. The header exports the
 * quarter as an .ics. Adding and planning courses stay on desktop. */
@Composable
fun TimetableScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    // Weeks are a pager's pages around the week first shown; the shown week is
    // the page the pager rests on.
    val anchor = rememberSaveable { startOfWeek(Format.today()) }
    val pager = rememberPagerState(initialPage = weekCenter) { weekPages }
    fun mondayOf(page: Int): LocalDate = anchor.plusWeeks((page - weekCenter).toLong())
    fun pageOf(date: LocalDate): Int = weekCenter + ChronoUnit.WEEKS.between(anchor, startOfWeek(date)).toInt()
    val monday by remember { derivedStateOf { mondayOf(pager.settledPage) } }
    val weekRevision = model.timetableWeeks.revision
    val week = model.timetableWeeks[monday]
    val axis = week?.axis ?: model.lastTimetableAxis
    var yearSnapshot by remember { mutableStateOf<TimetableYearSnapshot?>(null) }
    var picker by remember { mutableStateOf(false) }
    var event by remember { mutableStateOf<EventRequest?>(null) }
    var room by remember { mutableStateOf<CourseRoomRequest?>(null) }
    var deleting by remember { mutableStateOf<Occurrence?>(null) }
    // The grid's fade for a jump, and for every week change when the system
    // asks for less motion (slotledger `approach/motion-course-zoom`).
    val fade = remember { Animatable(1f) }
    var jumps by remember { mutableIntStateOf(0) }
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { model.open(SyncView.Timetable) }
    // The week 今日 goes to (Core's `TimetableHome`): this one, or the coming
    // one from an empty weekend. The page opens there unless a link names a day.
    val today = Format.today()
    var home by rememberSaveable { mutableStateOf(startOfWeek(today)) }
    var placed by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(navigator.timetableDate) {
        val date = navigator.timetableDate ?: return@LaunchedEffect
        placed = true
        pager.scrollToPage(pageOf(LocalDate.parse(date)))
        navigator.timetableDate = null
    }
    LaunchedEffect(today, weekRevision) {
        home = model.timetableHome(today) ?: return@LaunchedEffect
        if (!placed) {
            placed = true
            pager.scrollToPage(pageOf(home))
        }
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
    val density = LocalDensity.current
    // With less motion the grid stays put under the finger and the release
    // fades to the week it chose.
    var travel by remember { mutableFloatStateOf(0f) }
    val still = rememberDraggableState { travel += it }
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
                monday, dayCount(week), year, exportTerm,
                atThisWeek = monday == home,
                openPicker = { picker = true },
                toToday = { go(home) },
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
                Grid(
                    start, data, pageAxis, rowHeight,
                    step = if (start == monday) ({ weeks -> turn(weeks.toInt()) }) else null,
                    actions = BlockActions(
                        addEvent = { day, periods -> event = EventRequest.New(day, periods) },
                        editEvent = { event = EventRequest.Edit(it.id) },
                        deleteEvent = { deleting = it },
                        changeRoom = { room = it },
                    ),
                    modifier = Modifier.verticalScroll(rememberScrollState()),
                )
            }
        }
    }
    if (picker) {
        WeekPicker(year, monday, home, dismiss = { picker = false }) { picked ->
            picker = false
            go(picked)
        }
    }
    event?.let { request -> WeeklyEventDialog(request) { event = null } }
    room?.let { request -> CourseRoomDialog(request) { room = null } }
    deleting?.let { block ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text(t("courses.deleteTitle", "title" to block.title)) },
            confirmButton = {
                TextButton(onClick = {
                    deleting = null
                    scope.launch { model.deleteEvent(block.id) }
                }) { Text(t("common.delete"), color = Theme.colors.danger) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text(t("common.cancel")) } },
        )
    }
}

private data class TimetableYearSnapshot(val calendar: TimetableYear, val revision: Long)

/** Monday to Friday, and the weekend as far as something is on it. */
private fun dayCount(week: TimetablePage?): Int =
    maxOf(5, (week?.agendas?.indexOfLast { it.occurrences.isNotEmpty() } ?: 0) + 1)

/** The Monday of the week [date] is in. */
private fun startOfWeek(date: LocalDate): LocalDate = date.with(TemporalAdjusters.previousOrSame(DayOfWeek.MONDAY))

@Composable
private fun Grid(
    monday: LocalDate,
    week: TimetablePage?,
    axis: TimetableAxis?,
    rowHeight: Dp,
    step: ((Long) -> Unit)?,
    actions: BlockActions,
    modifier: Modifier,
) {
    val model = LocalModel.current
    val days = List(dayCount(week)) { monday.plusDays(it.toLong()) }
    val height = rowHeight * (axis?.length ?: 12.5).toFloat()
    val today = Format.today()
    val current = model.today?.takeIf { it.phase == TodayPhase.IN_CLASS }?.hero?.occurrence?.key
    Column(modifier, verticalArrangement = Arrangement.spacedBy(Theme.space3)) {
        // On the shown week the days read as its range and carry, for a
        // screen reader, the neighbouring weeks a swipe turns to.
        Row(
            step?.let { turn ->
                Modifier.semantics(mergeDescendants = true) {
                    contentDescription = weekDateRange(monday, days.size)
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
            horizontalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            Spacer(Modifier.width(periodWidth))
            for (day in days) DayHeader(day, day == today, Modifier.weight(1f))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            PeriodColumn(axis, rowHeight, Modifier.width(periodWidth).height(height))
            for (day in days) {
                val agenda = week?.agendas?.firstOrNull { it.date == Format.civil(day) }
                DayColumn(
                    day, agenda, day == today, week, axis, rowHeight, current, actions,
                    modifier = Modifier.weight(1f).height(height),
                )
            }
        }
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
    day: LocalDate,
    agenda: DatedAgenda?,
    today: Boolean,
    week: TimetablePage?,
    axis: TimetableAxis?,
    rowHeight: Dp,
    current: String?,
    actions: BlockActions,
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
            EmptyCells(day, blocks, axis, rowHeight, actions.addEvent)
            // The first read of a week draws placeholder blocks, then fades in.
            Loading(week != null, placeholder = { DaySkeleton(axis, rowHeight) }) {
                Box(Modifier.fillMaxSize()) {
                    for (block in blocks) key(block.key) {
                        Block(block, axis, rowHeight, width, block.key == current, actions)
                    }
                }
            }
            if (today) NowLine(axis, rowHeight)
        }
    }
}

/** One cell per teaching block under the classes: a long press offers a
 * weekly event there, as a right click on the desktop timetable does. A
 * screen reader finds the cells nothing covers. */
@Composable
private fun EmptyCells(
    day: LocalDate,
    blocks: List<Occurrence>,
    axis: TimetableAxis,
    rowHeight: Dp,
    addEvent: (LocalDate, ByteArray) -> Unit,
) {
    val haptics = LocalHapticFeedback.current
    val add = t("timetable.addWeeklyEventHere")
    Box(Modifier.fillMaxSize()) {
        for (row in axis.rows) {
            val periods = row.periods?.takeIf { it.size == 2 } ?: continue
            key(row.top) {
                var menu by remember { mutableStateOf(false) }
                val covered = blocks.any { it.startTime < row.endTime && it.endTime > row.startTime }
                val place = listOfNotNull(Format.dayTitle(Format.civil(day)), Format.periods(periods)).joinToString(", ")
                val addHere by rememberUpdatedState { addEvent(day, periods) }
                Box(
                    Modifier
                        .offset(y = rowHeight * row.top.toFloat())
                        .fillMaxWidth()
                        .height(rowHeight * (row.bottom - row.top).toFloat())
                        // Taps and drags pass on to the pager; only a long press stays.
                        .pointerInput(Unit) {
                            detectTapGestures(onLongPress = {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                menu = true
                            })
                        }
                        .then(
                            if (covered) Modifier
                            else Modifier.semantics {
                                contentDescription = place
                                onClick(add) {
                                    addHere()
                                    true
                                }
                            },
                        ),
                ) {
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(
                            text = { Text(add) },
                            leadingIcon = { Icon(Icons.Rounded.Add, null) },
                            onClick = {
                                menu = false
                                addHere()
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
