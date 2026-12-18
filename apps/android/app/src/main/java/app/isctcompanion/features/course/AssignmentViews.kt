package app.isctcompanion.features.course

import android.net.Uri
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.Motion
import app.isctcompanion.design.LocalReducedMotion
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.expandVertically
import app.isctcompanion.features.handin.HandInCard

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.DeadlineState
import app.isctcompanion.design.AssignmentDeadlineTag
import app.isctcompanion.core.HandInAvailability
import app.isctcompanion.core.AssignmentState as CoreAssignmentState
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.shared.LaunchedAt
import app.isctcompanion.design.HtmlText
import app.isctcompanion.design.MaterialButton
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.features.assignments.CustomDeadlineEditor
import app.isctcompanion.features.assignments.confirmDeleteCustomDeadline
import app.isctcompanion.features.assignments.customValue
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** An assignment pushed from 今日 or 課題: what the course page shows when it
 * opens one in place, as a page of its own. */
@Composable
fun AssignmentScreen(assignmentId: String) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    var assignment by remember { mutableStateOf<AssignmentDetail?>(null) }
    // Spinner until Core first answers; an empty answer then reads "not found", not a blank page.
    var answered by remember { mutableStateOf(false) }
    LaunchedEffect(assignmentId, model.contentRevision) {
        model.assignmentDetail(assignmentId)?.let { assignment = it }
        answered = true
    }
    val deadline = assignment?.deadline
    LaunchedAt(deadline?.takeIf { it.state == DeadlineState.REMAINING }?.at) {
        model.assignmentDetail(assignmentId)?.let { assignment = it }
    }
    TabPage(
        assignment?.title.orEmpty(),
        navigationIcon = {
            BackButton { navigator.back() }
        },
    ) {
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = Theme.gutter).padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space7),
        ) {
            val detail = assignment
            when {
                detail != null -> {
                    // The person's own work names its course in its card.
                    if (!detail.custom) Text(
                        detail.courseTitle,
                        style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = Theme.colors.accent,
                        modifier = Modifier.clickable { navigator.openCourse(detail.courseId) },
                    )
                    AssignmentBody(detail, onPage = true)
                    if (detail.handInAvailability == HandInAvailability.PREPARE_DRAFT) HandInCard(detail)
                }
                answered -> EmptyState(Icons.Rounded.SearchOff, t("courses.notFound"))
                else -> Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() }
            }
        }
    }
}

/** Work the person added to a course: what it is in one card, then done (or
 * not done again), edit and delete in one line. [onPage] is its own page,
 * which names the course and closes once it is deleted; in a lesson the card
 * around it shows the course's name and the state already. */
@Composable
private fun CustomWorkBody(detail: AssignmentDetail, onPage: Boolean) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var editing by remember { mutableStateOf(false) }
    val done = detail.state == CoreAssignmentState.SUBMITTED
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space7)) {
        Card {
            if (onPage && detail.courseTitle.isNotEmpty()) {
                // A catalog course the person does not have opens no page.
                val open = { navigator.openCourse(detail.courseId) }.takeIf { detail.courseId.isNotEmpty() }
                FactRow(t("assignments.course"), detail.courseTitle, open) { if (open != null) RowChevron() }
                RowDivider(Theme.rowX)
            }
            FactRow(t("assignments.dueDate"), Format.due(detail.dueAt)) {
                if (onPage) AssignmentState(detail)
            }
            detail.sourceUrl?.let { url ->
                RowDivider(Theme.rowX)
                FactRow(
                    t("assignments.openLink"), Uri.parse(url).host ?: url,
                    { navigator.openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, detail.title)) },
                ) { RowChevron() }
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            ActionButton(
                t(if (done) "assignments.reopen" else "common.done"),
                { scope.launch { model.setCustomDeadlineDone(detail.assignmentId, !done) } },
                Modifier.weight(1f).heightIn(min = 48.dp),
                level = if (done) ButtonLevel.Secondary else ButtonLevel.Primary,
                icon = Icons.Rounded.CheckCircle,
            )
            IconButton({ editing = true }, Modifier.background(Theme.colors.accentSoft, CircleShape)) {
                Icon(Icons.Rounded.Edit, t("common.edit"), tint = Theme.colors.accent, modifier = Modifier.size(20.dp))
            }
            IconButton(
                {
                    model.confirmDeleteCustomDeadline(detail.title, detail.assignmentId, scope) {
                        if (onPage) navigator.back()
                    }
                },
                Modifier.background(Theme.colors.dangerSoft, CircleShape),
            ) {
                Icon(Icons.Rounded.Delete, t("common.delete"), tint = Theme.colors.danger, modifier = Modifier.size(20.dp))
            }
        }
    }
    if (editing) CustomDeadlineEditor(detail.customValue()) { editing = false }
}

/** One fact of [CustomWorkBody]'s card: its name, its value and what ends the
 * row; [onClick] opens what it names. */
@Composable
private fun FactRow(label: String, value: String, onClick: (() -> Unit)? = null, end: @Composable () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        modifier = Modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = Theme.rowX, vertical = Theme.space6),
    ) {
        Text(label, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
        Text(
            value, color = Theme.colors.ink, textAlign = TextAlign.End,
            maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        end()
    }
}

/** One assignment inside a lesson: state first, the teacher's text on tap. */
@Composable
fun AssignmentCard(assignment: AssignmentDetail, expanded: Boolean, onExpand: (Boolean) -> Unit) {
    val reduced = LocalReducedMotion.current
    val turn by animateFloatAsState(if (expanded) 180f else 0f, Motion.base(), label = "chevron")
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusSurface))
            .background(Theme.colors.surface)
            .padding(Theme.space8),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.space5),
            modifier = Modifier.fillMaxWidth().clickable { onExpand(!expanded) },
        ) {
            Text(assignment.title, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink, modifier = Modifier.weight(1f))
            AssignmentState(assignment)
            Icon(Icons.Rounded.ExpandMore, null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp).rotate(turn))
        }
        AnimatedVisibility(
            expanded,
            enter = if (reduced) fadeIn(Motion.fast()) else expandVertically(Motion.base()) + fadeIn(Motion.base()),
            exit = if (reduced) fadeOut(Motion.fast()) else shrinkVertically(Motion.base()) + fadeOut(Motion.base()),
        ) { AssignmentBody(assignment) }
    }
}

/** Deadline, the LMS text, its files and the way to the submission page, or
 * [CustomWorkBody]. [onPage] is the assignment's own page; a lesson's card
 * shows the state in its heading. */
@Composable
fun AssignmentBody(assignment: AssignmentDetail, onPage: Boolean = false) {
    if (assignment.custom) {
        CustomWorkBody(assignment, onPage)
        return
    }
    val navigator = LocalNavigator.current
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space7)) {
        val due = assignment.dueAt?.let { t("course.dueDate", "date" to Format.due(it)) }
        if (onPage) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                AssignmentState(assignment)
                due?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted) }
            }
        } else {
            due?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted) }
        }
        if (assignment.bodyHtml.isNotEmpty()) {
            HtmlText(assignment.bodyHtml, assignment.courseId, originalHtml = assignment.originalBodyHtml)
        } else if (assignment.details.isNotEmpty()) {
            Text(assignment.details, color = Theme.colors.ink)
        }
        if (assignment.attachments.isNotEmpty()) {
            Card {
                assignment.attachments.forEachIndexed { index, file ->
                    if (index > 0) RowDivider()
                    MaterialButton(file.name, LessonItemKind.FILE, file.url, assignment.courseId)
                }
            }
        }
        assignment.sourceUrl?.takeIf { assignment.handInAvailability != HandInAvailability.UNAVAILABLE }?.let { url ->
            ActionButton(
                t(if (assignment.handInAvailability == HandInAvailability.OPEN_LMS) "common.openInLMS" else "common.submitInLMS"),
                { navigator.openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, assignment.title)) },
                icon = Icons.AutoMirrored.Rounded.OpenInNew,
            )
        }
    }
}

/** 提出済 / the grade, or the countdown, in the deadline chip's colours. */
@Composable
private fun AssignmentState(assignment: AssignmentDetail) {
    val done = assignment.state == CoreAssignmentState.SUBMITTED || assignment.state == CoreAssignmentState.GRADED
    // A deadline the person added is done, not handed in.
    AssignmentDeadlineTag(assignment.deadline, done, assignment.grade ?: t("common.done").takeIf { assignment.custom })
}
