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
import app.isctcompanion.core.PeriodText
import app.isctcompanion.core.ReportReason
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewPeriod
import app.isctcompanion.core.ReviewText
import app.isctcompanion.core.ReviewTexts
import app.isctcompanion.core.SubjectReviews
import app.isctcompanion.core.TeacherBlock
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.Loading
import app.isctcompanion.features.settings.PickerRow
import kotlinx.coroutines.launch

/**
 * One subject's reviews, from a course ([courseId]) or from the list
 * ([subject]): a teacher and years to pick, what was said of them, and their
 * comments. Core groups and counts everything shown.
 */
@Composable
fun ReviewSubjectScreen(subject: String?, courseId: String?) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var page by remember { mutableStateOf<SubjectReviews?>(null) }
    var texts by remember { mutableStateOf<ReviewTexts?>(null) }
    var teacher by rememberSaveable { mutableStateOf("") }
    var years by rememberSaveable { mutableStateOf("") }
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
                val block = shown.blocks.firstOrNull { ReviewLabels.teachers(it.teachers) == teacher } ?: shown.blocks.firstOrNull()
                val period = block?.run { periods.firstOrNull { ReviewLabels.period(it) == years } ?: periods.first() }
                if (block != null && period != null) {
                    item(key = "pick") {
                        Pick(
                            shown.blocks, block, period,
                            pickTeacher = {
                                teacher = it
                                years = ""
                            },
                            pickYears = { years = it },
                        )
                    }
                    item(key = "period") { PeriodCard(period) }
                    item(key = "texts") {
                        Texts(
                            period.texts, texts, calls.busy,
                            show = { scope.launch { readTexts(shown.subject) } },
                            report = { reporting = it },
                            hide = { id ->
                                scope.launch {
                                    if (calls.call(ReviewAction.Hide(id)) != null) {
                                        texts = texts?.let { all -> all.copy(texts = all.texts.filter { it.id != id }) }
                                    }
                                }
                            },
                        )
                    }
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

/** Whose reviews and of which years: a menu for each where there is a choice. */
@Composable
private fun Pick(
    blocks: List<TeacherBlock>,
    block: TeacherBlock,
    period: ReviewPeriod,
    pickTeacher: (String) -> Unit,
    pickYears: (String) -> Unit,
) {
    val teacher = ReviewLabels.teachers(block.teachers)
    val years = ReviewLabels.period(period)
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        if (blocks.size == 1) Text(teacher, color = Theme.colors.ink, fontWeight = FontWeight.SemiBold)
        if (blocks.size > 1 || block.periods.size > 1) Card {
            if (blocks.size > 1) {
                PickerRow(
                    t("courseReviews.teachers"), teacher,
                    blocks.map { ReviewLabels.teachers(it.teachers).let { name -> name to "$name · ${it.periods.first().people}" } },
                    pickTeacher,
                )
            }
            if (blocks.size > 1 && block.periods.size > 1) RowDivider(inset = Theme.rowX)
            if (block.periods.size > 1) {
                PickerRow(
                    t("courseReviews.year"), years,
                    block.periods.map { ReviewLabels.period(it).let { name -> name to "$name · ${it.people}" } },
                    pickYears,
                )
            }
        }
        if (block.periods.size == 1) Note("$years · ${t("courseReviews.people", "count" to period.people)}")
        if (period.few) FewTag()
    }
}

/** The comments of the teacher and years shown. Reading a subject's comments
 * takes one of the day's reads, so they wait for Show. */
@Composable
private fun Texts(
    shown: List<PeriodText>,
    texts: ReviewTexts?,
    busy: Boolean,
    show: () -> Unit,
    report: (String) -> Unit,
    hide: (String) -> Unit,
) {
    val read = shown.mapNotNull { entry -> texts?.texts?.firstOrNull { it.id == entry.id }?.let { it to entry.year } }
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "${t("courseReviews.texts")} ${if (texts == null) shown.size else read.size}",
                color = Theme.colors.ink, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f),
            )
            if (texts == null && shown.isNotEmpty()) TextButton(enabled = !busy, onClick = show) { Text(t("courseReviews.showTexts")) }
        }
        texts?.readsLeft?.let { Note(t("courseReviews.readsLeft", "count" to it)) }
        read.forEach { (text, year) -> TextCard(text, year, report, hide) }
    }
}

@Composable
private fun TextCard(text: ReviewText, year: UShort?, report: (String) -> Unit, hide: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Card {
        Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            Text(text.body, color = Theme.colors.ink)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(year?.toString().orEmpty(), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, modifier = Modifier.weight(1f))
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
        }
    }
}
