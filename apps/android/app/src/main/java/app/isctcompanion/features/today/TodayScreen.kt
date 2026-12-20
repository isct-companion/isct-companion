package app.isctcompanion.features.today

import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.AnnouncementBanners
import app.isctcompanion.design.InlineDisclosure
import app.isctcompanion.design.SkeletonRows
import app.isctcompanion.design.Skeleton
import app.isctcompanion.design.PageRelease
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.DraggableAnchors
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.anchoredDraggable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.overscroll
import androidx.compose.foundation.rememberOverscrollEffect
import kotlin.math.abs
import app.isctcompanion.features.assignments.todayAssignments
import app.isctcompanion.design.t
import app.isctcompanion.core.OccurrenceKind
import app.isctcompanion.core.SchoolAuthProfile
import androidx.compose.ui.zIndex
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.ExamView
import app.isctcompanion.core.MaterialItem
import app.isctcompanion.core.RecentItem
import app.isctcompanion.core.RecentKind
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.TodayClass
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.core.TodayView
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Card
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.DeadlineLink
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.DeadlineRow
import app.isctcompanion.design.ExamConflictLabel
import app.isctcompanion.design.Format
import app.isctcompanion.design.PageSubtitle
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.MaterialRow
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.features.schoolstatus.FirstLoadCard
import app.isctcompanion.features.schoolstatus.SyncProblemBanner
import app.isctcompanion.features.schoolstatus.SyncRingButton
import app.isctcompanion.features.map.RoomMapButton
import app.isctcompanion.features.schoolstatus.showsLoading
import app.isctcompanion.features.schoolstatus.problem
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.CountingText
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.nowTint
import app.isctcompanion.design.tabular
import java.time.Instant
import kotlinx.coroutines.launch

/** 今日: what Core chose for this moment (the class in progress or tonight's
 * deadline), the stack of the next classes, then the quarter's assignments.
 * The shell renders `TodayView` and `AssignmentBoard` in order and never
 * sorts or filters. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TodayScreen() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val navigator = LocalNavigator.current
    val now = rememberMinute()
    LaunchedEffect(Unit) { model.open(SyncView.Today) }
    TabPage(
        t("common.today"),
        actions = {
            // How to print on the campus printer, and a file to print.
            val printLabel = t("campusPrint.guide.title")
            Box(
                Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .clickable(role = Role.Button) { navigator.openPrintGuide() }
                    .semantics { contentDescription = printLabel },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Rounded.Print, null, tint = Theme.colors.accent)
            }
            // The whole campus, to look a building or room up.
            RoomMapButton(null, Modifier.clip(CircleShape)) {
                Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) {
                    Icon(Icons.Rounded.Map, null, tint = Theme.colors.accent)
                }
            }
            SyncRingButton()
        },
        onRefresh = { model.refreshFromSchool() },
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10)) {
            item(key = "today") {
                Column(verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
                    PageSubtitle(subtitle(model.today))
                    AnnouncementBanners(model.announcements?.items.orEmpty()) { id -> scope.launch { model.dismissAnnouncement(id) } }
                    val problem = model.syncSnapshot?.problem
                    val failure = model.problem
                    if (failure != null) {
                        NoticeBanner(failure, Theme.colors.dangerSoft) {
                            TextButton(onClick = model::dismissProblem) { Text(t("common.close")) }
                        }
                    } else if (problem != null) {
                        SyncProblemBanner(problem)
                    }
                    if (model.needsAccount) ConnectCard { navigator.openSettings(SchoolAuthProfile.SCIENCE) }
                    model.syncSnapshot?.let { snapshot ->
                        if (snapshot.showsLoading &&
                            model.today?.hasAcademicRecords != true
                        ) {
                            FirstLoadCard(snapshot)
                        }
                    }
                    val today = model.today
                    if (today != null) {
                        TodayContent(today, now)
                    } else if (!model.needsAccount) {
                        // Before Core's first answer: the shape of a class card and a list.
                        Skeleton(Modifier.fillMaxWidth().height(140.dp), RoundedCornerShape(Theme.radiusPanel))
                        SkeletonRows(3)
                    }
                }
            }
            if (model.today != null) todayAssignments(model.board, now) { navigator.openRecord() }
        }
    }
}

private fun subtitle(today: TodayView?): String {
    today ?: return ""
    val parts = mutableListOf(Format.dayTitle(today.date))
    if (today.noClasses) {
        parts.add(today.calendarNotice ?: t("common.holiday"))
    } else {
        today.teachingWeek?.let { parts.add(t("today.quarterWeek", "quarter" to Format.quarter(today.term), "week" to it)) }
    }
    return parts.joinToString(" · ")
}

@Composable
private fun TodayContent(today: TodayView, now: Instant) {
    when (today.phase) {
        TodayPhase.BEFORE_CLASSES, TodayPhase.BETWEEN_CLASSES -> {
            ClassStack(today.upcoming, now)
            UpcomingExams(today.upcomingExams)
        }
        TodayPhase.IN_CLASS -> {
            today.hero?.let { CurrentClassHero(it, now) }
            if (today.classMaterials.isNotEmpty() || today.classAssignments.isNotEmpty()) {
                SectionLabel(t("today.thisClass"))
                ThisClassCard(today.classMaterials, today.classAssignments, now)
            }
            ClassStack(today.upcoming, now)
        }
        TodayPhase.AFTER_CLASSES -> {
            today.deadlineHero?.let { TonightHero(it, now) }
            ClassStack(today.upcoming, now)
            UpcomingExams(today.upcomingExams)
        }
        TodayPhase.NO_CLASSES -> {
            UpcomingExams(today.upcomingExams)
            ClassStack(today.upcoming, now)
        }
    }
    if (today.recent.isNotEmpty()) {
        RecentLabel()
        RecentFeed(today.recent, today.moreRecent)
    }
}

/** Rows of 新着's fold added each time the list reaches its end. */
private const val RECENT_PAGE = 30

/** Core's first recent items, and the rest in a fold. The open fold adds a
 * page at a time as the list scrolls to its end: hundreds of rows never lay
 * out at once. */
@Composable
private fun RecentFeed(first: List<RecentItem>, more: List<RecentItem>) {
    RecentCard(first)
    if (more.isEmpty()) return
    InlineDisclosure(t("common.countMore", "count" to more.size)) {
        var shown by rememberSaveable { mutableIntStateOf(RECENT_PAGE) }
        RecentCard(more.take(shown))
        if (shown < more.size) {
            // Its clipped bounds are empty until the page scrolls to it.
            Box(
                Modifier.fillMaxWidth().height(1.dp).onGloballyPositioned { spot ->
                    if (spot.boundsInWindow().height > 0f) shown = (shown + RECENT_PAGE).coerceAtMost(more.size)
                },
            )
        }
    }
}

/** 新着's label, with read all at its trailing end. */
@Composable
private fun RecentLabel() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Box(Modifier.weight(1f)) { SectionLabel(t("today.new")) }
        TextButton(
            onClick = { scope.launch { model.markAllRecentSeen() } },
            modifier = Modifier.padding(end = Theme.space2, top = Theme.space4),
        ) {
            Text(t("today.markAllAsRead"), fontWeight = FontWeight.SemiBold)
        }
    }
}

// Class stack

private val stackCardHeight = 150.dp
/** How far each card behind shows below the one in front. */
private val stackStep = 16.dp
/** How much narrower each card behind is. */
private const val stackShrink = 0.07f
/** How far a pull brings the next card all the way forward. */
private val stackTurn = 60.dp

/** The next class and up to two after it (Core's `upcoming`), stacked like
 * grouped notifications: swipe up for the next card, down to go back. The
 * stack keeps one height, so the page never moves while it turns, and it
 * takes every vertical drag that starts on it: past either end the stack
 * only stretches (the platform's overscroll), so the drag never reaches the
 * list's scrolling or its pull to refresh. */
@Composable
private fun ClassStack(items: List<TodayClass>, now: Instant) {
    if (items.isEmpty()) return
    val turn = with(LocalDensity.current) { stackTurn.toPx() }
    // Card `i` rests at offset -i × turn: pulling up brings later cards. Only
    // the cards beside the one at rest are anchors, so a drag turns one card,
    // as on iOS.
    fun beside(card: Int) = DraggableAnchors {
        for (i in (card - 1).coerceAtLeast(0)..(card + 1).coerceAtMost(items.lastIndex)) i at -i * turn
    }
    // The card in front survives leaving 今日 for the map or a course, as on
    // iOS, where the page stays under them; other classes start at the first.
    var front by rememberSaveable(items.firstOrNull()?.startsAt, items.size) { mutableIntStateOf(0) }
    val stack = remember(items.firstOrNull()?.startsAt, items.size, turn) {
        val start = front.coerceIn(0, items.lastIndex)
        AnchoredDraggableState(start, beside(start))
    }
    LaunchedEffect(stack, stack.settledValue) {
        stack.updateAnchors(beside(stack.settledValue))
        front = stack.settledValue
    }
    val interactions = remember { MutableInteractionSource() }
    val index = stack.targetValue.coerceAtMost(items.lastIndex)
    // Where the stack stands, in cards: whole at rest, between two while a
    // drag brings the next or previous card in.
    val position = -stack.offset / turn
    val overscroll = rememberOverscrollEffect()
    PageRelease.Ticks(stack, interactions)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { SectionLabel(stackTitle(items[index], index == 0, now)) }
        if (items.size > 1) {
            Text(
                "${index + 1} / ${items.size}", style = MaterialTheme.typography.bodySmall.tabular(),
                color = Theme.colors.muted, modifier = Modifier.padding(end = Theme.space2),
            )
        }
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(stackCardHeight + stackStep * minOf(items.size - 1, 2))
            .overscroll(overscroll)
            .anchoredDraggable(
                stack, Orientation.Vertical,
                interactionSource = interactions,
                overscrollEffect = overscroll,
                // A tap while a card still settles reaches the card or its
                // map button; by default it would only stop the settle, and
                // quick taps kept restarting it. A drag still catches it.
                startDragImmediately = false,
                flingBehavior = PageRelease.flingBehavior(stack),
            ),
    ) {
        val height = with(LocalDensity.current) { stackCardHeight.toPx() }
        val step = with(LocalDensity.current) { stackStep.toPx() }
        items.forEachIndexed { at, item ->
            val depth = at - position
            Box(
                Modifier
                    .zIndex(items.size - abs(depth))
                    .graphicsLayer {
                        translationY = when {
                            depth < 0 -> depth * height / 3
                            else -> depth * step
                        }
                        val scale = if (depth <= 0) 1f else 1f - depth * stackShrink
                        scaleX = scale
                        scaleY = scale
                        transformOrigin = TransformOrigin(0.5f, 0f)
                        alpha = when {
                            depth <= -1 -> 0f
                            depth < 0 -> 1 + depth
                            else -> 1f
                        }
                    },
            ) {
                StackCard(item, now, leads = at == 0, enabled = at == index, zoom = "stack-$at")
                if (depth > 0) {
                    // Cards behind dim a little per level, so the stack reads as layers.
                    Box(
                        Modifier
                            .matchParentSize()
                            .clip(RoundedCornerShape(Theme.radiusPanel))
                            .background(Color.Black.copy(alpha = (0.04f * depth).coerceAtMost(0.1f))),
                    )
                }
            }
        }
    }
}

/** The card's day, said once above the stack: 次の授業 for the first class
 * still to come today, then today, tomorrow or the date. */
@Composable
private fun stackTitle(item: TodayClass, first: Boolean, now: Instant): String {
    val exam = item.occurrence.kind == OccurrenceKind.EXAM
    val date = Format.civilDate(item.occurrence.date)
    val today = Format.today(now)
    return when (date) {
        today -> if (first) t(if (exam) "today.nextExam" else "today.nextClass") else t("today.laterToday")
        today.plusDays(1) -> t(if (exam) "today.tomorrowsExam" else "today.tomorrowsClass")
        else -> Format.dayTitle(item.occurrence.date)
    }
}

/** One class in the stack: periods, start time and room in large figures, and
 * how long until it starts while that is today. */
@Composable
private fun StackCard(item: TodayClass, now: Instant, leads: Boolean, enabled: Boolean, zoom: String) {
    val tint = courseColor(item.occurrence.color)
    val navigator = LocalNavigator.current
    val id = item.occurrence.courseId
    val exam = item.occurrence.kind == OccurrenceKind.EXAM
    val quiz = exam && item.occurrence.quiz == true
    val starts = Format.date(item.startsAt)
    val today = starts?.let { Format.tokyo(it).toLocalDate() == Format.today(now) } == true
    Box(
        Modifier
            .fillMaxWidth()
            .height(stackCardHeight)
            .courseZoomSource(zoom.takeIf { enabled && id != null })
            .shadow(6.dp, RoundedCornerShape(Theme.radiusPanel))
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .background(Theme.colors.surface),
    ) {
        Hero(
            Modifier.fillMaxHeight().nowTint(tint, Theme.colors, RoundedCornerShape(Theme.radiusPanel)),
            onClick = id?.takeIf { enabled }?.let { { navigator.openCourse(it, zoom) } },
        ) {
            HeroLine(listOfNotNull(if (quiz) t("common.quiz") else if (exam) t("common.exam") else null, Format.periods(item.periods)).joinToString(" · "), if (exam) Theme.colors.warn else tint) {
                if (leads && today) {
                    val minutes = maxOf(Format.minutes(starts, now), 0)
                    Tag(
                        if (minutes < 60) t("today.countMinLeft", "count" to minutes) else Format.time(starts),
                        color = if (exam) Theme.colors.warn else tint, soft = Theme.colors.surface, counting = true,
                    )
                }
            }
            // The map button sits over the card here, beside the room.
            Row(
                Modifier.padding(end = 44.dp),
                verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Theme.space6),
            ) {
                Text(
                    item.occurrence.startTime, fontWeight = FontWeight.Bold,
                    style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink, maxLines = 1,
                )
                Text(
                    item.occurrence.roomLabel, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold,
                    color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(bottom = Theme.space2),
                )
            }
            Text(
                item.occurrence.title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        // Over the card, not inside it: a button cannot sit inside the
        // button that opens the course. Only the front card's is live, and
        // nothing shows until Core can place the room.
        if (enabled) {
            RoomMapButton(
                item.occurrence.room,
                Modifier.align(Alignment.CenterEnd).padding(end = Theme.space3).size(44.dp).clip(CircleShape),
            ) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(36.dp).clip(CircleShape).background(Theme.colors.surface), contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Map, null, tint = Theme.colors.accent, modifier = Modifier.size(18.dp))
                    }
                }
            }
        }
    }
}

// Heroes

/** A hero card; [surface] is its background, the 'now' tint for a class. */
@Composable
private fun Hero(
    surface: Modifier,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Column(
        surface
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(Theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(Theme.space5),
    ) { content() }
}

@Composable
private fun HeroLine(text: String, tint: Color, trailing: @Composable () -> Unit = {}) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = tint,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        trailing()
    }
}

/** The current class card's zoom id; one hero shows at a time. */
private const val HERO_ZOOM = "hero"

/** In class: minutes left, progress and end time. */
@Composable
private fun CurrentClassHero(item: TodayClass, now: Instant) {
    val tint = courseColor(item.occurrence.color)
    val starts = Format.date(item.startsAt) ?: now
    val ends = Format.date(item.endsAt) ?: now
    val total = maxOf(ends.toEpochMilli() - starts.toEpochMilli(), 1L)
    val progress = ((now.toEpochMilli() - starts.toEpochMilli()).toFloat() / total).coerceIn(0f, 1f)
    val navigator = LocalNavigator.current
    val id = item.occurrence.courseId
    Hero(
        Modifier
            .courseZoomSource(HERO_ZOOM.takeIf { id != null })
            .nowTint(tint, Theme.colors, RoundedCornerShape(Theme.radiusPanel)),
        onClick = id?.let { { navigator.openCourse(it, HERO_ZOOM) } },
    ) {
        HeroLine(
            listOfNotNull(
                when {
                    item.occurrence.kind != OccurrenceKind.EXAM -> t("today.inClass")
                    item.occurrence.quiz == true -> t("today.quizInProgress")
                    else -> t("today.examInProgress")
                },
                Format.periods(item.periods), item.occurrence.roomLabel,
            ).filter { it.isNotEmpty() }.joinToString(" · "),
            tint,
        ) {
            Text(
                t("today.untilTime", "time" to item.occurrence.endTime), style = MaterialTheme.typography.bodyMedium.tabular(),
                fontWeight = FontWeight.SemiBold, color = tint,
            )
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            // The figure sits where the language puts the count: あと 45 分,
            // 45 min left, 还剩 45 分钟.
            val words = t("today.countMinLeft").split("{{count}}").map { it.trim() }
            words.first().takeIf { it.isNotEmpty() }?.let {
                Text(it, style = MaterialTheme.typography.titleLarge, color = Theme.colors.ink, modifier = Modifier.padding(bottom = Theme.space4))
            }
            CountingText(
                "${maxOf(Format.minutes(ends, now), 0)}", fontWeight = FontWeight.Bold,
                style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink,
            )
            words.getOrNull(1)?.takeIf { it.isNotEmpty() }?.let {
                Text(it, style = MaterialTheme.typography.titleLarge, color = Theme.colors.ink, modifier = Modifier.padding(bottom = Theme.space4))
            }
        }
        LinearProgressIndicator(
            progress = { progress }, color = tint, trackColor = tint.copy(alpha = 0.2f),
            modifier = Modifier.fillMaxWidth(),
        )
        CourseTitle(item.occurrence.title)
    }
}

/** After classes: tonight's nearest deadline on the danger tint; the card
 * opens the assignment, its button the LMS submission page. */
@Composable
private fun TonightHero(item: DeadlineItem, now: Instant) {
    val navigator = LocalNavigator.current
    Hero(
        Modifier.background(Theme.colors.dangerSoft, RoundedCornerShape(Theme.radiusPanel)),
        onClick = { navigator.openAssignment(item.assignmentId) },
    ) {
        // The chip's own danger-soft fill would vanish into the card.
        HeroLine(t("today.dueTonight"), Theme.colors.danger) { DeadlineChip(item, fill = Theme.colors.surface) }
        Text(
            Format.date(item.dueAt)?.let(Format::time) ?: Format.due(item.dueAt, now), fontWeight = FontWeight.Bold,
            style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink,
        )
        Text(item.title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
        item.courseTitle?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted) }
        item.sourceUrl?.let { url ->
            ActionButton(
                t("today.openSubmissionPage"),
                { navigator.openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, item.title)) },
                icon = Icons.AutoMirrored.Rounded.OpenInNew,
                danger = true,
            )
        }
    }
}

// Sections

/** The hero's course title. The whole card opens the course, so, as on
 * iOS, it carries no chevron. */
@Composable
private fun CourseTitle(title: String) {
    Text(
        title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold,
        color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis,
    )
}

/** In class: the newest material and open work of this course. */
@Composable
private fun ThisClassCard(materials: List<MaterialItem>, assignments: List<DeadlineItem>, now: Instant) {
    Card {
        materials.forEachIndexed { index, item ->
            if (index > 0) RowDivider()
            MaterialRow(item)
        }
        assignments.forEachIndexed { index, item ->
            if (index > 0 || materials.isNotEmpty()) RowDivider()
            DeadlineLink(item, chevron = true) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
                    modifier = Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
                ) {
                    Icon(Icons.Rounded.Description, null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                        Text(item.title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(Format.due(item.dueAt, now), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
                    }
                    DeadlineChip(item)
                }
            }
        }
    }
}

/** Exams in the next two weeks, as Core lists them; a row opens its course. */
@Composable
private fun UpcomingExams(exams: List<ExamView>) {
    if (exams.isEmpty()) return
    SectionLabel(t("common.exam"))
    ExamCard(exams.take(FOLDED_EXAMS))
    if (exams.size > FOLDED_EXAMS) {
        InlineDisclosure(t("common.countMore", "count" to exams.size - FOLDED_EXAMS)) {
            ExamCard(exams.drop(FOLDED_EXAMS))
        }
    }
}

/** Today shows the first three exams and folds the rest, on every platform
 * (desktop TodayPage, iOS TodayScreen). */
private const val FOLDED_EXAMS = 3

@Composable
private fun ExamCard(exams: List<ExamView>) {
    val navigator = LocalNavigator.current
    Card {
        exams.forEachIndexed { index, exam ->
            if (index > 0) RowDivider()
            val id = exam.courseId
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
                modifier = Modifier
                    .fillMaxWidth()
                    .then(if (id != null) Modifier.clickable { navigator.openCourse(id) } else Modifier)
                    .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
            ) {
                CourseSquare(exam.color)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                    Text(exam.title.ifEmpty { exam.code }, color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(examDetail(exam), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    exam.conflict?.let { ExamConflictLabel(it) }
                }
                if (id != null) RowChevron()
            }
        }
    }
}

/** `10月26日（月） · 3–4限 · W531`, or the time when no period is given; a
 * quiz says 小テスト first. */
private fun examDetail(exam: ExamView): String {
    val time = Format.periods(exam.periods) ?: exam.startTime?.let { start -> listOfNotNull(start, exam.endTime).joinToString("–") }
    return listOfNotNull(if (exam.kind == "quiz") t("common.quiz") else null, Format.dayTitle(exam.date), time, exam.roomLabel).filter { it.isNotEmpty() }.joinToString(" · ")
}

/**
 * Grades and materials that changed recently. Opening one tells Core
 * it has been seen, so it leaves the list until it changes again.
 */
@Composable
private fun RecentCard(items: List<RecentItem>) {
    Card {
        items.forEachIndexed { index, item ->
            if (index > 0) RowDivider()
            when (item) {
                is RecentItem.Grade -> RecentRow(
                    item.v1.color, listOfNotNull(item.v1.title, item.v1.grade).joinToString(" · "), item.v1.courseTitle,
                    item.v1.courseId, RecentKind.GRADE to item.v1.assignmentId,
                ) { Tag(t("common.graded"), color = Theme.colors.ok, soft = Theme.colors.okSoft) }
                is RecentItem.Material -> RecentRow(
                    item.v1.color, item.v1.title, item.v1.courseTitle, item.v1.courseId,
                    RecentKind.MATERIAL to item.v1.materialId,
                ) { Tag(t("today.material")) }
            }
        }
    }
}

@Composable
private fun RecentRow(
    color: String?,
    title: String,
    detail: String?,
    courseId: String?,
    seen: Pair<RecentKind, String>,
    tag: @Composable () -> Unit,
) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier
            .fillMaxWidth()
            .then(
                if (courseId != null) {
                    Modifier.clickable {
                        scope.launch { model.markRecentSeen(seen.first, seen.second) }
                        navigator.openCourse(courseId)
                    }
                } else {
                    Modifier
                },
            )
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        CourseSquare(color)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        tag()
        if (courseId != null) RowChevron()
    }
}

/** First launch: the real empty Today with one sign-in card. */
@Composable
private fun ConnectCard(onConnect: () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .background(Theme.colors.surface)
            .padding(Theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        Text(t("common.connectSchoolAccounts"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
        Text(
            t("today.readsYourTimetableAssignmentsAndMaterials"),
            style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted,
        )
        ActionButton(t("today.connectWithScienceTokyo"), onConnect, Modifier.fillMaxWidth())
    }
}

