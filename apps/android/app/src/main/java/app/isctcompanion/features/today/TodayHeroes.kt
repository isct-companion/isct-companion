package app.isctcompanion.features.today

import app.isctcompanion.SchoolPageRoute
import app.isctcompanion.AssignmentRoute
import app.isctcompanion.design.t
import app.isctcompanion.core.OccurrenceKind
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.TodayClass
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.Format
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.Theme
import app.isctcompanion.design.CountingText
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.nowTint
import app.isctcompanion.design.tabular
import java.time.Instant

/** A hero card; [surface] is its background, the 'now' tint for a class. */
@Composable
internal fun Hero(
    surface: Modifier,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Column(
        surface
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(Theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(Theme.space5),
    ) { content() }
}

@Composable
internal fun HeroLine(text: String, tint: Color, trailing: @Composable () -> Unit = {}) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = tint,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        trailing()
    }
}

/** The current class card's zoom id; one hero shows at a time. */
private const val HERO_ZOOM = "hero"

/** In class: minutes left, progress and end time. */
@Composable
internal fun CurrentClassHero(item: TodayClass, now: Instant) {
    val tint = courseColor(item.occurrence.color)
    val starts = Format.date(item.startsAt) ?: now
    val ends = Format.date(item.endsAt) ?: now
    val total = maxOf(ends.toEpochMilli() - starts.toEpochMilli(), 1L)
    val progress = ((now.toEpochMilli() - starts.toEpochMilli()).toFloat() / total).coerceIn(0f, 1f)
    val navigator = LocalNavigator.current
    val id = item.occurrence.courseId
    Hero(
        Modifier
            .courseZoomSource(HERO_ZOOM.takeIf { id != null })
            .nowTint(tint, Theme.colors, RoundedCornerShape(Theme.radiusPanel)),
        onClick = id?.let { { navigator.openCourse(it, HERO_ZOOM) } },
    ) {
        HeroLine(
            listOfNotNull(
                when {
                    item.occurrence.kind != OccurrenceKind.EXAM -> t("today.inClass")
                    item.occurrence.quiz == true -> t("today.quizInProgress")
                    else -> t("today.examInProgress")
                },
                Format.periods(item.periods), item.occurrence.roomLabel,
            ).filter { it.isNotEmpty() }.joinToString(" · "),
            tint,
        ) {
            Text(
                t("today.untilTime", "time" to item.occurrence.endTime), style = MaterialTheme.typography.bodyMedium.tabular(),
                fontWeight = FontWeight.SemiBold, color = tint,
            )
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            // The figure sits where the language puts the count: あと 45 分,
            // 45 min left, 还剩 45 分钟.
            val words = t("today.countMinLeft").split("{{count}}").map { it.trim() }
            words.first().takeIf { it.isNotEmpty() }?.let {
                Text(it, style = MaterialTheme.typography.titleLarge, color = Theme.colors.ink, modifier = Modifier.padding(bottom = Theme.space4))
            }
            CountingText(
                "${maxOf(Format.minutes(ends, now), 0)}", fontWeight = FontWeight.Bold,
                style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink,
            )
            words.getOrNull(1)?.takeIf { it.isNotEmpty() }?.let {
                Text(it, style = MaterialTheme.typography.titleLarge, color = Theme.colors.ink, modifier = Modifier.padding(bottom = Theme.space4))
            }
        }
        LinearProgressIndicator(
            progress = { progress }, color = tint, trackColor = tint.copy(alpha = 0.2f),
            modifier = Modifier.fillMaxWidth(),
        )
        CourseTitle(item.occurrence.title)
    }
}

/** After classes: tonight's nearest deadline on the danger tint; the card
 * opens the assignment, its button the LMS submission page. */
@Composable
internal fun TonightHero(item: DeadlineItem, now: Instant) {
    val navigator = LocalNavigator.current
    Hero(
        Modifier.background(Theme.colors.dangerSoft, RoundedCornerShape(Theme.radiusPanel)),
        onClick = { navigator.open(AssignmentRoute(item.assignmentId)) },
    ) {
        // The chip's own danger-soft fill would vanish into the card.
        HeroLine(t("today.dueTonight"), Theme.colors.danger) { DeadlineChip(item, fill = Theme.colors.surface) }
        Text(
            Format.date(item.dueAt)?.let(Format::time) ?: Format.due(item.dueAt, now), fontWeight = FontWeight.Bold,
            style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink,
        )
        Text(item.title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
        item.courseTitle?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted) }
        item.sourceUrl?.let { url ->
            ActionButton(
                t("today.openSubmissionPage"),
                { navigator.open(SchoolPageRoute(SchoolSite.SCIENCE_LMS, url, item.title)) },
                icon = Icons.AutoMirrored.Rounded.OpenInNew,
                danger = true,
            )
        }
    }
}

/** The hero's course title. The whole card opens the course, so, as on
 * iOS, it carries no chevron. */
@Composable
private fun CourseTitle(title: String) {
    Text(
        title, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold,
        color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis,
    )
}
