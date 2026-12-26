package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import app.isctcompanion.core.GradeBand
import app.isctcompanion.core.GradeBands
import app.isctcompanion.design.Theme
import app.isctcompanion.design.heat
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

private fun name(band: GradeBand): String = t("courseReviews.band.${band.band}")

private fun said(bands: List<GradeBand>): String = "${t("courseReviews.grades")}: " +
    bands.filter { it.count > 0u }.joinToString(", ") { "${name(it)} ${it.count}" }

/** Self-reported grades. [warns] says that few gave a grade; not again where
 * few answered at all. */
@Composable
internal fun Grades(grades: GradeBands, warns: Boolean) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(t("courseReviews.grades"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        if (grades.few && warns) FewTag()
        if (grades.bands.any { it.count > 0u }) GradeColumns(grades.bands)
        if (grades.passed > 0u) Note(t("courseReviews.passed", "count" to grades.passed))
    }
}

/** The bands a column of strips stands under; the lowest mark of each is
 * enough there. */
@Composable
internal fun GradeHead(bands: List<GradeBand>, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().clearAndSetSemantics {},
        horizontalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        bands.forEach { band ->
            Text(
                if (band.band == "fail") name(band) else band.band,
                Modifier.weight(1f),
                style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted,
                textAlign = TextAlign.Center, maxLines = 1, softWrap = false, overflow = TextOverflow.Visible,
            )
        }
    }
}

/** One cell for each band: its count, darker the more of the marks it holds. */
@Composable
internal fun GradeStrip(bands: List<GradeBand>, modifier: Modifier = Modifier) {
    val label = said(bands)
    Row(
        modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = label },
        horizontalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        bands.forEach { band ->
            Text(
                if (band.count > 0u) band.count.toString() else "",
                Modifier.weight(1f)
                    .background(
                        if (band.count > 0u) heat(Theme.colors.ok, band.share) else Theme.colors.surface2,
                        RoundedCornerShape(Theme.radiusCourseMarker),
                    )
                    .padding(vertical = Theme.space1),
                style = MaterialTheme.typography.labelMedium.tabular(), color = Theme.colors.ink,
                textAlign = TextAlign.Center, maxLines = 1,
            )
        }
    }
}

/** One teacher's grades as columns, each as high as its part of the marks,
 * with its count on top. */
@Composable
private fun GradeColumns(bands: List<GradeBand>) {
    val label = said(bands)
    val (full, width) = with(LocalDensity.current) { 72.sp.toDp() to 26.sp.toDp() }
    Column(
        Modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = label },
        verticalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space1), verticalAlignment = Alignment.Bottom) {
            bands.forEach { band ->
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                    if (band.count > 0u) {
                        Text(
                            band.count.toString(),
                            style = MaterialTheme.typography.labelMedium.tabular(), color = Theme.colors.ink,
                        )
                    }
                    Box(
                        Modifier.width(width).height(full * band.share).background(
                            Theme.colors.ok,
                            RoundedCornerShape(topStart = Theme.radiusCourseMarker, topEnd = Theme.radiusCourseMarker),
                        ),
                    )
                }
            }
        }
        HorizontalDivider(color = Theme.colors.line)
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space1)) {
            bands.forEach { band ->
                Text(
                    name(band), Modifier.weight(1f),
                    style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted,
                    textAlign = TextAlign.Center, maxLines = 1, softWrap = false,
                )
            }
        }
    }
}
