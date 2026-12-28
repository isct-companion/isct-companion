package app.isctcompanion.features.reviews

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.InputChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.MyReview
import app.isctcompanion.core.MyReviews
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.errorCopyKey
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.Card
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import app.isctcompanion.features.pastexams.wire
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The person's own reviews, after the phone's owner check (Core runs it):
 * each with where it stands, the tags the model added, edit and delete. */
@Composable
fun MyReviewsScreen() {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    val context = LocalContext.current
    var mine by remember { mutableStateOf<MyReviews?>(null) }

    suspend fun load() {
        // Refused by the device check, what it opened before goes too.
        mine = (calls.call(ReviewAction.Mine) as? ReviewAnswer.Mine)?.mine
    }
    // Leaving the app ends a reading: its answer would show unchecked later.
    var reading by remember { mutableStateOf<Job?>(null) }
    var resumed by remember { mutableStateOf(false) }
    fun read() {
        reading?.cancel()
        if (resumed) reading = scope.launch { load() }
    }
    // Back from editing one, the list reads again.
    LifecycleResumeEffect(Unit) {
        resumed = true
        read()
        onPauseOrDispose {
            resumed = false
            reading?.cancel()
            mine = null
        }
    }

    ReviewPage(calls, t("courseReviews.mine"), navigationIcon = { BackButton { navigator.back() } }) {
        val shown = mine
        when {
            shown != null -> LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(Theme.gutter),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                if (shown.offline) item(key = "offline") { NoticeBanner(t("courseReviews.mineOffline"), Theme.colors.surface2) }
                shown.suspendedUntil?.let { until ->
                    item(key = "suspended") {
                        NoticeBanner(
                            t("courseReviews.suspendedUntil", "until" to until),
                            Theme.colors.dangerSoft,
                        ) {
                            shown.suspensionCode?.let { code ->
                                TextButton(onClick = {
                                    context.getSystemService(ClipboardManager::class.java)
                                        .setPrimaryClip(ClipData.newPlainText(t("courseReviews.copySuspensionCode"), code))
                                }) { Text(t("courseReviews.copySuspensionCode")) }
                            }
                        }
                    }
                }
                shown.warning?.let { reason ->
                    item(key = "warning") { NoticeBanner(t("courseReviews.warning", "reason" to ReviewLabels.reason(reason)), Theme.colors.warnSoft) }
                }
                if (shown.needsIdentity) item(key = "identity") { NeedIdentity() }
                else if (shown.reviews.isEmpty()) item(key = "empty") { Text(t("courseReviews.none"), color = Theme.colors.muted) }
                items(shown.reviews, key = { it.draft.subject }) { review ->
                    MyReviewCard(
                        review, calls.busy,
                        edit = { navigator.openReviewForm(subject = review.draft.subject) },
                        delete = {
                            model.notices.confirm(t("courseReviews.deleteConfirm"), t("common.delete"), destructive = true) {
                                scope.launch { if (calls.call(ReviewAction.Delete(review.draft.subject)) != null) read() }
                            }
                        },
                        dropTag = { tag ->
                            scope.launch { if (calls.call(ReviewAction.DropAiTag(review.draft.subject, tag)) != null) read() }
                        },
                    )
                }
            }
            calls.busy -> Loading()
            else -> Column(Modifier.fillMaxSize().padding(Theme.gutter), Arrangement.Center, Alignment.CenterHorizontally) {
                Text(t("courseReviews.mineLocked"), color = Theme.colors.muted)
                TextButton(onClick = { read() }) { Text(t("common.retry")) }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun MyReviewCard(review: MyReview, busy: Boolean, edit: () -> Unit, delete: () -> Unit, dropTag: (String) -> Unit) {
    Card {
        Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Text(review.title, color = Theme.colors.ink, fontWeight = FontWeight.SemiBold)
            review.state?.let { Note(t("courseReviews.state.${it.wire}")) }
            review.refused?.let {
                Text(t(errorCopyKey(it)), style = MaterialTheme.typography.bodySmall, color = Theme.colors.danger)
            }
            review.reason?.let { Note(t("courseReviews.textNotPublic", "reason" to ReviewLabels.reason(it))) }
            val added = review.aiTags.filter { it !in review.draft.aiDropped }
            if (added.isNotEmpty()) {
                Note(t("courseReviews.aiTags"))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                    added.forEach { tag ->
                        InputChip(
                            selected = false,
                            enabled = !busy,
                            onClick = { dropTag(tag) },
                            label = { Text(ReviewLabels.tag(tag)) },
                            trailingIcon = { Icon(Icons.Rounded.Close, t("courseReviews.removeAiTag"), Modifier.size(FilterChipDefaults.IconSize)) },
                        )
                    }
                }
            }
            if (review.removedTags.isNotEmpty()) {
                Note(t("courseReviews.removedTags"))
                Text(
                    review.removedTags.joinToString(" · ") { ReviewLabels.tag(it) },
                    style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink,
                )
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                TextButton(enabled = !busy, onClick = edit) { Text(t("common.edit")) }
                TextButton(enabled = !busy, onClick = delete) { Text(t("common.delete"), color = Theme.colors.danger) }
            }
        }
    }
}
