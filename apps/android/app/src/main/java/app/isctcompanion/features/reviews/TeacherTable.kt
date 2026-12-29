package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import app.isctcompanion.core.TeacherBlock
import app.isctcompanion.design.Card
import app.isctcompanion.design.FoldToggle
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular

/** Teachers shown before the rest is unfolded. */
private const val SHOWN = 5

/** A subject's teachers one under another, so what was said of them is read
 * down the columns; a tap picks one by its name. */
@Composable
internal fun TeacherTable(blocks: List<TeacherBlock>, picked: TeacherBlock, pick: (String) -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    Card {
        Head(blocks)
        (if (open) blocks else blocks.take(SHOWN)).forEach { block ->
            TeacherRow(block, block.teachers == picked.teachers) { pick(ReviewLabels.teachers(block.teachers)) }
        }
        if (blocks.size > SHOWN) {
            Box(Modifier.padding(horizontal = Theme.rowX)) {
                FoldToggle(
                    open,
                    if (open) t("common.showLess") else t("common.countMore", "count" to blocks.size - SHOWN),
                ) { open = !open }
            }
        }
    }
}

/** Names the two columns. */
@Composable
private fun Head(blocks: List<TeacherBlock>) {
    Row(
        Modifier.fillMaxWidth().padding(start = Theme.rowX, end = Theme.rowX, top = Theme.rowY).clearAndSetSemantics {},
        horizontalArrangement = Arrangement.spacedBy(Theme.space6),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween) {
            blocks.firstNotNullOfOrNull { it.compared.recommend }?.let { row ->
                listOf(row.left, row.right).forEach {
                    ReviewThumb(it.tag, Modifier.size(Theme.space8), tint = Theme.colors.muted)
                }
            }
        }
        GradeHead(blocks.map { it.compared.bands }.firstOrNull { it.isNotEmpty() }.orEmpty(), Modifier.weight(1f))
    }
}

@Composable
private fun TeacherRow(block: TeacherBlock, picked: Boolean, pick: () -> Unit) {
    val compared = block.compared
    val people = t("courseReviews.people", "count" to compared.people)
    Column(
        Modifier.fillMaxWidth()
            .background(if (picked) Theme.colors.accentSoft else Theme.colors.surface)
            .selectable(picked, role = Role.RadioButton, onClick = pick)
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalArrangement = Arrangement.spacedBy(Theme.space2),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space3), verticalAlignment = Alignment.CenterVertically) {
            Text(ReviewLabels.teachers(block.teachers), Modifier.weight(1f), color = Theme.colors.ink)
            if (compared.early) Note(t("courseReviews.early"))
            Icon(Icons.Outlined.Group, null, Modifier.size(Theme.space7), tint = Theme.colors.muted)
            Text(
                compared.people.toString(),
                Modifier.semantics { contentDescription = people },
                style = LocalTextStyle.current.tabular(), color = Theme.colors.muted,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space6), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { compared.recommend?.let { OpposedBar(it) } }
            Box(Modifier.weight(1f)) { if (compared.bands.isNotEmpty()) GradeStrip(compared.bands) }
        }
    }
}
