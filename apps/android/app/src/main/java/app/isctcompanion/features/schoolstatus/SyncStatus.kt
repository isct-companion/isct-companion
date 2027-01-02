package app.isctcompanion.features.schoolstatus

import app.isctcompanion.design.LocalReducedMotion
import app.isctcompanion.design.Motion
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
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
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.PauseCircle
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import kotlinx.coroutines.delay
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

/** The indicator beside the page title, as a button that opens the
 * connection sheet. When work the person started finishes cleanly, a check
 * shows in its place for a moment. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SyncRingButton() {
    val model = LocalModel.current
    var sheet by remember { mutableStateOf(false) }
    var done by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    val snapshot = model.sync.snapshot
    val nowBusy = snapshot?.attention?.busy == true
    LaunchedEffect(nowBusy) {
        val finished = busy && !nowBusy && snapshot?.indicator == null
        busy = nowBusy
        if (!finished) return@LaunchedEffect
        done = true
        delay(1_600)
        done = false
    }
    val indicator = snapshot?.indicator
    if (snapshot != null && indicator != null) {
        IconButton(onClick = { sheet = true }, modifier = Modifier.semantics { contentDescription = snapshot.line }) {
            SyncIndicatorView(indicator)
        }
    } else {
        val reduced = LocalReducedMotion.current
        AnimatedVisibility(
            done,
            enter = if (reduced) fadeIn(Motion.fast()) else scaleIn(Motion.baseSpring()) + fadeIn(Motion.base()),
            exit = if (reduced) fadeOut(Motion.fast()) else scaleOut(Motion.baseSpring()) + fadeOut(Motion.base()),
        ) {
            Box(Modifier.size(48.dp).semantics { contentDescription = t("syncStatus.updated") }, Alignment.Center) {
                Icon(Icons.Rounded.CheckCircle, null, tint = Theme.colors.ok)
            }
        }
    }
    if (sheet) {
        ModalBottomSheet(onDismissRequest = { sheet = false }, containerColor = Theme.colors.bg) {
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
