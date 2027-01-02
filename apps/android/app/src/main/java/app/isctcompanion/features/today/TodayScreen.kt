package app.isctcompanion.features.today

import androidx.compose.foundation.layout.heightIn
import app.isctcompanion.features.schoolstatus.SyncStatusButton
import app.isctcompanion.features.tools.rememberToolBar
import app.isctcompanion.features.tools.ToolPanel
import app.isctcompanion.features.tools.ToolButtons
import app.isctcompanion.RecordRoute
import app.isctcompanion.design.FailureBanner
import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.SkeletonRows
import app.isctcompanion.design.Skeleton
import app.isctcompanion.design.t
import app.isctcompanion.core.SchoolAuthProfile
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.core.TodayView
import app.isctcompanion.design.Format
import app.isctcompanion.design.PageSubtitle
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.ActionButton
import app.isctcompanion.features.schoolstatus.FirstLoadCard
import app.isctcompanion.features.schoolstatus.SyncProblemBanner
import app.isctcompanion.features.schoolstatus.showsLoading
import app.isctcompanion.features.schoolstatus.problem
import app.isctcompanion.design.Theme
import java.time.Instant
import kotlinx.coroutines.launch

/** 今日, dense but not wordy: the day on one line, the class in progress, the
 * next ones a row each, the work led by its day, and the exams by the days
 * left. The shell shows `TodayView` and `AssignmentBoard` as Core orders them
 * and never sorts or filters. */
@Composable
fun TodayScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val now = rememberMinute()
    val bar = rememberToolBar()
    val today = model.records.today
    val board = model.records.board
    LaunchedEffect(Unit) { model.sync.open(SyncView.Today) }
    TabPage(t("common.today"), actions = { ToolButtons(bar) }, onRefresh = { model.sync.refresh() }) {
        Box {
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10),
            ) {
                item(key = "today") {
                    Column(verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
                        DayLine(today)
                        TodayNotices()
                        if (today != null) TodayClasses(today, now) else TodayPlaceholder()
                    }
                }
                if (today != null) {
                    // Without classes the exams are what the day is about.
                    val examsFirst = today.phase == TodayPhase.NO_CLASSES
                    if (examsFirst) item(key = "exams") { Exams(today, now) }
                    if (board != null) todayWork(board) { navigator.open(RecordRoute) }
                    if (!examsFirst) item(key = "exams") { Exams(today, now) }
                }
            }
            ToolPanel(bar)
        }
    }
}

@Composable
private fun Exams(today: TodayView, now: Instant) {
    Box(Modifier.padding(top = Theme.space6)) { UpcomingExams(today.upcomingExams, now) }
}

/** The date and the quarter's week, with how the school's data stands. */
@Composable
private fun DayLine(today: TodayView?) {
    // As tall before the connection is known, so nothing below moves.
    Row(Modifier.heightIn(min = 44.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { PageSubtitle(subtitle(today)) }
        SyncStatusButton()
    }
}

/** What needs the person before the day does. */
@Composable
private fun TodayNotices() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val snapshot = model.sync.snapshot
    val failure = model.records.failure
    val problem = snapshot?.problem
    AnnouncementStrip(model.records.announcements?.items.orEmpty()) { model.settings.dismissAnnouncement(it) }
    // The card introduces the app to who has nothing in it yet; anyone else
    // with no account here gets the one line the sync problem takes.
    val introduces = model.accounts.none && model.records.today?.hasAcademicRecords != true
    if (failure != null) FailureBanner(failure, retry = model.records::retry)
    else if (introduces) ConnectCard { navigator.openSettings(SchoolAuthProfile.SCIENCE) }
    else if (problem != null) SyncProblemBanner(problem)
    if (snapshot?.showsLoading == true && model.records.today?.hasAcademicRecords != true) FirstLoadCard(snapshot)
}

/** Before Core's first answer: the shape of a class card and a list. */
@Composable
private fun TodayPlaceholder() {
    val model = LocalModel.current
    if (model.accounts.none || model.records.failure != null) return
    Skeleton(Modifier.fillMaxWidth().height(120.dp), RoundedCornerShape(Theme.radiusSurface))
    SkeletonRows(3)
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
private fun TodayClasses(today: TodayView, now: Instant) {
    val hero = today.hero
    val deadline = today.deadlineHero
    if (today.day.classes.isNotEmpty()) DayRuler(today.day, now)
    if (hero != null) CurrentClassCard(hero, today.classMaterials, today.classAssignments, now)
    if (deadline != null) TonightHero(deadline, now)
    ClassRows(today.upcoming, now)
    RecentStrip(today.recent, today.moreRecent)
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
