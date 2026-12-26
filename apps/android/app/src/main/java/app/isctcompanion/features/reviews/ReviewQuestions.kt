package app.isctcompanion.features.reviews

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import app.isctcompanion.core.FormQuestion
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** Core's questions one at a time: those answered or skipped as one line
 * each, which a tap reopens, then the open one. */
@Composable
internal fun ReviewQuestions(state: ReviewFormState) {
    val current = state.current
    Card {
        state.shown.forEachIndexed { index, question ->
            if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
            if (question.row == current?.row) OpenQuestion(state, question)
            else SettledQuestion(state, question)
        }
    }
    if (current == null) Note(t("courseReviews.questionsDone"))
}

@Composable
private fun SettledQuestion(state: ReviewFormState, question: FormQuestion) {
    val answer = when {
        !state.answered(question) -> ""
        question.score -> state.draft.score.toString()
        else -> question.tags.filter { it in state.draft.tags }.joinToString(" · ") { ReviewLabels.tag(it) }
    }
    Row(
        Modifier.fillMaxWidth()
            .clickable(onClickLabel = t("common.edit")) { state.reopen(question) }
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        horizontalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        Text(ReviewLabels.row(question.row), color = Theme.colors.muted)
        Text(answer, color = Theme.colors.ink, modifier = Modifier.weight(1f))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun OpenQuestion(state: ReviewFormState, question: FormQuestion) {
    Column(
        Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalArrangement = Arrangement.spacedBy(Theme.space3),
    ) {
        Text(ReviewLabels.row(question.row), color = Theme.colors.ink, fontWeight = FontWeight.SemiBold)
        if (question.score) ScoreAnswer(state)
        else FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
            question.tags.forEach { tag ->
                FilterChip(tag in state.draft.tags, { state.toggle(question, tag) }, label = { Text(ReviewLabels.tag(tag)) })
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4), verticalAlignment = Alignment.CenterVertically) {
            // A single answer leads on by itself; reopened, Next keeps it.
            if (!question.single || state.answered(question)) {
                ActionButton(t("courseReviews.next"), { state.settle(question) }, level = ButtonLevel.Secondary)
            }
            ActionButton(t("courseReviews.skip"), { state.skip(question) }, level = ButtonLevel.Text)
        }
    }
}

/** The author's own mark. The one in the school's records is offered, never
 * filled in unasked. */
@Composable
private fun ScoreAnswer(state: ReviewFormState) {
    val score = state.draft.score
    OutlinedTextField(
        score?.toString().orEmpty(),
        { if (scoreTyping(it)) state.change(state.draft.copy(score = parseScore(it))) },
        label = { Text(t("courseReviews.score")) },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        singleLine = true,
        shape = RoundedCornerShape(Theme.radiusControl),
        modifier = Modifier.fillMaxWidth(),
    )
    state.form.ownScore?.takeIf { score == null }?.let { own ->
        Text(t("courseReviews.ownScore", "score" to own), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
        ActionButton(
            t("courseReviews.useOwnScore", "score" to own),
            { state.change(state.draft.copy(score = own)) },
            level = ButtonLevel.Secondary,
        )
    }
    Note(t("courseReviews.scoreNote"))
}
