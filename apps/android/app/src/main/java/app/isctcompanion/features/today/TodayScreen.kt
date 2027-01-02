package app.isctcompanion.features.today

import app.isctcompanion.RecordRoute
import app.isctcompanion.PrintGuideRoute
import app.isctcompanion.design.FailureBanner
import app.isctcompanion.shared.rememberMinute
import app.isctcompanion.design.AnnouncementBanners
import app.isctcompanion.design.SkeletonRows
import app.isctcompanion.design.Skeleton
import app.isctcompanion.features.assignments.todayAssignments
import app.isctcompanion.design.t
import app.isctcompanion.core.SchoolAuthProfile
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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.MaterialItem
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.TodayPhase
import app.isctcompanion.core.TodayView
import app.isctcompanion.design.Card
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.DeadlineLink
import app.isctcompanion.design.Format
import app.isctcompanion.design.PageSubtitle
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.MaterialRow
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.features.schoolstatus.FirstLoadCard
import app.isctcompanion.features.schoolstatus.SyncProblemBanner
import app.isctcompanion.features.schoolstatus.SyncRingButton
import app.isctcompanion.features.map.RoomMapButton
import app.isctcompanion.features.schoolstatus.showsLoading
import app.isctcompanion.features.schoolstatus.problem
import app.isctcompanion.design.Theme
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
    LaunchedEffect(Unit) { model.sync.open(SyncView.Today) }
    TabPage(
        t("common.today"),
        actions = {
            val printLabel = t("campusPrint.guide.title")
            Box(
                Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .clickable(role = Role.Button) { navigator.open(PrintGuideRoute) }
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
        onRefresh = { model.sync.refresh() },
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10)) {
            item(key = "today") {
                Column(verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
                    PageSubtitle(subtitle(model.records.today))
                    AnnouncementBanners(model.records.announcements?.items.orEmpty()) { model.settings.dismissAnnouncement(it) }
                    val problem = model.sync.snapshot?.problem
                    val failure = model.records.failure
                    if (failure != null) {
                        FailureBanner(failure, retry = model.records::retry)
                    } else if (problem != null) {
                        SyncProblemBanner(problem)
                    }
                    if (model.accounts.none) ConnectCard { navigator.openSettings(SchoolAuthProfile.SCIENCE) }
                    model.sync.snapshot?.let { snapshot ->
                        if (snapshot.showsLoading &&
                            model.records.today?.hasAcademicRecords != true
                        ) {
                            FirstLoadCard(snapshot)
                        }
                    }
                    val today = model.records.today
                    if (today != null) {
                        TodayContent(today, now)
                    } else if (!model.accounts.none && failure == null) {
                        // Before Core's first answer: the shape of a class card and a list.
                        Skeleton(Modifier.fillMaxWidth().height(140.dp), RoundedCornerShape(Theme.radiusPanel))
                        SkeletonRows(3)
                    }
                }
            }
            if (model.records.today != null) todayAssignments(model.records.board, now) { navigator.open(RecordRoute) }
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

// Class stack

// Heroes

// Sections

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
