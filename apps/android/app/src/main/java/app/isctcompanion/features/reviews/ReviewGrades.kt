package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.GradeBand
import app.isctcompanion.core.GradeBands
import app.isctcompanion.core.TeacherBlock
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

/** The recent grades of each block that has any in a band, to stand side by side. */
internal fun recentGrades(blocks: List<TeacherBlock>): List<Pair<String, GradeBands>> = blocks.mapNotNull { block ->
    val grades = block.periods.firstOrNull { !it.early }?.grades
    grades?.takeIf(::banded)?.let { ReviewLabels.teachers(block.teachers) to it }
}

/** Not only passes without a mark. */
private fun banded(grades: GradeBands): Boolean = grades.bands.any { it.count > 0u }

private fun name(band: GradeBand): String = t("courseReviews.band.${band.band}")

/** "80–89: 3 people", what a screen reader says for a bar. */
private fun spoken(band: GradeBand): String = "${name(band)}: ${t("courseReviews.people", "count" to band.count)}"

/** Self-reported grades: a bar for each band with its count. */
@Composable
internal fun Grades(grades: GradeBands) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(t("courseReviews.grades"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        if (banded(grades)) Bars(grades.bands)
        if (grades.passed > 0u) Note(t("courseReviews.passed", "count" to grades.passed))
        Note(t("courseReviews.gradesVoluntary"))
        if (grades.few) Note(t("courseReviews.few"))
    }
}

@Composable
private fun Bars(bands: List<GradeBand>) {
    val most = bands.maxOf { it.count }.toFloat()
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
                Text(band.count.toString(), style = MaterialTheme.typography.labelSmall.tabular(), color = Theme.colors.ink)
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

/** Each teacher's recent grades as one bar split into the bands. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun GradesCompare(blocks: List<Pair<String, GradeBands>>) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        SectionLabel(t("courseReviews.gradesCompare"))
        Card {
            Column(
                Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                blocks.forEach { (teachers, grades) -> StackedBar(teachers, grades.bands) }
                val bands = blocks.first().second.bands
                FlowRow(
                    // The bars say their bands themselves.
                    Modifier.clearAndSetSemantics {},
                    horizontalArrangement = Arrangement.spacedBy(Theme.space4),
                    verticalArrangement = Arrangement.spacedBy(Theme.space1),
                ) {
                    bands.forEachIndexed { index, band ->
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
                            Box(Modifier.size(SWATCH).background(bandColor(index, bands.size), RoundedCornerShape(Theme.radiusCourseMarker)))
                            Text(name(band), style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StackedBar(teachers: String, bands: List<GradeBand>) {
    val label = bands.joinToString(", ", prefix = "$teachers: ") { spoken(it) }
    Column(
        Modifier.clearAndSetSemantics { contentDescription = label },
        verticalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        Text(teachers, style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink)
        Row(
            Modifier.fillMaxWidth().height(STACK_HEIGHT).clip(RoundedCornerShape(Theme.radiusChip)),
            horizontalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            bands.forEachIndexed { index, band ->
                if (band.count > 0u) {
                    Box(Modifier.weight(band.count.toFloat()).fillMaxHeight().background(bandColor(index, bands.size)))
                }
            }
        }
    }
}

/** From pale to the full accent, the higher the band. */
@Composable
private fun bandColor(index: Int, bands: Int): Color =
    courseMix(Theme.colors.accent, (index + 1).toFloat() / bands, Theme.colors.surface2)

// The charts' geometry: the height the counts divide, a stacked bar and a legend mark.
private val BAR_AREA = 96.dp
private val STACK_HEIGHT = 20.dp
private val SWATCH = 10.dp
