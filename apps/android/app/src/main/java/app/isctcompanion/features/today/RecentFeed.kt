package app.isctcompanion.features.today

import app.isctcompanion.design.InlineDisclosure
import app.isctcompanion.design.t
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.RecentItem
import app.isctcompanion.core.RecentKind
import app.isctcompanion.design.Card
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme

/** Rows of 新着's fold added each time the list reaches its end. */
private const val RECENT_PAGE = 30

/** Core's first recent items, and the rest in a fold. The open fold adds a
 * page at a time as the list scrolls to its end: hundreds of rows never lay
 * out at once. */
@Composable
internal fun RecentFeed(first: List<RecentItem>, more: List<RecentItem>) {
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
internal fun RecentLabel() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Box(Modifier.weight(1f)) { SectionLabel(t("today.new")) }
        TextButton(
            onClick = { model.courses.markAllRecentSeen() },
            modifier = Modifier.padding(end = Theme.space2, top = Theme.space4),
        ) {
            Text(t("today.markAllAsRead"), fontWeight = FontWeight.SemiBold)
        }
    }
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
                        model.courses.markRecentSeen(seen.first, seen.second)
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
