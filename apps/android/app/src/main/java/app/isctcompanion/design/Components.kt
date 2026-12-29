package app.isctcompanion.design

import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.automirrored.rounded.MenuBook
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.Scaffold
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AssignmentState
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.RoomConflict
import app.isctcompanion.core.TaskDeadlineView
import app.isctcompanion.core.ExamConflict
import app.isctcompanion.core.MaterialItem
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.WebRouter
import java.time.Instant
import app.isctcompanion.shared.LaunchedAt
import kotlinx.coroutines.launch

private val tabular = androidx.compose.ui.text.TextStyle(fontFeatureSettings = "tnum")

/** Text style with tabular figures, for times and countdowns. */
@Composable
fun BackButton(onBack: () -> Unit) {
    IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, t("common.back")) }
}

@Composable
fun androidx.compose.ui.text.TextStyle.tabular() = merge(tabular)

/** Stays open when the person comes back from a page opened inside it. */
@Composable
fun InlineDisclosure(label: String, content: @Composable () -> Unit) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    TextButton(onClick = { expanded = !expanded }) {
        Text(if (expanded) t("common.showLess") else label)
    }
    if (expanded) content()
}

/** Deadline chip: one per row, coloured by Core's tone. [fill] replaces the
 * tone's soft fill on a card already tinted with it, where it would vanish. */
@Composable
fun DeadlineChip(item: DeadlineItem, fill: Color? = null) {
    AssignmentDeadlineTag(item.deadline, item.state, item.finished, item.grade, fill)
}

@Composable
fun AssignmentDeadlineTag(
    deadline: TaskDeadlineView?,
    state: AssignmentState,
    finished: Boolean,
    grade: String?,
    fill: Color? = null,
) {
    val model = LocalModel.current
    var visible by remember { mutableStateOf(false) }
    var current by remember(deadline) { mutableStateOf(deadline) }
    LaunchedAt(current?.nextChangeAt?.takeIf { visible && !finished }) {
        current?.let { model.deadlineDisplay(it.at) }?.let { current = it }
    }
    val (ink, soft) = toneColors(if (finished) "done" else current?.countdownTone ?: "normal")
    Tag(
        when {
            state == AssignmentState.DONE -> t("common.done")
            finished -> grade ?: t("common.submitted")
            else -> current?.let(Format::countdown) ?: t("common.noDeadline")
        },
        color = ink, soft = fill ?: soft,
        modifier = Modifier.onGloballyPositioned { visible = !it.boundsInWindow().isEmpty },
    )
}

@Composable
fun toneColors(tone: String): Pair<Color, Color> = with(Theme.colors) {
    when (tone) {
        "past", "urgent" -> danger to dangerSoft
        "soon" -> warn to warnSoft
        "done" -> ok to okSoft
        else -> muted to surface2
    }
}

/** Core's `ExamConflict` on an exam row: the published exam changed after the
 * user corrected it, or left the timetable. The exam's form settles it (`ExamSheet`). */
@Composable
fun ExamConflictLabel(conflict: ExamConflict) =
    ConflictLabel(if (conflict.removed) t("exam.noLongerInThePublished") else t("common.timetableChanged"), maxLines = 1)

/** The school changed something after the person set their own. */
@Composable
fun ConflictLabel(text: String, maxLines: Int = Int.MAX_VALUE) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Icon(Icons.Rounded.ErrorOutline, null, tint = Theme.colors.warn, modifier = Modifier.size(14.dp))
        Text(
            text, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = Theme.colors.warn,
            maxLines = maxLines, overflow = TextOverflow.Ellipsis,
        )
    }
}

fun roomChangedText(conflict: RoomConflict): String =
    t("courses.roomChangedBySchool", "room" to conflict.room, "school" to conflict.schoolRoom)

/** One choice of a few, side by side. A label that wraps (「每周五 第 5–6 节」)
 * makes the whole row taller, so every segment keeps the row's outline. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun <T> Choices(options: List<Pair<T, String>>, selected: T, choose: (T) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
        options.forEachIndexed { index, (value, label) ->
            SegmentedButton(
                selected = value == selected,
                onClick = { if (value != selected) choose(value) },
                shape = SegmentedButtonDefaults.itemShape(index, options.size),
                modifier = Modifier.fillMaxHeight(),
            ) { Text(label, textAlign = TextAlign.Center) }
        }
    }
}

/** One of a few choices that need a line of their own, with an optional
 * [hint] under it. */
@Composable
internal fun RadioRow(title: String, hint: String?, selected: Boolean, enabled: Boolean, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        modifier = Modifier.fillMaxWidth().selectable(selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = Theme.space4, vertical = Theme.space4),
    ) {
        RadioButton(selected, onClick = null, enabled = enabled)
        Column(Modifier.weight(1f)) {
            Text(title, color = Theme.colors.ink)
            hint?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted) }
        }
    }
}

/** How a [Tag] is drawn (slotledger `approach/chip-variants`). */
enum class TagVariant {
    /** The role's soft fill and its colour as text: the default. */
    Soft,
    /** A line in the role's colour, such as a quiz. */
    Outline,
    /** The role's colour as the fill: an exam only. */
    Solid,
}

/** The one small label (`今日`, `資料`, `採点済`, a deadline, 試験). A role
 * is [color] with its [soft] fill: neutral (muted / surface2), accent, ok,
 * warn, danger, or a course colour. [ink] is the text of an outline tag,
 * [onSolid] of a solid one. Never a bare count. `counting` rolls the figures
 * as they change (`CountingText`). */
@Composable
fun Tag(
    text: String,
    color: Color = Theme.colors.accent,
    soft: Color = Theme.colors.accentSoft,
    variant: TagVariant = TagVariant.Soft,
    ink: Color = color,
    onSolid: Color = Theme.onSolid,
    counting: Boolean = false,
    modifier: Modifier = Modifier,
    overflow: TextOverflow = TextOverflow.Clip,
) {
    val shape = RoundedCornerShape(Theme.radiusChip)
    val box = modifier
        .clip(shape)
        .then(
            when (variant) {
                TagVariant.Soft -> Modifier.background(soft)
                TagVariant.Outline -> Modifier.border(1.dp, color, shape)
                TagVariant.Solid -> Modifier.background(color)
            },
        )
        .padding(horizontal = Theme.space3, vertical = Theme.space1)
    val tone = when (variant) {
        TagVariant.Soft -> color
        TagVariant.Outline -> ink
        TagVariant.Solid -> onSolid
    }
    val style = MaterialTheme.typography.labelSmall.tabular()
    if (counting) {
        CountingText(text, box, style = style, color = tone, fontWeight = FontWeight.SemiBold)
    } else {
        Text(
            text, style = style, fontWeight = FontWeight.SemiBold, color = tone,
            maxLines = 1, overflow = overflow, modifier = box,
        )
    }
}

/** Assignment row: course square, title, due · course, one chip. */
@Composable
fun DeadlineRow(
    item: DeadlineItem,
    now: Instant,
    showsCourse: Boolean = true,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        CourseSquare(item.color)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(
                item.title,
                style = MaterialTheme.typography.bodyLarge,
                color = if (item.finished) Theme.colors.muted else Theme.colors.ink,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            // The deadline leads: a long course name truncates, the date must not.
            val due = Format.due(item.dueAt, now)
            Text(
                if (showsCourse && item.courseTitle != null) "$due · ${item.courseTitle}" else due,
                style = MaterialTheme.typography.bodyMedium,
                color = Theme.colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        DeadlineChip(item)
    }
}

/** Opens the assignment's page, read from LMS by Core; long press offers
 * quick actions, among them the LMS submission page. */
@Composable
fun DeadlineLink(item: DeadlineItem, chevron: Boolean = false, hidden: Boolean = false, content: @Composable () -> Unit) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    var menu by remember { mutableStateOf(false) }
    Box(
        Modifier.combinedClickable(
            onClick = { navigator.openAssignment(item.assignmentId) },
            onLongClick = { menu = true },
        ),
    ) {
        if (chevron) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { content() }
                RowChevron(Modifier.padding(end = Theme.rowX))
            }
        } else {
            content()
        }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            item.courseId?.let { course ->
                MenuItem(t("common.openCourse"), Icons.AutoMirrored.Rounded.MenuBook) {
                    menu = false
                    navigator.openCourse(course)
                }
            }
            item.sourceUrl?.let { url ->
                MenuItem(t("common.submitInLMS"), Icons.AutoMirrored.Rounded.OpenInNew) {
                    menu = false
                    navigator.openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, item.title))
                }
            }
            if (hidden) {
                MenuItem(t("common.restore"), Icons.Rounded.Visibility) {
                    menu = false
                    model.setHidden(item, false)
                }
            } else {
                if (item.doneOffered) {
                    val done = item.state == AssignmentState.DONE
                    MenuItem(t(if (done) "common.markNotDone" else "common.markDone"), Icons.Rounded.CheckCircle) {
                        menu = false
                        model.setDone(item, !done)
                    }
                }
                if (item.pinOffered) {
                    MenuItem(if (item.pinned) t("common.unpin") else t("common.pin"), Icons.Rounded.PushPin) {
                        menu = false
                        model.setPinned(item, !item.pinned)
                    }
                }
                MenuItem(t("common.hide"), Icons.Rounded.VisibilityOff, Theme.colors.danger) {
                    menu = false
                    model.setHidden(item, true)
                }
            }
        }
    }
}

/** A card row that pushes a page ends in this, as iOS's `CardLink` does;
 * hero cards, which open as a whole, carry none. */
@Composable
fun RowChevron(modifier: Modifier = Modifier) {
    Icon(Icons.Rounded.ChevronRight, null, tint = Theme.colors.muted, modifier = modifier.size(18.dp))
}

@Composable
private fun MenuItem(text: String, icon: ImageVector, tint: Color = Theme.colors.ink, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(text, color = tint) },
        leadingIcon = { Icon(icon, null, tint = tint) },
        onClick = onClick,
    )
}

/** A material listed outside its lesson (今日); Core opens it through the
 * course's folder Today names. */
@Composable
fun MaterialRow(item: MaterialItem) {
    val opening = rememberMaterialOpening()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = !opening.busy) { opening.open(item.courseId, item.url, item.title) }
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Icon(materialIcon(item.kind), null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(item.title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            item.sectionLabel?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 1)
            }
        }
        if (opening.busy) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
        } else if (item.addedToday) {
            Tag(t("common.addedToday"))
        }
    }
    opening.Banner()
}

/** A button's level (slotledger `approach/button-hierarchy`). */
enum class ButtonLevel {
    /** Accent fill: at most one on a screen. */
    Primary,
    /** Accent-soft fill, such as 今日 on the timetable. */
    Secondary,
    /** Accent text alone. */
    Text,
}

/** Buttons side by side when each fits at its own width; otherwise one per
 * line, each as wide as the space, as iOS's `ViewThatFits` picks between an
 * `HStack` and a `VStack`. Compose has no fit-or-stack layout (`FlowRow`
 * leaves a wrapped button at its own width), so this measures them itself. */
@Composable
fun RowOrStack(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val spacing = Theme.space4
    Layout(content, modifier) { measurables, constraints ->
        val gap = spacing.roundToPx()
        val gaps = gap * (measurables.size - 1).coerceAtLeast(0)
        val natural = measurables.sumOf { it.maxIntrinsicWidth(constraints.maxHeight) }
        if (natural + gaps <= constraints.maxWidth) {
            val buttons = measurables.map { it.measure(constraints.copy(minWidth = 0, minHeight = 0)) }
            val height = buttons.maxOfOrNull { it.height } ?: 0
            layout(buttons.sumOf { it.width } + gaps, height) {
                var x = 0
                buttons.forEach {
                    it.placeRelative(x, (height - it.height) / 2)
                    x += it.width + gap
                }
            }
        } else {
            val width = constraints.maxWidth
            val buttons = measurables.map { it.measure(constraints.copy(minWidth = width, minHeight = 0)) }
            layout(width, buttons.sumOf { it.height } + gaps) {
                var y = 0
                buttons.forEach {
                    it.placeRelative(0, y)
                    y += it.height + gap
                }
            }
        }
    }
}

/** The app's capsule button. [danger] puts the danger role in the accent's
 * place for a destructive action. [onClickLabel] says what a tap does when
 * the title is a value (the shown week), so TalkBack reads both. */
@Composable
fun ActionButton(
    title: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    level: ButtonLevel = ButtonLevel.Primary,
    icon: ImageVector? = null,
    danger: Boolean = false,
    enabled: Boolean = true,
    maxLines: Int = 1,
    onClickLabel: String? = null,
) {
    val colors = Theme.colors
    val role = if (danger) colors.danger else colors.accent
    val (fill, ink) = when (level) {
        ButtonLevel.Primary -> role to (if (danger) colors.surface else colors.accentInk)
        ButtonLevel.Secondary -> (if (danger) colors.dangerSoft else colors.accentSoft) to role
        ButtonLevel.Text -> Color.Transparent to role
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space3, Alignment.CenterHorizontally),
        modifier = modifier
            .clip(CircleShape)
            .background(fill)
            .clickable(enabled = enabled, onClickLabel = onClickLabel, onClick = onClick)
            .padding(horizontal = Theme.space8, vertical = Theme.space5)
            .alpha(if (enabled) 1f else 0.35f),
    ) {
        icon?.let { Icon(it, null, tint = ink, modifier = Modifier.size(18.dp)) }
        Text(title, color = ink, fontWeight = FontWeight.SemiBold, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
    }
}

/** An empty list or page: a muted system icon, one line, and at most one
 * action (slotledger `approach/loading-skeleton`). */
@Composable
fun EmptyState(icon: ImageVector, text: String, modifier: Modifier = Modifier, action: Pair<String, () -> Unit>? = null) {
    Column(
        modifier.fillMaxWidth().padding(vertical = Theme.space11, horizontal = Theme.gutter),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        Icon(icon, null, tint = Theme.colors.muted, modifier = Modifier.size(40.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, textAlign = TextAlign.Center)
        action?.let { (title, run) -> ActionButton(title, run, level = ButtonLevel.Secondary) }
    }
}

/** A tab's page (or a pushed one, with `navigationIcon`): a one-line title bar over scrolling content, pull to
 * refresh when `onRefresh` is given. The content scrolls itself. The bar never grows: Material's large title
 * folded away on scrolling down and opened again at the top, taking the height from the content each time. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TabPage(
    title: String,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    onRefresh: (suspend () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Scaffold(
        containerColor = Theme.colors.bg,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            TopAppBar(
                title = { Text(title, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = navigationIcon,
                actions = actions,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Theme.colors.bg, scrolledContainerColor = Theme.colors.bg,
                ),
            )
        },
    ) { padding ->
        Box(Modifier.padding(padding).tapClearsFocus()) {
            if (onRefresh == null) content() else RefreshBox(onRefresh) { content() }
        }
    }
}

/** Material's pull to refresh around a [TabPage]'s scrolling content,
 * spinning until `onRefresh` returns. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RefreshBox(onRefresh: suspend () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = refreshing,
        modifier = modifier,
        onRefresh = {
            scope.launch {
                refreshing = true
                try {
                    onRefresh()
                } finally {
                    refreshing = false
                }
            }
        },
    ) { content() }
}

/** The muted line under a page title: date, quarter, week. */
@Composable
fun PageSubtitle(text: String) {
    Text(
        text, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted,
    )
}

/** The muted row that folds a secondary part of a list open and shut, the
 * phone's counterpart of the desktop `FoldToggle`. TalkBack reads its state
 * from the expand or collapse action, as the desktop's `aria-expanded`. */
@Composable
fun FoldToggle(open: Boolean, label: String, onToggle: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClick = onToggle)
            .semantics { if (open) collapse { onToggle(); true } else expand { onToggle(); true } }
            .padding(vertical = Theme.space4),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space2),
    ) {
        Icon(if (open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, null, tint = Theme.colors.muted)
        Text(label, color = Theme.colors.muted)
    }
}
