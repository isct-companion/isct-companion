package app.isctcompanion.features.reviews

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.FormRow
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewDraft
import app.isctcompanion.core.ReviewForm
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.FoldToggle
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import kotlinx.coroutines.launch

/** A score as typed: digits only, 0–100; null for anything else. */
internal fun parseScore(text: String): UByte? = text.toIntOrNull()?.takeIf { it in 0..100 }?.toUByte()

/** Whether [text] may stand in the score field: empty, or a score. */
internal fun scoreTyping(text: String): Boolean = text.isEmpty() || (text.all(Char::isDigit) && parseScore(text) != null)

/**
 * The review form for one subject: Core fills the draft (from the course or
 * an earlier review) and lists the rows; the person picks tags, a score and a
 * comment, and Submit sends the one draft.
 */
@Composable
fun ReviewFormScreen(subject: String?, courseId: String?) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var form by remember { mutableStateOf<ReviewForm?>(null) }
    var draft by remember { mutableStateOf<ReviewDraft?>(null) }
    var score by remember { mutableStateOf("") }
    var accepted by remember { mutableStateOf(false) }

    suspend fun load() {
        val answer = (calls.call(ReviewAction.Form(subject, courseId)) as? ReviewAnswer.Form)?.form ?: return
        form = answer
        draft = answer.draft
        score = answer.draft.score?.toString().orEmpty()
    }
    LaunchedEffect(Unit) { load() }

    val shown = form
    val current = draft
    ReviewPage(calls, shown?.title.orEmpty(), navigationIcon = { BackButton { navigator.back() } }) {
        if (shown == null || current == null) {
            if (calls.busy) Loading()
            else Box(Modifier.fillMaxSize(), Alignment.Center) {
                TextButton(onClick = { scope.launch { load() } }) { Text(t("common.retry")) }
            }
            return@ReviewPage
        }
        val sending = current.copy(score = parseScore(score), text = current.text?.ifBlank { null })
        val needsTerms = sending.text != null && !shown.termsAccepted
        // A review sent earlier comes back with its answers in the draft.
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()
                .padding(horizontal = Theme.gutter).padding(bottom = Theme.space11),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            DraftHeading(shown, current) { draft = it }
            DraftRows(shown.rows, shown.hidesExam, current) { draft = it }
            SectionLabel(t("courseReviews.score"))
            OutlinedTextField(
                score, { if (scoreTyping(it)) score = it },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                singleLine = true,
                shape = RoundedCornerShape(Theme.radiusControl),
                modifier = Modifier.fillMaxWidth(),
            )
            Note(t("courseReviews.scoreNote"))
            SectionLabel(t("courseReviews.text"))
            val text = current.text.orEmpty()
            OutlinedTextField(
                text,
                { typed -> draft = current.copy(text = typed.take(shown.textLimit.toInt())) },
                minLines = 4,
                shape = RoundedCornerShape(Theme.radiusControl),
                supportingText = { Text(t("courseReviews.textLimit", "count" to text.length, "limit" to shown.textLimit)) },
                modifier = Modifier.fillMaxWidth(),
            )
            Note(t("courseReviews.textNote"))
            Note(t("courseReviews.nothingRequired"))
            Note(t("courseReviews.aiNote"))
            if (needsTerms) Card {
                Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                    Text(t("courseReviews.terms"), color = Theme.colors.ink)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(accepted, { accepted = it })
                        Text(t("courseReviews.acceptTerms"), color = Theme.colors.ink)
                    }
                }
            }
            ActionButton(
                t("courseReviews.submit"),
                {
                    scope.launch {
                        val answer = calls.call(ReviewAction.Submit(listOf(sending), needsTerms && accepted))
                        if (answer != null) navigator.back()
                    }
                },
                enabled = !calls.busy && (!needsTerms || accepted),
            )
            if (shown.existing) ActionButton(
                t("courseReviews.delete"),
                {
                    model.notices.confirm(t("courseReviews.deleteConfirm"), t("common.delete"), destructive = true) {
                        scope.launch { if (calls.call(ReviewAction.Delete(shown.subject)) != null) navigator.back() }
                    }
                },
                level = ButtonLevel.Text, danger = true, enabled = !calls.busy,
            )
        }
    }
}

/** Who taught and when, as the draft names them; each can be taken back to
 * "not stated", and teachers come only from Core's choices. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun DraftHeading(form: ReviewForm, draft: ReviewDraft, change: (ReviewDraft) -> Unit) {
    SectionLabel(t("courseReviews.teachers"))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        FilterChip(draft.teachers == null, { change(draft.copy(teachers = null)) }, label = { Text(t("courseReviews.teachersNotStated")) })
        form.teacherChoices.forEach { name ->
            val named = draft.teachers.orEmpty()
            val on = name in named
            FilterChip(on, {
                val next = if (on) named - name else named + name
                change(draft.copy(teachers = next.ifEmpty { null }))
            }, label = { Text(name) })
        }
    }
    if (form.teachersNarrow) Note(t("courseReviews.teachersNarrow"))
    SectionLabel(t("courseReviews.year"))
    FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        FilterChip(draft.year == null, { change(draft.copy(year = null)) }, label = { Text(t("courseReviews.yearNotStated")) })
        form.draft.year?.let { year ->
            FilterChip(draft.year == year, { change(draft.copy(year = year)) }, label = { Text(year.toString()) })
        }
    }
}

/** The form's rows: the first ones open, the rest under "More tags"; the
 * exam rows go while the draft says there was no exam. */
@Composable
private fun DraftRows(rows: List<FormRow>, hidesExam: String, draft: ReviewDraft, change: (ReviewDraft) -> Unit) {
    var moreOpen by rememberSaveable { mutableStateOf(false) }
    val noExam = hidesExam in draft.tags
    val shown = rows.filter { !(it.exam && noExam) }
    shown.filter { !it.more }.forEach { DraftRow(it, draft, change) }
    val more = shown.filter { it.more }
    if (more.isNotEmpty()) {
        FoldToggle(moreOpen, t("courseReviews.more")) { moreOpen = !moreOpen }
        if (moreOpen) more.forEach { DraftRow(it, draft, change) }
    }
}

/** One question: one answer as a segmented choice (tapping it again clears
 * it), or any number as chips. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun DraftRow(row: FormRow, draft: ReviewDraft, change: (ReviewDraft) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(ReviewLabels.row(row.row), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        if (row.single) {
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                row.tags.forEachIndexed { index, tag ->
                    val on = tag in draft.tags
                    SegmentedButton(
                        selected = on,
                        onClick = { change(draft.copy(tags = if (on) draft.tags - tag else draft.tags - row.tags.toSet() + tag)) },
                        shape = SegmentedButtonDefaults.itemShape(index, row.tags.size),
                        label = { Text(ReviewLabels.tag(tag), maxLines = 2, style = MaterialTheme.typography.labelMedium) },
                    )
                }
            }
        } else {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                row.tags.forEach { tag ->
                    val on = tag in draft.tags
                    FilterChip(on, { change(draft.copy(tags = if (on) draft.tags - tag else draft.tags + tag)) }, label = { Text(ReviewLabels.tag(tag)) })
                }
            }
        }
    }
}
