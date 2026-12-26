package app.isctcompanion.features.reviews

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.isctcompanion.core.FormQuestion
import app.isctcompanion.core.ReviewDraft
import app.isctcompanion.core.ReviewForm
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** The open form: the draft as the person left it, Core's latest answer to
 * it, and which question is open. */
@Stable
internal class ReviewFormState(
    val form: ReviewForm,
    private val calls: ReviewCalls,
    private val scope: CoroutineScope,
) {
    var draft by mutableStateOf(form.check.draft)
        private set
    var check by mutableStateOf(form.check)
        private set

    /** Rows answered or skipped, which show as one line. An earlier review
     * comes back with its answers. */
    private var settled by mutableStateOf(
        form.check.questions.filter { answered(it) }.map { it.row }.toSet(),
    )
    private var reopened by mutableStateOf<String?>(null)
    private var checking: Job? = null

    /** The one open question; none once all are settled. */
    val current: FormQuestion?
        get() = check.questions.firstOrNull { it.row == reopened }
            ?: check.questions.firstOrNull { it.row !in settled }

    /** The settled questions and the open one, in Core's order. */
    val shown: List<FormQuestion>
        get() {
            val open = current?.row
            return check.questions.filter { it.row in settled || it.row == open }
        }

    /** Shows [next] at once and has Core check it, typing after a pause. An
     * answer to a draft that changed again is dropped with its job. */
    fun change(next: ReviewDraft, typing: Boolean = false) {
        draft = next
        checking?.cancel()
        checking = scope.launch {
            if (typing) delay(TYPING_PAUSE)
            val answer = calls.check(next) ?: return@launch
            check = answer
            draft = answer.draft
            // A question no longer asked starts anew if it is asked again.
            settled = settled intersect answer.questions.map { it.row }.toSet()
        }
    }

    /** Picks or takes back a tag; the one answer of a question leads on. */
    fun toggle(question: FormQuestion, tag: String) {
        val on = tag in draft.tags
        change(
            draft.copy(
                tags = when {
                    on -> draft.tags - tag
                    question.single -> draft.tags - question.tags.toSet() + tag
                    else -> draft.tags + tag
                },
            ),
        )
        if (question.single && !on) settle(question)
    }

    fun settle(question: FormQuestion) {
        settled = settled + question.row
        reopened = null
    }

    /** Leaves the question without an answer. */
    fun skip(question: FormQuestion) {
        if (answered(question)) {
            change(
                if (question.score) draft.copy(score = null)
                else draft.copy(tags = draft.tags - question.tags.toSet()),
            )
        }
        settle(question)
    }

    fun reopen(question: FormQuestion) {
        reopened = question.row
    }

    fun answered(question: FormQuestion): Boolean =
        if (question.score) draft.score != null else question.tags.any { it in draft.tags }

    private companion object {
        const val TYPING_PAUSE = 300L
    }
}
