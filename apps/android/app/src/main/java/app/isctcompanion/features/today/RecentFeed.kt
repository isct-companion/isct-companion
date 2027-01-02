package app.isctcompanion.features.today

import app.isctcompanion.design.t
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.RecentItem
import app.isctcompanion.core.RecentKind
import app.isctcompanion.design.CourseSquare
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme

/** Rows shown at first, and added by each "more": hundreds never lay out at once. */
private const val RECENT_PAGE = 20

/** Grades and materials that changed recently. Opening one tells Core it has
 * been seen, so it leaves the list until it changes again. */
@Composable
internal fun RecentFeed(items: List<RecentItem>) {
    var shown by rememberSaveable { mutableIntStateOf(RECENT_PAGE) }
    val hidden = items.size - shown
    for (item in items.take(shown)) {
        RowDivider(inset = Theme.rowX)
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
    if (hidden > 0) {
        RowDivider(inset = 0.dp)
        TextButton(onClick = { shown += RECENT_PAGE }, Modifier.padding(horizontal = Theme.space2)) {
            Text(t("common.countMore", "count" to hidden))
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
