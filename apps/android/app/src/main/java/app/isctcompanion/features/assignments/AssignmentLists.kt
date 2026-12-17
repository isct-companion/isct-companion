package app.isctcompanion.features.assignments

import app.isctcompanion.design.BackButton
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import app.isctcompanion.core.AssignmentBoard
import app.isctcompanion.core.SyncView
import app.isctcompanion.design.t
import androidx.compose.material3.TextButton
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import app.isctcompanion.design.EmptyState
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxDefaults
import androidx.compose.material3.SwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DeadlineGroups
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.design.Card
import app.isctcompanion.design.DeadlineLink
import app.isctcompanion.design.DeadlineRow
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.shared.rememberMinute
import java.time.Instant
import kotlinx.coroutines.launch

/** 今日's 締切: what is left to do across quarters under 課題, in the groups of
 * Core's task timeline (`AssignmentBoard.today`), then under その他 the
 * person's own deadlines of no course (`AssignmentBoard.other`) while there
 * is one, as items of 今日's list. Swipe right pins, swipe left hides; every
 * assignment, submitted and hidden included, sits behind すべて. */
fun LazyListScope.todayAssignments(board: AssignmentBoard?, now: Instant, titled: Boolean = true, openRecord: () -> Unit) {
    board ?: return
    item(key = "assignments-header") {
        var adding by remember { mutableStateOf(false) }
        // Title and button share one baseline, as iOS lines them up: a
        // TextButton is taller than its label, so bottoms would lift the label.
        Row(
            modifier = Modifier.fillMaxWidth().padding(top = if (titled) Theme.space9 else 0.dp, start = Theme.space2),
        ) {
            // On its own page the top bar already names the list.
            if (titled) {
                Text(
                    t("today.deadlines"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold,
                    color = Theme.colors.ink, modifier = Modifier.alignByBaseline(),
                )
            }
            Spacer(Modifier.weight(1f))
            TextButton(onClick = { adding = true }, modifier = Modifier.alignByBaseline()) {
                Text(t("assignments.addDeadline"))
            }
        }
        if (adding) CustomDeadlineEditor(null) { adding = false }
    }
    val today = board.today
    if (!today.isOpenEmpty()) {
        item(key = "assignments-tip") {
            GuideTip("assignment-swipe", "guide.pinOrHide", "guide.swipeRightToPinAn", Modifier.padding(top = Theme.space4))
        }
    }
    item(key = "kind-assignments") {
        // Close under 締切: the two buttons' own height already parts the rows.
        KindHeading(t("common.assignments"), note = t("assignments.unsubmittedOnly")) {
            TextButton(onClick = openRecord, modifier = Modifier.alignByBaseline()) { Text(t("assignments.seeAll")) }
        }
    }
    openGroups(today, now, key = "")
    if (today.isOpenEmpty()) {
        item(key = "assignments-empty") {
            EmptyState(Icons.Rounded.CheckCircle, t("assignments.noUnsubmittedAssignments"))
        }
    }
    if (!board.other.isOpenEmpty()) {
        item(key = "kind-other") { KindHeading(t("today.otherDeadlines"), Modifier.padding(top = Theme.space6)) }
        openGroups(board.other, now, key = "other")
    }
}

/** The heading of one part of 今日's 締切, with a [note] on what it lists and
 * its [action] on the right, all on one baseline. */
@Composable
private fun KindHeading(
    title: String,
    modifier: Modifier = Modifier,
    note: String = "",
    action: @Composable RowScope.() -> Unit = {},
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        modifier = modifier.fillMaxWidth().padding(start = Theme.space2),
    ) {
        Text(
            title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
            color = Theme.colors.ink, modifier = Modifier.alignByBaseline(),
        )
        Text(
            note, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
            modifier = Modifier.weight(1f).alignByBaseline(),
        )
        action()
    }
}

/** The groups 今日 shows of what is left to do. */
private fun LazyListScope.openGroups(groups: DeadlineGroups, now: Instant, key: String) {
    assignmentGroup(t("common.pinned"), groups.pinned, now, key = key)
    groups.upcomingGroups().forEach { (title, rows) -> assignmentGroup(title, rows, now, key = key) }
    assignmentGroup(t("common.noDeadline"), groups.undated, now, key = key)
    assignmentGroup(t("common.overdue"), groups.pastRecent, now, key = key)
}

/** Upcoming work by calendar day in Japan, nearest first, as Core grouped it. */
internal fun DeadlineGroups.upcomingGroups(): List<Pair<String, List<DeadlineItem>>> = listOf(
    t("common.today") to dueToday,
    t("common.tomorrow") to dueTomorrow,
    t("common.thisWeek") to dueThisWeek,
    t("common.nextWeek") to dueNextWeek,
    t("common.later") to later,
)

internal fun DeadlineGroups.isOpenEmpty() =
    pinned.isEmpty() && upcomingGroups().all { (_, rows) -> rows.isEmpty() } && undated.isEmpty() && pastRecent.isEmpty()

/** One titled card of rows; open rows pin and hide by swiping. [key] tells
 * apart two lists' groups of the same title; without [labelled] the card
 * sits under a heading of the caller's own, such as a fold toggle. */
internal fun LazyListScope.assignmentGroup(
    title: String,
    items: List<DeadlineItem>,
    now: Instant,
    restores: Boolean = false,
    key: String = "",
    labelled: Boolean = true,
) {
    if (items.isEmpty()) return
    if (labelled) item(key = "label-$key$title") { Box(Modifier.padding(top = Theme.space6, bottom = Theme.space3)) { SectionLabel(title) } }
    items.forEachIndexed { index, row ->
        item(key = "$key$title-${row.assignmentId}") {
            val shape = RoundedCornerShape(
                topStart = if (index == 0) Theme.radiusSurface else 0.dp,
                topEnd = if (index == 0) Theme.radiusSurface else 0.dp,
                bottomStart = if (index == items.lastIndex) Theme.radiusSurface else 0.dp,
                bottomEnd = if (index == items.lastIndex) Theme.radiusSurface else 0.dp,
            )
            Column(Modifier.clip(shape).background(Theme.colors.surface)) {
                if (index > 0) RowDivider()
                when {
                    restores -> RestoreRow(row, now)
                    // その他 neither pins nor hides: its menu completes it.
                    row.other -> Box(Modifier.background(Theme.colors.surface)) { DeadlineLink(row) { DeadlineRow(row, now) } }
                    else -> SwipeRow(row, now)
                }
            }
        }
    }
}

/** Swipe right: pin (or unpin); swipe left: hide. The row always slides back;
 * Core's refreshed board moves it. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SwipeRow(item: DeadlineItem, now: Instant) {
    val model = LocalModel.current
    val haptics = LocalHapticFeedback.current
    // Row swipes leave the left 20 dp to the system back gesture (slotledger `approach/mobile-gestures`).
    val edge = with(LocalDensity.current) { 20.dp.toPx() }
    var fromEdge by remember { mutableStateOf(false) }
    val state = rememberSwipeState()
    SwipeToDismissBox(
        state = state,
        gesturesEnabled = !fromEdge,
        enableDismissFromStartToEnd = item.pinOffered,
        onDismiss = rememberDismiss(state, item) { direction, latest ->
            when (direction) {
                SwipeToDismissBoxValue.StartToEnd -> model.setPinned(latest, !latest.pinned)
                SwipeToDismissBoxValue.EndToStart -> model.setHidden(latest, true)
                SwipeToDismissBoxValue.Settled -> return@rememberDismiss
            }
            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
        },
        modifier = Modifier.pointerInput(Unit) {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val down = event.changes.firstOrNull { it.pressed && !it.previousPressed } ?: continue
                    fromEdge = down.position.x < edge
                }
            }
        },
        backgroundContent = {
            when (state.dismissDirection) {
                SwipeToDismissBoxValue.StartToEnd ->
                    SwipeAction(Theme.colors.accent, if (item.pinned) t("common.unpin") else t("common.pin"), Icons.Rounded.PushPin, Alignment.CenterStart)
                SwipeToDismissBoxValue.EndToStart ->
                    SwipeAction(Theme.colors.muted, t("common.hide"), Icons.Rounded.VisibilityOff, Alignment.CenterEnd, Theme.colors.surface)
                SwipeToDismissBoxValue.Settled -> Unit
            }
        },
    ) {
        Box(Modifier.background(Theme.colors.surface)) {
            DeadlineLink(item) { DeadlineRow(item, now) }
        }
    }
}

/** A hidden row: it opens and has its menu (with Restore) as on iOS, and a
 * swipe left brings it back. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RestoreRow(item: DeadlineItem, now: Instant) {
    val model = LocalModel.current
    val state = rememberSwipeState()
    SwipeToDismissBox(
        state = state,
        enableDismissFromStartToEnd = false,
        onDismiss = rememberDismiss(state, item) { _, latest -> model.setHidden(latest, false) },
        backgroundContent = { SwipeAction(Theme.colors.accent, t("common.restore"), Icons.Rounded.Visibility, Alignment.CenterEnd) },
    ) {
        Box(Modifier.background(Theme.colors.surface)) {
            DeadlineLink(item, hidden = true) { DeadlineRow(item, now) }
        }
    }
}

/** A row's swipe position, kept only while the row is composed. A pin or
 * hide moves the row to another group, whose list key differs, so it leaves
 * composition before it has slid back. material3's own
 * `rememberSwipeToDismissBoxState` is saveable: the row would come back still
 * dismissed, and `onDismiss` would run again with no finger on the screen. */
@Composable
private fun rememberSwipeState(): SwipeToDismissBoxState {
    val threshold = SwipeToDismissBoxDefaults.positionalThreshold
    return remember { SwipeToDismissBoxState(SwipeToDismissBoxValue.Settled, threshold) }
}

/** One `onDismiss` for the row's whole life: it slides the row back and acts
 * on the row's latest item. material3 runs `onDismiss` from a `LaunchedEffect`
 * keyed on the lambda while the row sits at a dismiss anchor, so a lambda
 * rebuilt by each Core board refresh re-ran the action in a loop (pin, unpin,
 * pin…) and left the row stuck half open. */
@Composable
private fun rememberDismiss(
    state: SwipeToDismissBoxState,
    item: DeadlineItem,
    act: (SwipeToDismissBoxValue, DeadlineItem) -> Unit,
): (SwipeToDismissBoxValue) -> Unit {
    val scope = rememberCoroutineScope()
    val latestItem by rememberUpdatedState(item)
    val latestAct by rememberUpdatedState(act)
    return remember(state, scope) {
        { direction ->
            scope.launch { state.reset() }
            latestAct(direction, latestItem)
        }
    }
}

@Composable
private fun SwipeAction(fill: Color, label: String, icon: ImageVector, alignment: Alignment, ink: Color = Theme.colors.accentInk) {
    Box(Modifier.fillMaxSize().background(fill).padding(horizontal = Theme.space9), contentAlignment = alignment) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            Icon(icon, null, tint = ink)
            Text(label, color = ink, fontWeight = FontWeight.SemiBold)
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AssignmentListScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val now = rememberMinute()
    LaunchedEffect(Unit) { model.open(SyncView.Assignments) }
    TabPage(
        t("widget.assignments"),
        navigationIcon = { BackButton { navigator.back() } },
        onRefresh = { model.refreshFromSchool() },
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10)) {
            todayAssignments(model.board, now, titled = false, openRecord = navigator::openRecord)
        }
    }
}
