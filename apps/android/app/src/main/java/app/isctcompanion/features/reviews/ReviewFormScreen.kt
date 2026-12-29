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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewDraft
import app.isctcompanion.core.ReviewForm
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** The open form for as long as its page is on the stack: another tab takes the
 * page down, and coming back builds it again. */
internal class ReviewFormHolder(private val model: AppModel) : ViewModel() {
    val calls = ReviewCalls(model)
    var state by mutableStateOf<ReviewFormState?>(null)
    var accepted by mutableStateOf(false)

    /** The page was left with an earlier review open: it shows again once the
     * device check passed, with what was changed in it. */
    var locked by mutableStateOf(false)

    fun open(form: ReviewForm) {
        state = ReviewFormState(form, calls, viewModelScope)
    }

    private var sending: Job? = null
    val busy: Boolean get() = sending?.isActive == true

    /** The review was sent or deleted: the page leaves. */
    var done by mutableStateOf(false)
        private set

    /** Sends or deletes the review. It runs on while the page is away or built
     * again, which then finds [done]. */
    fun finish(action: ReviewAction, notice: String? = null) {
        sending = viewModelScope.launch {
            if (calls.call(action) == null) return@launch
            if (notice != null) model.notices.show(notice)
            done = true
        }
    }
}

/**
 * The review form for one subject: Core fills the draft (from the course or
 * an earlier review), asks its questions one at a time and says when the draft
 * can be sent ([ReviewFormState]). The comment can be written from the start.
 */
@Composable
fun ReviewFormScreen(subject: String?, courseId: String?) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val holder = viewModel { ReviewFormHolder(model) }
    val calls = holder.calls

    suspend fun load() {
        (calls.call(ReviewAction.Form(subject, courseId)) as? ReviewAnswer.Form)?.form
            ?.let(holder::open)
    }

    // My reviews always asks for the check; the form does not, once the review
    // is gone.
    suspend fun unlock() {
        val mine = (calls.call(ReviewAction.Mine) as? ReviewAnswer.Mine)?.mine ?: return
        if (mine.needsIdentity) navigator.back() else holder.locked = false
    }
    // Leaving the page ends a reading: its answer would show unchecked later.
    var reading by remember { mutableStateOf<Job?>(null) }
    fun read() {
        if (holder.busy || holder.done) return
        reading?.cancel()
        reading = scope.launch { if (holder.state == null) load() else if (holder.locked) unlock() }
    }
    LifecycleResumeEffect(Unit) {
        read()
        onPauseOrDispose {
            reading?.cancel()
            holder.locked = holder.state?.form?.existing == true
        }
    }

    LaunchedEffect(holder.done) { if (holder.done) navigator.back() }

    val open = holder.state
    val locked = holder.locked
    ReviewPage(calls, open?.form?.title?.takeUnless { locked }.orEmpty(), navigationIcon = { BackButton { navigator.back() } }) {
        // Also while the draft is sent: what is typed then would go unsent.
        if (calls.busy) {
            Loading()
            return@ReviewPage
        }
        if (open == null) {
            Box(Modifier.fillMaxSize(), Alignment.Center) {
                TextButton(onClick = ::read) { Text(t("common.retry")) }
            }
            return@ReviewPage
        }
        if (locked) {
            Column(Modifier.fillMaxSize().padding(Theme.gutter), Arrangement.Center, Alignment.CenterHorizontally) {
                Text(t("courseReviews.mineLocked"), color = Theme.colors.muted)
                TextButton(onClick = ::read) { Text(t("common.retry")) }
            }
            return@ReviewPage
        }
        val form = open.form
        val draft = open.draft
        val needsTerms = !draft.text.isNullOrBlank() && !form.termsAccepted
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding()
                .padding(horizontal = Theme.gutter).padding(bottom = Theme.space11),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            DraftHeading(form, draft) { open.change(it) }
            ReviewQuestions(open)
            SectionLabel(t("courseReviews.text"))
            OutlinedTextField(
                draft.text.orEmpty(),
                { typed -> open.change(draft.copy(text = typed.ifEmpty { null }), typing = true) },
                minLines = 4,
                isError = open.check.textUsed > open.check.textLimit,
                shape = RoundedCornerShape(Theme.radiusControl),
                supportingText = {
                    Text(t("courseReviews.textLimit", "count" to open.check.textUsed, "limit" to open.check.textLimit))
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Note(t("courseReviews.textNote"))
            Note(t("courseReviews.aiNote"))
            if (needsTerms) Card {
                Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                    Text(t("courseReviews.terms"), color = Theme.colors.ink)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(holder.accepted, { holder.accepted = it })
                        Text(t("courseReviews.acceptTerms"), color = Theme.colors.ink)
                    }
                }
            }
            ActionButton(
                t("courseReviews.submit"),
                {
                    holder.finish(
                        ReviewAction.Submit(listOf(open.draft), needsTerms && holder.accepted),
                        notice = t("courseReviews.submitted"),
                    )
                },
                enabled = !calls.busy && open.check.sendable && (!needsTerms || holder.accepted),
            )
            if (form.existing) ActionButton(
                t("courseReviews.delete"),
                {
                    model.notices.confirm(t("courseReviews.deleteConfirm"), t("common.delete"), destructive = true) {
                        holder.finish(ReviewAction.Delete(form.subject))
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
        form.check.draft.year?.let { year ->
            FilterChip(draft.year == year, { change(draft.copy(year = year)) }, label = { Text(year.toString()) })
        }
    }
}
