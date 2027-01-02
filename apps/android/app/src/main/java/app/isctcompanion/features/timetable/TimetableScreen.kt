package app.isctcompanion.features.timetable

import app.isctcompanion.design.ReadFailure
import app.isctcompanion.core.rememberCoreRead
import app.isctcompanion.design.Motion
import app.isctcompanion.design.LocalReducedMotion
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.core.Animatable
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.unit.Velocity
import androidx.compose.foundation.gestures.Orientation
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
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.TimetablePage
import app.isctcompanion.core.SyncView
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.Theme
import java.time.LocalDate
import kotlin.math.floor
import kotlinx.coroutines.launch

private val minimumRow = 30.dp
/** Space between two weeks while they pass: past the page's side margin, so
 * a neighbour never peeks in at rest. */
private val weekGap = 24.dp
/** Weekday letters and date circles above the columns, plus their gap. */
private val dayHeaderHeight = 54.dp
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
 * exports the quarter as an .ics. A weekly event is added from a long press
 * on an empty cell (that day and periods), and a long press on one opens it to
 * edit or delete; adding and planning courses stay on desktop. */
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
    val weekRevision = model.timetable.weeks.revision
    val week = model.timetable.weeks[monday]
    val axis = week?.axis ?: model.timetable.lastAxis
    var picker by remember { mutableStateOf(false) }
    var eventForm by rememberSaveable { mutableStateOf<EventRequest?>(null) }
    // A day to bring into view once its week is read: today, or a date a
    // link opened.
    var focus by remember { mutableStateOf<LocalDate?>(null) }
    // The grid's fade for a jump, and for every week change when the system
    // asks for less motion (slotledger `approach/motion-course-zoom`).
    val fade = remember { Animatable(1f) }
    var jumps by remember { mutableIntStateOf(0) }
    val reduced = LocalReducedMotion.current
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { model.sync.open(SyncView.Timetable) }
    // The page opens on Core's week for today, and follows it when that
    // changes (midnight, a weekend day the week now shows) unless the person
    // moved to another week.
    val opening = model.timetable.openingMonday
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
    val weekRead = rememberCoreRead(Unit, follows = monday to weekRevision) { it.timetable.readWeek(monday) }
    val yearRead = rememberCoreRead(Unit, follows = monday) { it.timetable.yearOf(monday) }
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
    val year = yearRead.value
    val shownWeek = year?.weeks?.firstOrNull { it.monday == Format.civil(monday) }
    val exportTerm = shownWeek?.term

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
                    go(model.timetable.openingMonday)
                },
            )
            ReadFailure(weekRead, yearRead)
            GuideTip("timetable-long-press", "timetable.longPressToMarkOrAdd")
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
                val data = model.timetable.weeks[start]
                val pageAxis = data?.axis ?: axis
                val length = pageAxis?.length ?: 12.5
                val rowHeight = maxOf(minimumRow, floor(((gridHeight - dayHeaderHeight).value / length)).dp)
                val shown = start == monday
                WeekGrid(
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

/** The Monday of [date]'s week. Which week the page opens on for today is
 * Core's (`AppModel.timetableMonday`). */
fun monday(date: LocalDate): LocalDate = date.minusDays((date.dayOfWeek.value - 1).toLong())
