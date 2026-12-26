package app.isctcompanion.features.reviews

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.text.font.FontWeight
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ReportReason
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewText
import app.isctcompanion.core.ReviewTexts
import app.isctcompanion.core.SubjectReviews
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.FoldToggle
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import kotlinx.coroutines.launch

/**
 * One subject's reviews, from a course ([courseId]) or from the list
 * ([subject]): what was said of each teacher, then the comments. Core groups
 * and counts everything shown.
 */
@Composable
fun ReviewSubjectScreen(subject: String?, courseId: String?) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var page by remember { mutableStateOf<SubjectReviews?>(null) }
    var texts by remember { mutableStateOf<ReviewTexts?>(null) }
    var othersOpen by rememberSaveable { mutableStateOf(false) }
    var reporting by remember { mutableStateOf<String?>(null) }

    suspend fun load() {
        (calls.call(ReviewAction.Subject(subject, courseId)) as? ReviewAnswer.Subject)?.page?.let { page = it }
    }

    suspend fun readTexts(id: String) {
        (calls.call(ReviewAction.Texts(id)) as? ReviewAnswer.Texts)?.texts?.let { texts = it }
    }

    // Back from the form or from Settings → Anonymous identity, the page reads again.
    LifecycleResumeEffect(Unit) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }
    // Texts already read today cost nothing more, so they show at once.
    val shown = page
    LaunchedEffect(shown?.subject, shown?.textsRead) {
        if (shown != null && shown.textsRead && shown.texts > 0u && texts == null) readTexts(shown.subject)
    }

    ReviewPage(calls, shown?.title.orEmpty(), navigationIcon = { BackButton { navigator.back() } }) {
        when {
            shown != null -> LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(Theme.gutter),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                item(key = "head") { Head(shown) }
                item(key = "write") {
                    if (shown.needsIdentity) NeedIdentity()
                    else ActionButton(
                        t("courseReviews.write"),
                        { navigator.openReviewForm(subject = shown.subject, courseId = courseId) },
                        level = ButtonLevel.Secondary,
                    )
                }
                if (shown.blocks.isEmpty() && !shown.needsIdentity) {
                    item(key = "none") { Text(t("courseReviews.none"), color = Theme.colors.muted) }
                }
                // Without a class, as from the list, no teacher comes first and all are open.
                val hasClass = shown.blocks.any { it.thisClass }
                val (own, others) = shown.blocks.partition { it.thisClass || !hasClass }
                val open = if (othersOpen) own + others else own
                if (open.any(::countsPast)) item(key = "legend") { Note(t("courseReviews.pastLegend")) }
                val compared = recentGrades(open)
                if (compared.size > 1) item(key = "compare") { GradesCompare(compared) }
                itemsIndexed(own, key = { index, _ -> "block:$index" }) { _, block -> TeacherSection(block) }
                if (others.isNotEmpty()) {
                    item(key = "others") {
                        FoldToggle(othersOpen, t("courseReviews.otherTeachers")) { othersOpen = !othersOpen }
                    }
                    if (othersOpen) itemsIndexed(others, key = { index, _ -> "other:$index" }) { _, block -> TeacherSection(block) }
                }
                if (shown.texts > 0u) item(key = "texts") {
                    Texts(
                        shown, texts, calls.busy,
                        show = { scope.launch { readTexts(shown.subject) } },
                        report = { reporting = it },
                        hide = { id ->
                            scope.launch {
                                if (calls.call(ReviewAction.Hide(id)) != null) readTexts(shown.subject)
                            }
                        },
                    )
                }
            }
            calls.busy -> Loading()
            else -> Box(Modifier.fillMaxSize(), Alignment.Center) {
                TextButton(onClick = { scope.launch { load() } }) { Text(t("common.retry")) }
            }
        }
    }

    reporting?.let { id ->
        AlertDialog(
            onDismissRequest = { reporting = null },
            title = { Text(t("courseReviews.report")) },
            text = {
                Column {
                    ReportReason.entries.forEach { reason ->
                        Text(
                            ReviewLabels.reason(reason),
                            color = Theme.colors.ink,
                            modifier = Modifier.fillMaxWidth().clickable {
                                reporting = null
                                scope.launch {
                                    if (calls.call(ReviewAction.Report(id, reason)) != null) model.notices.show(t("courseReviews.reported"))
                                }
                            }.padding(vertical = Theme.space5),
                        )
                    }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { reporting = null }) { Text(t("common.cancel")) } },
        )
    }
}

@Composable
private fun Head(page: SubjectReviews) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
        if (page.codes.isNotEmpty()) Text(page.codes.joinToString(" / "), color = Theme.colors.muted)
        page.fileDay?.let {
            Text(t("courseReviews.fileDay", "day" to it), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
    }
}

/** "Comments · N": shown on request, as anonymous texts, each reportable
 * and hideable on this device. */
@Composable
private fun Texts(
    page: SubjectReviews,
    texts: ReviewTexts?,
    busy: Boolean,
    show: () -> Unit,
    report: (String) -> Unit,
    hide: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(t("courseReviews.texts", "count" to page.texts), color = Theme.colors.ink, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            if (texts == null) TextButton(enabled = !busy, onClick = show) { Text(t("courseReviews.showTexts")) }
        }
        if (texts == null && !page.textsRead) Note(t("courseReviews.textsCount", "limit" to page.readLimit))
        texts?.readsLeft?.let { Note(t("courseReviews.readsLeft", "count" to it)) }
        texts?.texts?.forEach { text -> TextCard(text, report, hide) }
    }
}

@Composable
private fun TextCard(text: ReviewText, report: (String) -> Unit, hide: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Card {
        Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(t("courseReviews.anonymous"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, modifier = Modifier.weight(1f))
                Box {
                    IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, t("examShare.more"), tint = Theme.colors.muted) }
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem({ Text(t("courseReviews.report"), color = Theme.colors.danger) }, onClick = {
                            menu = false
                            report(text.id)
                        })
                        DropdownMenuItem({ Text(t("courseReviews.hide")) }, onClick = {
                            menu = false
                            hide(text.id)
                        })
                    }
                }
            }
            Text(text.body, color = Theme.colors.ink)
        }
    }
}
