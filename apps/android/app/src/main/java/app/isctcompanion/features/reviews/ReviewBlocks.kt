package app.isctcompanion.features.reviews

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.ReviewPeriod
import app.isctcompanion.core.ReviewSource
import app.isctcompanion.core.TagCount
import app.isctcompanion.core.TagDetail
import app.isctcompanion.core.TeacherBlock
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.wire

/** Whether a block shows counts from before this app had reviews, which the
 * page's legend explains. */
internal fun countsPast(block: TeacherBlock): Boolean =
    block.periods.any { period -> period.people.any { it.source == ReviewSource.PAST } }

/** What was said of one teacher, or of teachers who taught together: recent
 * years, then 2021 and before. */
@Composable
internal fun TeacherSection(block: TeacherBlock) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        SectionLabel(ReviewLabels.teachers(block.teachers))
        Card {
            block.periods.forEachIndexed { index, period ->
                if (index > 0) HorizontalDivider(color = Theme.colors.line)
                Period(period)
            }
        }
    }
}

@Composable
private fun Period(period: ReviewPeriod) {
    Column(
        Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalArrangement = Arrangement.spacedBy(Theme.space4),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            if (period.early) {
                Text(t("courseReviews.early"), color = Theme.colors.ink, fontWeight = FontWeight.SemiBold)
                Note(t("courseReviews.earlyNote"))
            }
            if (period.people.isNotEmpty()) Note(ReviewLabels.years(period.people))
            if (period.few) Note(t("courseReviews.few"))
        }
        period.rows.forEach { row -> AnswerRow(row.row, row.tags) }
        period.grades?.let { Grades(it) }
    }
}

/** One question's answers side by side, each with its people. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AnswerRow(row: String, tags: List<TagCount>) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(ReviewLabels.row(row), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(Theme.space4),
            verticalArrangement = Arrangement.spacedBy(Theme.space3),
        ) {
            tags.forEach { Answer(it) }
        }
    }
}

/** A tag with its count, the years under it and what was said more of it. */
@Composable
private fun Answer(tag: TagCount) {
    Column(Modifier.widthIn(max = ANSWER_WIDTH), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
        Tag("${ReviewLabels.tag(tag.tag)} ${tag.count}", color = Theme.colors.ink, soft = Theme.colors.surface2)
        Note(ReviewLabels.years(tag.years))
        tag.details.forEach { Note(detail(it)) }
    }
}

/** Two answers fit beside each other on a phone; geometry, not a style value. */
private val ANSWER_WIDTH = 144.dp

/** "Final report 1000–2000 characters", or something one may bring, with its years. */
private fun detail(detail: TagDetail): String = when (detail) {
    is TagDetail.Length -> listOfNotNull(
        t("courseReviews.report.${detail.report.wire}"),
        range(detail.low, detail.high)?.let { t("courseReviews.unit.${detail.unit.wire}", "range" to it) },
        ReviewLabels.years(detail.years),
    ).joinToString(" ")
    is TagDetail.Bring -> "${ReviewLabels.tag(detail.tag)} ${ReviewLabels.years(detail.years)}"
}

private fun range(low: UInt?, high: UInt?): String? = when {
    low == high -> low?.toString()
    low == null -> high?.let { t("courseReviews.range.to", "high" to it) }
    high == null -> t("courseReviews.range.from", "low" to low)
    else -> t("courseReviews.range.between", "low" to low, "high" to high)
}
