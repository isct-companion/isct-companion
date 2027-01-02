package app.isctcompanion.design

import app.isctcompanion.SchoolPageRoute
import app.isctcompanion.AssignmentRoute
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.automirrored.rounded.MenuBook
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AssignmentState
import app.isctcompanion.core.CountdownTone
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.TaskDeadlineView
import app.isctcompanion.core.SchoolSite
import java.time.Instant
import app.isctcompanion.shared.LaunchedAt

/** Deadline chip: one per row, coloured by Core's tone. [fill] replaces the
 * tone's soft fill on a card already tinted with it, where it would vanish.
 * A [quiet] one is plain text until the deadline is near. */
@Composable
fun DeadlineChip(item: DeadlineItem, fill: Color? = null, quiet: Boolean = false) {
    AssignmentDeadlineTag(item.deadline, item.state, item.finished, item.grade, fill, quiet)
}

@Composable
fun AssignmentDeadlineTag(
    deadline: TaskDeadlineView?,
    state: AssignmentState,
    finished: Boolean,
    grade: String?,
    fill: Color? = null,
    quiet: Boolean = false,
) {
    val model = LocalModel.current
    var visible by remember { mutableStateOf(false) }
    var current by remember(deadline) { mutableStateOf(deadline) }
    LaunchedAt(current?.nextChangeAt?.takeIf { visible && !finished }) {
        current?.let { model.assignments.countdown(it.at) }?.let { current = it }
    }
    val (ink, soft) = toneColors(current?.countdownTone, finished)
    val plain = quiet && !finished && (current == null || current?.countdownTone == CountdownTone.NORMAL)
    Tag(
        when {
            state == AssignmentState.DONE -> t("common.done")
            finished -> grade ?: t("common.submitted")
            else -> current?.let(Format::countdown) ?: t("common.noDeadline")
        },
        color = ink, soft = if (plain) Color.Transparent else fill ?: soft,
        modifier = Modifier.onGloballyPositioned { visible = !it.boundsInWindow().isEmpty },
    )
}

@Composable
fun toneColors(tone: CountdownTone?, finished: Boolean): Pair<Color, Color> = with(Theme.colors) {
    when {
        finished -> ok to okSoft
        tone == CountdownTone.PAST || tone == CountdownTone.URGENT -> danger to dangerSoft
        tone == CountdownTone.SOON -> warn to warnSoft
        else -> muted to surface2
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
            onClick = { navigator.open(AssignmentRoute(item.assignmentId)) },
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
                    navigator.open(SchoolPageRoute(SchoolSite.SCIENCE_LMS, url, item.title))
                }
            }
            if (hidden) {
                MenuItem(t("common.restore"), Icons.Rounded.Visibility) {
                    menu = false
                    model.assignments.setHidden(item, false)
                }
            } else {
                if (item.doneOffered) {
                    val done = item.state == AssignmentState.DONE
                    MenuItem(t(if (done) "common.markNotDone" else "common.markDone"), Icons.Rounded.CheckCircle) {
                        menu = false
                        model.assignments.setDone(item, !done)
                    }
                }
                if (item.pinOffered) {
                    MenuItem(if (item.pinned) t("common.unpin") else t("common.pin"), Icons.Rounded.PushPin) {
                        menu = false
                        model.assignments.setPinned(item, !item.pinned)
                    }
                }
                MenuItem(t("common.hide"), Icons.Rounded.VisibilityOff, Theme.colors.danger) {
                    menu = false
                    model.assignments.setHidden(item, true)
                }
            }
        }
    }
}

@Composable
private fun MenuItem(text: String, icon: ImageVector, tint: Color = Theme.colors.ink, onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text(text, color = tint) },
        leadingIcon = { Icon(icon, null, tint = tint) },
        onClick = onClick,
    )
}
