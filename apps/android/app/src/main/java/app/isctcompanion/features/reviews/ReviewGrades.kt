package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.GradeBand
import app.isctcompanion.core.GradeBands
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

private fun name(band: GradeBand): String = t("courseReviews.band.${band.band}")

/** "80–89: 3 people", what a screen reader says for a bar. */
private fun spoken(band: GradeBand): String = "${name(band)}: ${t("courseReviews.people", "count" to band.count)}"

/** Self-reported grades: a bar for each band with its count. [warns] says that
 * few gave a grade; not again where few answered at all. */
@Composable
internal fun Grades(grades: GradeBands, warns: Boolean) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(t("courseReviews.grades"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        if (grades.few && warns) FewTag()
        if (grades.bands.any { it.count > 0u }) Bars(grades.bands)
        if (grades.passed > 0u) Note(t("courseReviews.passed", "count" to grades.passed))
    }
}

@Composable
private fun Bars(bands: List<GradeBand>) {
    val most = bands.maxOf { it.count }.coerceAtLeast(FULL).toFloat()
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(Theme.space2),
        verticalAlignment = Alignment.Bottom,
    ) {
        bands.forEach { band ->
            val label = spoken(band)
            Column(
                Modifier.weight(1f).clearAndSetSemantics { contentDescription = label },
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (band.count > 0u) Text(band.count.toString(), style = MaterialTheme.typography.labelSmall.tabular(), color = Theme.colors.ink)
                Box(
                    Modifier.fillMaxWidth()
                        .height(BAR_AREA * (band.count.toFloat() / most))
                        .background(Theme.colors.accent, RoundedCornerShape(topStart = Theme.radiusChip, topEnd = Theme.radiusChip)),
                )
                Text(name(band), style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted, maxLines = 1)
            }
        }
    }
}

/** Fewer people than this leave the bars short: one mark is no full bar. */
private const val FULL = 5u

/** The height the counts divide; geometry, not a style value. */
private val BAR_AREA = 72.dp
