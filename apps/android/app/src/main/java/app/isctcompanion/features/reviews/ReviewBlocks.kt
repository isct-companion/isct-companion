package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ThumbDown
import androidx.compose.material.icons.outlined.ThumbUp
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbUp
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import app.isctcompanion.core.OpposedRow
import app.isctcompanion.core.ReviewPeriod
import app.isctcompanion.core.TagCount
import app.isctcompanion.core.TagDetail
import app.isctcompanion.core.TagGroup
import app.isctcompanion.design.Card
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.heat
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
            period.opposed.forEach { Opposed(it) }
            period.grades?.let { Grades(it, warns = !period.few) }
            period.groups.forEach { Answers(it) }
        }
    }
}

/** Recommend or not as a thumb, where the words do not fit; filled once
 * chosen, and TalkBack reads the answer. */
@Composable
internal fun ReviewThumb(tag: String, modifier: Modifier = Modifier, selected: Boolean = false, tint: Color = LocalContentColor.current) {
    val icon = when {
        tag == "all.recommend" -> if (selected) Icons.Rounded.ThumbUp else Icons.Outlined.ThumbUp
        else -> if (selected) Icons.Rounded.ThumbDown else Icons.Outlined.ThumbDown
    }
    Icon(icon, ReviewLabels.tag(tag), modifier, tint)
}

/** Few people answered: what stands here may not speak for the class. */
@Composable
internal fun FewTag() = Tag(t("courseReviews.few"), color = Theme.colors.warn, soft = Theme.colors.warnSoft)

/** A question's two answers above the ends of their bar; one no one gave is
 * muted. */
@Composable
private fun Opposed(row: OpposedRow) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
        Row(Modifier.fillMaxWidth().clearAndSetSemantics {}, horizontalArrangement = Arrangement.SpaceBetween) {
            listOf(row.left, row.right).forEach {
                Text(
                    ReviewLabels.tag(it.tag),
                    style = MaterialTheme.typography.bodySmall,
                    color = if (it.count > 0u) Theme.colors.ink else Theme.colors.muted,
                )
            }
        }
        OpposedBar(row)
    }
}

/** A group's answers, most given first. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Answers(group: TagGroup) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(ReviewLabels.group(group.group), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(Theme.space3),
            verticalArrangement = Arrangement.spacedBy(Theme.space3),
        ) {
            group.tags.forEach { Answer(it) }
        }
    }
}

/** An answer with how many gave it, darker the more of the people did, and
 * what was said more of it. */
@Composable
private fun Answer(tag: TagCount) {
    Column(
        Modifier
            .background(heat(Theme.colors.muted, tag.share), RoundedCornerShape(Theme.radiusChip))
            .padding(horizontal = Theme.space4, vertical = Theme.space2),
    ) {
        Text(
            "${ReviewLabels.tag(tag.tag)} ${tag.count}",
            style = MaterialTheme.typography.bodyMedium.tabular(), color = Theme.colors.ink,
        )
        tag.details.forEach {
            Text(detail(it), style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink)
        }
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
