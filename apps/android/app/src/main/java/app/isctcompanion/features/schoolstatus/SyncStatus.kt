package app.isctcompanion.features.schoolstatus

import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.clickable
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material.icons.rounded.CloudDone
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Build
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.PauseCircle
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.Held
import app.isctcompanion.core.SyncPriority
import app.isctcompanion.core.SyncSnapshot
import app.isctcompanion.core.SyncWork
import kotlinx.coroutines.launch

/* Words for Core's sync snapshot (`plan`). Core decides what runs, what
 * waits, what failed and when it retries; these only name it, with the iOS
 * shell's strings (`Features/SchoolStatus/SchoolStatusViews.swift`). */

/** What the header shows for Core's runs: a ring only when a run has a
 * total, a spinner for other work, an icon when everything waits or failed,
 * or the school works on a site. */
sealed interface SyncIndicator {
    data class Progress(val fraction: Float, val emphasized: Boolean) : SyncIndicator
    data class Spinner(val emphasized: Boolean) : SyncIndicator
    data object Failed : SyncIndicator
    data object Held : SyncIndicator
    data object Maintenance : SyncIndicator
}

val SyncSnapshot.showsLoading: Boolean
    get() = attention.primary is SyncWork.Active || attention.primary is SyncWork.Resetting

val SyncSnapshot.indicator: SyncIndicator?
    get() = when (val work = attention.primary) {
        is SyncWork.Resetting -> SyncIndicator.Spinner(true)
        is SyncWork.Held -> SyncIndicator.Held
        is SyncWork.Problem -> SyncIndicator.Failed
        is SyncWork.Maintenance -> SyncIndicator.Maintenance
        is SyncWork.Active -> runs.firstOrNull { it.run == work.run }?.let { run ->
            val emphasized = run.priority != SyncPriority.BACKGROUND
            val total = run.total?.toLong()
            if (total == null) SyncIndicator.Spinner(emphasized)
            else SyncIndicator.Progress(minOf(run.done.toLong(), total).toFloat() / maxOf(total, 1L), emphasized)
        }
        null -> null
    }

@Composable
fun SyncIndicatorView(indicator: SyncIndicator) {
    when (indicator) {
        is SyncIndicator.Progress -> CircularProgressIndicator(
            progress = { maxOf(0.03f, indicator.fraction) }, modifier = Modifier.size(20.dp), strokeWidth = 3.dp,
            color = if (indicator.emphasized) Theme.colors.accent else Theme.colors.muted, trackColor = Theme.colors.line,
        )
        is SyncIndicator.Spinner -> CircularProgressIndicator(
            Modifier.size(18.dp), strokeWidth = 2.dp, color = if (indicator.emphasized) Theme.colors.accent else Theme.colors.muted,
        )
        SyncIndicator.Failed -> Icon(Icons.Rounded.ErrorOutline, null, tint = Theme.colors.danger)
        SyncIndicator.Held -> Icon(Icons.Rounded.PauseCircle, null, tint = Theme.colors.muted)
        SyncIndicator.Maintenance -> Icon(Icons.Rounded.Build, null, tint = Theme.colors.warn)
    }
}

/** How the school's data stands, always in view: the work under way or what
 * waits, else a check. Opens the connection sheet. */
@Composable
fun SyncStatusButton(modifier: Modifier = Modifier) {
    val snapshot = LocalModel.current.sync.snapshot ?: return
    var open by rememberSaveable { mutableStateOf(false) }
    val line = snapshot.line
    Box(
        modifier
            .size(44.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button) { open = true }
            .semantics { contentDescription = line },
        contentAlignment = Alignment.Center,
    ) {
        val indicator = snapshot.indicator
        if (indicator != null) SyncIndicatorView(indicator)
        else Icon(Icons.Rounded.CloudDone, null, tint = Theme.colors.muted, modifier = Modifier.size(20.dp))
    }
    if (open) ConnectionSheet { open = false }
}

/** Each school source with its last update, then what runs now. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConnectionSheet(dismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = dismiss, containerColor = Theme.colors.bg) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = Theme.gutter).padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            Text(
                t("common.schoolConnection"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.ink, modifier = Modifier.padding(horizontal = Theme.space8),
            )
            SyncSections()
        }
    }
}

/** First launch after signing in: 今日 has nothing yet, so say what is being
 * read instead of showing a blank page. */
@Composable
fun FirstLoadCard(snapshot: SyncSnapshot) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space7),
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .background(Theme.colors.surface)
            .padding(Theme.cardPadding),
    ) {
        SyncIndicatorView(snapshot.indicator ?: SyncIndicator.Spinner(true))
        Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Text(t("syncStatus.loadingSchoolData"), fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            Text(snapshot.line, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, maxLines = 2)
        }
    }
}
