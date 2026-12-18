package app.isctcompanion.features.reviews

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.GradeBands
import app.isctcompanion.core.IdentityStatus
import app.isctcompanion.core.ReportReason
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewSource
import app.isctcompanion.core.ReviewText
import app.isctcompanion.core.ReviewTexts
import app.isctcompanion.core.SourceBlock
import app.isctcompanion.core.SubjectReviews
import app.isctcompanion.core.TagCount
import app.isctcompanion.core.TeacherBlock
import app.isctcompanion.core.TeacherGroup
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.FoldToggle
import app.isctcompanion.design.Localizer
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.pastexams.Loading
import kotlinx.coroutines.launch

/**
 * One subject's reviews, from a course ([courseId]) or from the list
 * ([subject]). Core groups and counts everything shown; counts stand side by
 * side and nothing is concluded for the reader.
 */
@Composable
fun ReviewSubjectScreen(subject: String?, courseId: String?) {
    val navigator = LocalNavigator.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var teacher by rememberSaveable { mutableStateOf<String?>(null) }
    var page by remember { mutableStateOf<SubjectReviews?>(null) }
    var identity by remember { mutableStateOf<IdentityStatus?>(null) }
    var texts by remember { mutableStateOf<ReviewTexts?>(null) }
    var othersOpen by rememberSaveable { mutableStateOf(false) }
    var tagYears by remember { mutableStateOf<TagCount?>(null) }
    var reporting by remember { mutableStateOf<String?>(null) }
    val ready = identity is IdentityStatus.Ready

    suspend fun load() {
        (calls.call(ReviewAction.Subject(subject, courseId, teacher)) as? ReviewAnswer.Subject)?.page?.let { page = it }
    }

    suspend fun readTexts(id: String) {
        (calls.call(ReviewAction.Texts(id)) as? ReviewAnswer.Texts)?.texts?.let { texts = it }
    }

    LaunchedEffect(teacher) { load() }
    // Back from Settings → Anonymous identity, the identity may be ready.
    LifecycleResumeEffect(Unit) {
        val refresh = scope.launch { identity = calls.identityStatus() }
        onPauseOrDispose { refresh.cancel() }
    }
    // Texts already read today cost nothing more, so they show at once.
    val shown = page
    LaunchedEffect(shown?.subject, shown?.textsRead, ready) {
        if (shown != null && shown.textsRead && ready && shown.texts > 0u && texts == null) readTexts(shown.subject)
    }

    ReviewPage(calls, shown?.title.orEmpty(), navigationIcon = { BackButton { navigator.back() } }) {
        when {
            shown != null -> LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(Theme.gutter),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                item(key = "head") { Head(shown) }
                // Opened from the list, there is no class: any teacher filters.
                if (courseId == null && shown.teachers.isNotEmpty()) item(key = "teachers") {
                    TeacherFilter(shown.teachers, teacher) { teacher = it }
                }
                item(key = "write") {
                    if (identity != null && !ready) NeedIdentity()
                    else if (ready) ActionButton(
                        t("courseReviews.write"),
                        { navigator.openReviewForm(subject = shown.subject, courseId = courseId) },
                        level = ButtonLevel.Secondary,
                    )
                }
                val blocks = shown.blocks.filter { it.group != TeacherGroup.OTHER_TEACHERS }
                val others = shown.blocks.filter { it.group == TeacherGroup.OTHER_TEACHERS }
                if (shown.blocks.isEmpty()) {
                    item(key = "none") { Text(t("courseReviews.none"), color = Theme.colors.muted) }
                } else if (shown.blocks.any { block -> block.sources.map { it.source }.distinct().size > 1 }) {
                    item(key = "apart") { Note(t("courseReviews.sourcesApart")) }
                }
                blocks.forEachIndexed { index, block ->
                    item(key = "block:$index") { TeacherSection(block) { tagYears = it } }
                }
                if (others.isNotEmpty()) {
                    item(key = "others") {
                        FoldToggle(othersOpen, ReviewLabels.group(TeacherGroup.OTHER_TEACHERS)) { othersOpen = !othersOpen }
                    }
                    if (othersOpen) others.forEachIndexed { index, block ->
                        item(key = "other:$index") { TeacherSection(block) { tagYears = it } }
                    }
                }
                shown.grades?.takeIf { it.total > 0u }?.let { grades -> item(key = "grades") { Grades(grades) } }
                if (shown.texts > 0u) item(key = "texts") {
                    Texts(
                        shown, texts, ready, calls.busy,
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

    tagYears?.let { tag ->
        AlertDialog(
            onDismissRequest = { tagYears = null },
            title = { Text(ReviewLabels.tag(tag.tag)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                    Text(t("courseReviews.tagYears"), color = Theme.colors.muted, style = MaterialTheme.typography.bodySmall)
                    tag.years.forEach { year ->
                        Row(Modifier.fillMaxWidth()) {
                            Text(year.year?.toString() ?: t("courseReviews.noYear"), Modifier.weight(1f))
                            Text(year.count.toString(), style = MaterialTheme.typography.bodyMedium.tabular())
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { tagYears = null }) { Text(t("common.close")) } },
        )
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

/** "All teachers" and each teacher anyone named; a choice reads the page again. */
@Composable
private fun TeacherFilter(teachers: List<String>, chosen: String?, choose: (String?) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        FilterChip(chosen == null, { choose(null) }, label = { Text(ReviewLabels.group(TeacherGroup.ALL)) })
        teachers.forEach { name ->
            FilterChip(chosen == name, { choose(if (chosen == name) null else name) }, label = { Text(name) })
        }
    }
}

/** One group of teachers and its sources, in Core's order. */
@Composable
private fun TeacherSection(block: TeacherBlock, showYears: (TagCount) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        SectionLabel(
            listOfNotNull(ReviewLabels.group(block.group), block.teachers.joinToString(" / ").ifBlank { null }).joinToString(" · "),
        )
        Card {
            block.sources.forEachIndexed { index, source ->
                if (index > 0) HorizontalDivider(color = Theme.colors.line)
                Source(source, showYears)
            }
        }
    }
}

/** A source's people and years, then each row's tags with their counts. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Source(source: SourceBlock, showYears: (TagCount) -> Unit) {
    Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        Column(verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(ReviewLabels.source(source.source), color = Theme.colors.ink, fontWeight = FontWeight.SemiBold)
            // Earlier years count their largest tag, so at least that many.
            val people = if (source.source == ReviewSource.APP) t("courseReviews.people", "count" to source.people)
            else t("courseReviews.atLeastPeople", "count" to source.people)
            Note(listOfNotNull(people, ReviewLabels.years(source.firstYear, source.lastYear)).joinToString(" · "))
            if (source.source == ReviewSource.PAST_EARLY) Note(t("courseReviews.source.pastEarlyNote"))
        }
        source.rows.forEach { row ->
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                Text(ReviewLabels.row(row.row), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space2), verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                    row.tags.forEach { tag ->
                        Tag(
                            "${ReviewLabels.tag(tag.tag)} ${tag.count}",
                            color = Theme.colors.ink, soft = Theme.colors.surface2,
                            modifier = Modifier.clickable(onClickLabel = t("courseReviews.tagYears")) { showYears(tag) },
                        )
                    }
                }
            }
        }
        if (source.viewsHeldBack) Note(t("courseReviews.viewsHeldBack"))
    }
}

/** Seven equal bars, each with its count; given voluntarily. */
@Composable
private fun Grades(grades: GradeBands) {
    val most = grades.counts.maxOrNull()?.takeIf { it > 0u } ?: 1u
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        SectionLabel(t("courseReviews.grades"))
        Card {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
                horizontalArrangement = Arrangement.spacedBy(Theme.space2),
                verticalAlignment = Alignment.Bottom,
            ) {
                grades.labels.forEachIndexed { index, band ->
                    val count = grades.counts.getOrNull(index) ?: 0u
                    Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(count.toString(), style = MaterialTheme.typography.labelSmall.tabular(), color = Theme.colors.ink)
                        // The bars' area is geometry: a fixed height the counts divide.
                        Box(
                            Modifier.fillMaxWidth()
                                .height(BAR_AREA * (count.toFloat() / most.toFloat()))
                                .background(Theme.colors.accent, RoundedCornerShape(topStart = Theme.radiusChip, topEnd = Theme.radiusChip)),
                        )
                        Text(band, style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted, maxLines = 1)
                    }
                }
            }
        }
        Note(t("courseReviews.gradesVoluntary"))
        if (grades.few) Note(t("courseReviews.gradesFew", "count" to grades.total))
    }
}

private val BAR_AREA = 96.dp

/** "Comments · N": shown on request, as anonymous texts, each reportable
 * and hideable on this device. */
@Composable
private fun Texts(
    page: SubjectReviews,
    texts: ReviewTexts?,
    ready: Boolean,
    busy: Boolean,
    show: () -> Unit,
    report: (String) -> Unit,
    hide: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(t("courseReviews.texts", "count" to page.texts), color = Theme.colors.ink, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            if (texts == null && ready) TextButton(enabled = !busy, onClick = show) { Text(t("courseReviews.showTexts")) }
        }
        if (texts == null && ready && !page.textsRead) Note(t("courseReviews.textsCount", "limit" to page.readLimit))
        texts?.readsLeft?.let { Note(t("courseReviews.readsLeft", "count" to it)) }
        texts?.texts?.forEach { text -> TextCard(text, report, hide) }
    }
}

@Composable
private fun TextCard(text: ReviewText, report: (String) -> Unit, hide: (String) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val language = Localizer.language
    // Labelled so: a machine translation into the UI language, when Core has one.
    val translation = text.translations[language]?.takeIf { text.lang != language }
    var original by remember(text.id) { mutableStateOf(false) }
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
            Text(if (translation != null && !original) translation else text.body, color = Theme.colors.ink)
            if (translation != null) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (!original) Note(t("courseReviews.machineTranslation"))
                    TextButton(onClick = { original = !original }) {
                        Text(t(if (original) "courseReviews.machineTranslation" else "courseReviews.showOriginal"))
                    }
                }
            }
        }
    }
}
