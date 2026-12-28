package app.isctcompanion.features.reviews

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.TakenCourse
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.Card
import app.isctcompanion.design.QuarterMenu
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import java.io.Serializable
import kotlinx.coroutines.launch

/** A score as typed: digits only, 0–100; null for anything else. */
internal fun parseScore(text: String): UByte? = text.toIntOrNull()?.takeIf { it in 0..100 }?.toUByte()

/** Whether [text] may stand in the score field: empty, or a score. */
internal fun scoreTyping(text: String): Boolean = text.isEmpty() || (text.all(Char::isDigit) && parseScore(text) != null)

/** What one row was given inline: an overall answer, a score as typed. */
private data class QuickAnswer(val tag: String? = null, val score: String = "") : Serializable

/**
 * "Review my courses": the courses taken in a quarter. A course not yet
 * reviewed takes an overall answer and a score in place; the full form is a
 * tap away. One Send submits every touched row of any
 * quarter together, so it says how many.
 */
@Composable
fun ReviewTakenScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var courses by remember { mutableStateOf<List<TakenCourse>?>(null) }
    var term by rememberSaveable { mutableStateOf<String?>(null) }
    var quick by remember { mutableStateOf<List<String>>(emptyList()) }
    var needsIdentity by remember { mutableStateOf(false) }
    // Kept while a course's reviews are looked at.
    var answers by rememberSaveable { mutableStateOf(emptyMap<String, QuickAnswer>()) }

    suspend fun load(keepError: Boolean = false) {
        (calls.call(ReviewAction.Taken, keepError) as? ReviewAnswer.Taken)?.let {
            courses = it.courses
            // Reviewed meanwhile, a row has nothing to send.
            val open = it.courses.filter { course -> course.quick }.map { course -> course.courseId }.toSet()
            answers = answers.filterKeys { id -> id in open }
            term = term ?: it.term
            quick = it.quick
            needsIdentity = it.needsIdentity
        }
    }
    // Back from the full form, a course may now be reviewed.
    LifecycleResumeEffect(Unit) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }

    val drafts = courses.orEmpty().mapNotNull { course ->
        val answer = answers[course.courseId]?.takeIf { course.quick } ?: return@mapNotNull null
        val score = parseScore(answer.score)
        if (answer.tag == null && score == null) return@mapNotNull null
        course.draft.copy(tags = listOfNotNull(answer.tag), score = score)
    }

    ReviewPage(calls, t("courseReviews.reviewTaken"), navigationIcon = { BackButton { navigator.back() } }, actions = {
        val terms = courses.orEmpty().map { it.term }.distinct().sorted()
        if (terms.isNotEmpty()) QuarterMenu(term, terms) { term = it }
    }) {
        val shown = courses
        when {
            shown != null -> Column(Modifier.fillMaxSize().imePadding()) {
                LazyColumn(
                    Modifier.weight(1f),
                    contentPadding = PaddingValues(Theme.gutter),
                    verticalArrangement = Arrangement.spacedBy(Theme.space4),
                ) {
                    if (needsIdentity) item(key = "identity") { NeedIdentity() }
                    if (shown.isEmpty()) item { Text(t("courseReviews.noTaken"), color = Theme.colors.muted) }
                    val taken = shown.filter { it.term == term }
                    if (taken.isNotEmpty()) item(key = "term:$term") {
                        Card {
                            taken.forEachIndexed { index, course ->
                                if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
                                TakenRow(
                                    course,
                                    quick,
                                    answers[course.courseId] ?: QuickAnswer(),
                                    enabled = !calls.busy && !needsIdentity,
                                    change = { answers = answers + (course.courseId to it) },
                                    openSubject = { navigator.openReviewSubject(subject = course.subject, courseId = course.courseId) },
                                    open = { navigator.openReviewForm(subject = course.subject, courseId = course.courseId) },
                                )
                            }
                        }
                    }
                }
                ActionButton(
                    t("courseReviews.submitAll") + if (drafts.isEmpty()) "" else " (${drafts.size})",
                    {
                        scope.launch {
                            if (calls.call(ReviewAction.SubmitQuick(drafts)) != null) {
                                answers = emptyMap()
                                model.notices.show(t("courseReviews.submitted"))
                                load()
                            } else {
                                // One was refused; the others went, and their rows are read again.
                                load(keepError = true)
                            }
                        }
                    },
                    modifier = Modifier.fillMaxWidth().padding(Theme.gutter),
                    enabled = !calls.busy && drafts.isNotEmpty(),
                )
            }
            calls.busy -> Loading()
            else -> Box(Modifier.fillMaxSize(), Alignment.Center) {
                TextButton(onClick = { scope.launch { load() } }) { Text(t("common.retry")) }
            }
        }
    }
}

/** One course: its title and teachers, which open its reviews, the form behind a button, and for a
 * course not yet reviewed the overall answer and score in place. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TakenRow(course: TakenCourse, quick: List<String>, answer: QuickAnswer, enabled: Boolean, change: (QuickAnswer) -> Unit, openSubject: () -> Unit, open: () -> Unit) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalArrangement = Arrangement.spacedBy(Theme.space3),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(
                Modifier.weight(1f).clickable(enabled = course.subject != null, onClick = openSubject),
                verticalArrangement = Arrangement.spacedBy(Theme.space1),
            ) {
                Text(course.title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
                val teachers = course.teachers.joinToString(" / ")
                if (teachers.isNotBlank()) {
                    Text(teachers, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (course.subject != null) {
                TextButton(onClick = open, enabled = enabled) { Text(t(if (course.reviewed) "courseReviews.edit" else "courseReviews.write")) }
            }
        }
        // A review sent before is changed in the full form, which keeps its other answers.
        if (course.quick) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                SingleChoiceSegmentedButtonRow {
                    quick.forEachIndexed { index, tag ->
                        val on = answer.tag == tag
                        SegmentedButton(
                            selected = on,
                            enabled = enabled,
                            onClick = { change(answer.copy(tag = if (on) null else tag)) },
                            shape = SegmentedButtonDefaults.itemShape(index, quick.size),
                            icon = {},
                            label = { ReviewThumb(tag, selected = on) },
                        )
                    }
                }
                OutlinedTextField(
                    answer.score, { if (scoreTyping(it)) change(answer.copy(score = it)) },
                    placeholder = { Text(t("courseReviews.score"), maxLines = 1) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    enabled = enabled,
                    shape = RoundedCornerShape(Theme.radiusControl),
                    modifier = Modifier.weight(1f),
                )
            }
            course.ownScore?.takeIf { answer.score.isEmpty() }?.let { own ->
                TextButton(enabled = enabled, onClick = { change(answer.copy(score = own.toString())) }, modifier = Modifier.align(Alignment.End)) {
                    Text(t("courseReviews.useOwnScore", "score" to own), style = MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}
