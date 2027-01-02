package app.isctcompanion.features.course

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Description
import app.isctcompanion.design.EmptyState
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.LessonContent
import app.isctcompanion.core.LessonItem
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.HtmlText
import app.isctcompanion.design.MaterialButton
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** One lesson's whole content: its title, its text (授業計画), its items in
 * LMS order, and the assignments set in it. */
@Composable
internal fun LessonPage(
    lesson: LessonContent?,
    work: List<AssignmentDetail>,
    courseId: String,
    expanded: Set<String>,
    /** Above the heading: which lesson this is, for a search's list. */
    caption: String? = null,
    /** The items to show, by material id; all when null. */
    only: Set<String>? = null,
    expand: (String, Boolean) -> Unit,
) {
    val items = lesson?.items.orEmpty().filter { only == null || it.materialId in only }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Theme.space7)) {
        caption?.let {
            Text(it, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.muted)
        }
        // Headed by the plan's first line, as a desktop lesson is, else by its title.
        (lesson?.summary?.ifEmpty { null } ?: lesson?.title)?.takeIf { it.isNotEmpty() }?.let {
            Text(it, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
        }
        if (lesson != null && lesson.summaryHtml.isNotEmpty()) {
            Surface { HtmlText(lesson.summaryHtml, courseId, originalHtml = lesson.originalSummaryHtml) }
        }
        for (group in groups(items)) {
            val item = group.first()
            if (group.size == 1 && item.hasInlineContent) {
                InlineItem(item, courseId)
            } else {
                Card {
                    group.forEachIndexed { index, row ->
                        if (index > 0) RowDivider()
                        MaterialButton(row.title, row.kind, row.source, courseId)
                    }
                }
            }
        }
        if (work.isNotEmpty()) {
            Text(
                t("common.assignments"), style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.muted, modifier = Modifier.padding(horizontal = Theme.space8),
            )
            for (assignment in work) {
                AssignmentCard(assignment, assignment.assignmentId in expanded) { expand(assignment.assignmentId, it) }
            }
        }
        if (items.isEmpty() && lesson?.summaryHtml.isNullOrEmpty() && work.isEmpty()) {
            EmptyState(Icons.Rounded.Description, t("course.noMaterialsForThisLesson"))
        }
    }
}

private val LessonItem.hasInlineContent get() = bodyHtml != null || posts.isNotEmpty()

/** Items in LMS order: text shown in place stands on its own; runs of files
 * and links share one card. */
private fun groups(items: List<LessonItem>): List<List<LessonItem>> {
    val groups = mutableListOf<MutableList<LessonItem>>()
    for (item in items) {
        if (groups.isEmpty() || item.hasInlineContent || groups.last().last().hasInlineContent) {
            groups.add(mutableListOf(item))
        } else {
            groups.last().add(item)
        }
    }
    return groups
}

/** A page, label or announcement shown in place, as on the desktop. */
@Composable
private fun InlineItem(item: LessonItem, courseId: String) {
    Surface {
        when (item.kind) {
            LessonItemKind.PAGE -> Text(item.title, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            LessonItemKind.FORUM -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                Icon(Icons.Rounded.Campaign, null, tint = Theme.colors.ink, modifier = Modifier.size(18.dp))
                Text(item.title, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            }
            else -> Unit
        }
        item.bodyHtml?.let { HtmlText(it, courseId, originalHtml = item.originalBodyHtml) }
        for (post in item.posts) {
            Text(post.title.ifEmpty { t("lms.announcement") }, style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            Format.date(post.postedAt)?.let { date ->
                Text("${Format.shownDate(Format.tokyo(date).toLocalDate())} ${Format.time(date)}",
                    style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            }
            HtmlText(post.body.preferred, courseId, originalHtml = post.body.original)
        }
    }
}

/** Text shown in place: the shared [Card], padded as a block of prose. */
@Composable
private fun Surface(content: @Composable () -> Unit) {
    Card {
        Column(Modifier.fillMaxWidth().padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space4)) { content() }
    }
}
