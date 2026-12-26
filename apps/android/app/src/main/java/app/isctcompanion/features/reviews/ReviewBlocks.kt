package app.isctcompanion.features.reviews

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import app.isctcompanion.core.ReviewPeriod
import app.isctcompanion.core.TagCount
import app.isctcompanion.core.TagDetail
import app.isctcompanion.design.Card
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.pastexams.wire

/** What was said of one teacher, or of teachers who taught together, over some
 * years. Both are picked above it, so nothing here has to say whose or when. */
@Composable
internal fun PeriodCard(period: ReviewPeriod) {
    Card {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
            verticalArrangement = Arrangement.spacedBy(Theme.space5),
        ) {
            period.rows.forEach { row -> AnswerRow(row.row, row.tags) }
            period.grades?.let { Grades(it, warns = !period.few) }
        }
    }
}

/** Few people answered: what stands here may not speak for the class. */
@Composable
internal fun FewTag() = Tag(t("courseReviews.few"), color = Theme.colors.warn, soft = Theme.colors.warnSoft)

/** One question's answers side by side, each with its people. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AnswerRow(row: String, tags: List<TagCount>) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(ReviewLabels.row(row), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(Theme.space6),
            verticalArrangement = Arrangement.spacedBy(Theme.space2),
        ) {
            tags.forEach { Answer(it) }
        }
    }
}

/** An answer with how many gave it, and what was said more of it. */
@Composable
private fun Answer(tag: TagCount) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Text(ReviewLabels.tag(tag.tag), color = Theme.colors.ink)
            Text(tag.count.toString(), style = LocalTextStyle.current.tabular(), color = Theme.colors.muted)
        }
        tag.details.forEach { Note(detail(it)) }
    }
}

/** "Final report 1000–2000 characters 3", or something one may bring, with its count. */
private fun detail(detail: TagDetail): String = when (detail) {
    is TagDetail.Length -> listOfNotNull(
        t("courseReviews.report.${detail.report.wire}"),
        range(detail.low, detail.high)?.let { t("courseReviews.unit.${detail.unit.wire}", "range" to it) },
        detail.count.toString(),
    ).joinToString(" ")
    is TagDetail.Bring -> "${ReviewLabels.tag(detail.tag)} ${detail.count}"
}

private fun range(low: UInt?, high: UInt?): String? = when {
    low == high -> low?.toString()
    low == null -> high?.let { t("courseReviews.range.to", "high" to it) }
    high == null -> t("courseReviews.range.from", "low" to low)
    else -> t("courseReviews.range.between", "low" to low, "high" to high)
}
