package app.isctcompanion.features.timetable

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ReviewLesson
import app.isctcompanion.core.SessionDecision
import app.isctcompanion.core.SessionField
import app.isctcompanion.core.SessionIssue
import app.isctcompanion.core.SessionMark
import app.isctcompanion.core.SessionReview
import app.isctcompanion.design.ConflictChoice
import app.isctcompanion.design.ConflictLabel
import app.isctcompanion.design.FormSheet
import app.isctcompanion.design.Format
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** 今日's line while class changes wait for the person; it leaves with the
 * last of them, so it has no close button. */
@Composable
internal fun SessionReviewNotice(count: Int) {
    var open by remember { mutableStateOf(false) }
    NoticeBanner(Theme.colors.warnSoft) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space5)) {
            Icon(Icons.Rounded.Warning, null, tint = Theme.colors.warn)
            Text(
                t("sessionReview.waiting", "count" to count), style = MaterialTheme.typography.bodyMedium,
                color = Theme.colors.ink, modifier = Modifier.weight(1f),
            )
            TextButton(onClick = { open = true }) { Text(t("sessionReview.open")) }
        }
    }
    if (open) SessionReviewsSheet(opened = null) { open = false }
}

/** The class changes that wait (Core's `SessionReviews`), and the one chosen.
 * With [opened] it shows that one alone and closes once it is settled. */
@Composable
internal fun SessionReviewsSheet(opened: String?, dismiss: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val reviews = model.sessionReviews
    var chosen by remember { mutableStateOf(opened) }
    var busy by remember { mutableStateOf(false) }
    var note by remember { mutableStateOf<String?>(null) }
    val review = reviews.firstOrNull { it.id == chosen } ?: reviews.singleOrNull()?.takeIf { opened == null }
    val finished = if (opened == null) reviews.isEmpty() else review == null
    LaunchedEffect(finished) { if (finished) dismiss() }
    if (finished) return
    // A refused decision was made on a review that changed since it was
    // shown: the model has read it again, and the person is asked again.
    suspend fun decide(row: SessionReview, decision: SessionDecision) {
        note = null
        if (!model.decideSession(row, decision)) note = t("sessionReview.changed")
    }
    fun run(row: SessionReview, decision: SessionDecision) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                decide(row, decision)
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                note = AppModel.describe(error)
            } finally {
                busy = false
            }
        }
    }
    FormSheet(
        review?.title ?: t("sessionReview.title"), dismiss, busy,
        actions = {
            if (review != null && opened == null && reviews.size > 1) {
                TextButton(enabled = !busy, onClick = { chosen = null; note = null }) { Text(t("common.back")) }
            }
            TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.close")) }
        },
    ) {
        note?.let { Text(it, color = Theme.colors.danger) }
        if (review == null) {
            for (row in reviews) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                    Column(Modifier.weight(1f)) {
                        Text(row.title, color = Theme.colors.ink)
                        Text(row.changed.text(), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                    }
                    TextButton(onClick = { chosen = row.id }) { Text(t("sessionReview.open")) }
                }
            }
        } else {
            key(review.id) {
                ReviewDetail(review, busy, { decide(review, it) }) { run(review, it) }
            }
        }
    }
}

/** One change that waits, and the decisions Core takes on it. None is chosen
 * for the person; the nearest class only comes first. */
@Composable
private fun ReviewDetail(
    review: SessionReview,
    busy: Boolean,
    decide: suspend (SessionDecision) -> Unit,
    run: (SessionDecision) -> Unit,
) {
    val notices = LocalModel.current.notices
    ConflictLabel(
        t(
            when (review.issue) {
                SessionIssue.FIELDS -> "sessionReview.fields"
                SessionIssue.MISSING -> "sessionReview.missing"
                SessionIssue.OCCUPIED -> "sessionReview.occupied"
                SessionIssue.AMBIGUOUS -> "sessionReview.ambiguous"
            },
        ),
    )
    val mine = review.changed.text()
    if (review.issue == SessionIssue.FIELDS) {
        Text(mine)
        for (row in review.fields) {
            key(row.field) {
                ConflictChoice(
                    row.field.label(), row.field.text(row.mine), row.field.text(row.current),
                    onKeep = { decide(SessionDecision.Keep(row.field)) },
                    onFollow = { decide(SessionDecision.Follow(row.field)) },
                )
            }
        }
        return
    }
    Text(t("exam.yourEditValue", "value" to mine))
    review.current?.let { Text(t("sessionReview.now", "value" to it.text())) }
    val candidates = review.candidates.sortedByDescending { it == review.suggested }
    if (candidates.isNotEmpty()) {
        Text(t("sessionReview.whichClass"), style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
        for (lesson in candidates) {
            OutlinedButton(
                enabled = !busy, modifier = Modifier.fillMaxWidth(),
                onClick = { run(SessionDecision.Attach(lesson.date, lesson.startTime, lesson.endTime)) },
            ) {
                Text(lesson.text(), modifier = Modifier.weight(1f))
                if (lesson == review.suggested) Tag(t("sessionReview.nearest"))
            }
        }
    }
    if (review.canKeepAsOwn) {
        OutlinedButton(enabled = !busy, modifier = Modifier.fillMaxWidth(), onClick = { run(SessionDecision.Personal) }) {
            Text(t("sessionReview.keepAsOwn"))
        }
    }
    TextButton(
        enabled = !busy, modifier = Modifier.fillMaxWidth(),
        onClick = {
            notices.confirm(
                t("sessionReview.discardTitle"), t("sessionReview.discard"),
                t("sessionReview.discardBody", "value" to mine), destructive = true,
            ) { run(SessionDecision.Discard) }
        },
    ) { Text(t("sessionReview.discard"), color = Theme.colors.danger) }
}

/** `2026/11/25 (水) 08:50–10:30 · M-B104 · 試験` */
private fun ReviewLesson.text(): String = listOfNotNull(
    "${Format.dayTitle(date)} $startTime–$endTime",
    room?.takeIf { it.isNotEmpty() },
    mark.takeIf { it != SessionMark.CLASS }?.label(),
).joinToString(" · ")

private fun SessionMark.label(): String = t(
    when (this) {
        SessionMark.CLASS -> "sessionReview.class"
        SessionMark.EXAM -> "common.exam"
        SessionMark.QUIZ -> "common.quiz"
        SessionMark.CANCELLED -> "common.noClass"
    },
)

private fun SessionField.label(): String = t(
    when (this) {
        SessionField.WHEN -> "sessionReview.time"
        SessionField.ROOM -> "common.room"
        SessionField.MARK -> "sessionReview.kind"
        SessionField.TITLE -> "courses.title"
        SessionField.EXAM -> "common.exam"
    },
)

/** A field's value as shown; Core names a mark by its code. */
private fun SessionField.text(value: String?): String = when {
    value.isNullOrEmpty() -> t("sessionReview.none")
    this == SessionField.MARK -> SessionMark.valueOf(value.uppercase()).label()
    else -> value
}
