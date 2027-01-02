package app.isctcompanion.features.today

import app.isctcompanion.SchoolPageRoute
import app.isctcompanion.AssignmentRoute
import app.isctcompanion.design.t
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
import app.isctcompanion.design.DeadlineChip
import app.isctcompanion.design.Format
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.Theme
import app.isctcompanion.design.tabular
import java.time.Instant

/** A hero card; [surface] is its background, the 'now' tint for a class. */
@Composable
private fun Hero(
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
private fun HeroLine(text: String, tint: Color, trailing: @Composable () -> Unit = {}) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            text, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = tint,
            maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f),
        )
        trailing()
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
