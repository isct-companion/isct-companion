package app.isctcompanion.features.settings

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SyncChoice
import app.isctcompanion.core.SyncConflict
import app.isctcompanion.core.SyncValue
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** The fields two devices both changed, while the person chose to be asked:
 * Core lists them, and the newer value stays in use until one is picked. */
@Composable
internal fun SyncConflictsSection() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var conflicts by remember { mutableStateOf<List<SyncConflict>>(emptyList()) }
    LaunchedEffect(model.contentRevision) { conflicts = model.syncConflicts() }
    if (conflicts.isEmpty()) return
    Spacer(Modifier.height(Theme.space4))
    SectionLabel(t("syncConflicts.title"))
    conflicts.forEachIndexed { index, conflict ->
        if (index > 0) Spacer(Modifier.height(Theme.space4))
        Card {
            conflict.choices.forEachIndexed { place, choice ->
                if (place > 0) RowDivider(inset = Theme.rowX)
                ChoiceRow(conflict, choice, inUse = place == 0) {
                    scope.launch {
                        model.resolveSyncConflict(conflict, choice.edit)
                        conflicts = model.syncConflicts()
                    }
                }
            }
        }
    }
    Footer(t("syncConflicts.footer"))
}

@Composable
private fun ChoiceRow(conflict: SyncConflict, choice: SyncChoice, inUse: Boolean, onKeep: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier.fillMaxWidth().clickable(onClick = onKeep).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                listOfNotNull(conflict.subject, t("syncConflicts.field.${conflict.`field`}")).joinToString(" · "),
                color = Theme.colors.ink,
            )
            Text(
                listOfNotNull(
                    t(if (choice.thisDevice) "syncConflicts.thisDevice" else "syncConflicts.otherDevice"),
                    Format.due(choice.at),
                    if (inUse) t("syncConflicts.inUse") else null,
                ).joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = Theme.colors.muted,
            )
        }
        when (val value = choice.value) {
            is SyncValue.Text -> Text(value.text, color = Theme.colors.ink)
            is SyncValue.Color -> Box(
                Modifier.size(18.dp).clip(CircleShape).background(courseColor(value.color))
                    .semantics { contentDescription = value.color },
            )
            is SyncValue.Named -> Text(t("syncConflicts.value.${value.name}"), color = Theme.colors.ink)
            SyncValue.Unshown -> {}
        }
    }
}
