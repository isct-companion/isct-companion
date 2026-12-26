package app.isctcompanion.features.reviews

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Clear
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.BrowseFilter
import app.isctcompanion.core.BrowsePage
import app.isctcompanion.core.BrowseRow
import app.isctcompanion.core.BrowseSort
import app.isctcompanion.core.BrowseTag
import app.isctcompanion.core.FinderDepartment
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.ExamRow
import app.isctcompanion.features.pastexams.PastExamsScreen
import app.isctcompanion.features.pastexams.wire
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private enum class CourseInfoPart(val key: String) {
    Reviews("courseInfo.reviews"),
    PastExams("courseInfo.pastExams"),
}

/** The Course Info tab: course reviews, or the past-exams pages as they are,
 * behind one switch at the top. */
@Composable
fun CourseInfoScreen() {
    var part by rememberSaveable { mutableStateOf(CourseInfoPart.Reviews) }
    val switch: @Composable () -> Unit = { CourseInfoSwitch(part) { part = it } }
    when (part) {
        CourseInfoPart.Reviews -> ReviewsScreen(switch)
        CourseInfoPart.PastExams -> PastExamsScreen(switch = switch)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CourseInfoSwitch(part: CourseInfoPart, choose: (CourseInfoPart) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
        CourseInfoPart.entries.forEachIndexed { index, choice ->
            SegmentedButton(
                selected = part == choice,
                onClick = { choose(choice) },
                shape = SegmentedButtonDefaults.itemShape(index, CourseInfoPart.entries.size),
                label = { Text(t(choice.key), maxLines = 1) },
            )
        }
    }
}

/** One page of the list; Core decides which subjects match and in what order. */
private const val PAGE_SIZE = 30u

/** Every subject with what most reviewers agree on; each opens its page. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ReviewsScreen(switch: @Composable () -> Unit) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    val calls = rememberReviewCalls()
    var query by rememberSaveable { mutableStateOf("") }
    var filter by remember { mutableStateOf(BrowseFilter("", null, false, null, false, emptyList())) }
    var sort by rememberSaveable { mutableStateOf(BrowseSort.REVIEWS) }
    var page by remember { mutableStateOf<BrowsePage?>(null) }
    var departments by remember { mutableStateOf<List<FinderDepartment>>(emptyList()) }
    var pulls by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) { departments = model.departments() }

    suspend fun load(offset: UInt) {
        val action = ReviewAction.Browse(filter.copy(query = query.trim()), sort, offset, PAGE_SIZE)
        val next = (calls.call(action) as? ReviewAnswer.Browse)?.page ?: return
        val shown = page
        page = if (offset == 0u || shown == null) next else next.copy(rows = shown.rows + next.rows)
    }
    LaunchedEffect(query, filter, sort, pulls) {
        // Typing waits for a pause; a filter or sort reads at once.
        if (query.isNotEmpty()) delay(300)
        load(0u)
    }

    ReviewPage(calls, t("courseInfo.title"), onRefresh = { pulls++ }) {
        Column(Modifier.fillMaxSize()) {
            switch()
            LazyColumn(
                Modifier.weight(1f),
                contentPadding = PaddingValues(Theme.gutter),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                item(key = "entries") {
                    Card {
                        ExamRow(t("courseReviews.reviewTaken"), null, onClick = { navigator.openReviewTaken() })
                        HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
                        ExamRow(t("courseReviews.mine"), null, onClick = { navigator.openMyReviews() })
                    }
                }
                item(key = "search") {
                    OutlinedTextField(
                        query, { query = it },
                        placeholder = { Text(t("courseReviews.search")) },
                        leadingIcon = { Icon(Icons.Rounded.Search, null) },
                        trailingIcon = {
                            if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Clear, t("common.clear")) }
                        },
                        singleLine = true,
                        shape = RoundedCornerShape(Theme.radiusControl),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                item(key = "filters") { Filters(filter, departments) { filter = it } }
                item(key = "sort") {
                    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                        BrowseSort.entries.forEachIndexed { index, choice ->
                            SegmentedButton(
                                selected = sort == choice,
                                onClick = { sort = choice },
                                shape = SegmentedButtonDefaults.itemShape(index, BrowseSort.entries.size),
                                label = { Text(t("courseReviews.sort.${choice.wire}"), maxLines = 1) },
                            )
                        }
                    }
                }
                val shown = page
                if (shown == null) {
                    if (calls.busy) item { Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() } }
                } else {
                    if (shown.needsIdentity) item(key = "identity") { NeedIdentity() }
                    if (shown.reviewedOnly) item(key = "reviewed-only") {
                        Text(t("courseReviews.reviewedOnly"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                    }
                    if (shown.rows.isEmpty()) {
                        item(key = "empty") { Text(t("examShare.noSubjects"), color = Theme.colors.muted) }
                    } else {
                        item(key = "rows") {
                            Card {
                                shown.rows.forEachIndexed { index, row ->
                                    if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
                                    SubjectRow(row) { navigator.openReviewSubject(subject = row.subject) }
                                }
                            }
                        }
                    }
                    if (shown.rows.size.toUInt() < shown.total) item(key = "more") {
                        TextButton(enabled = !calls.busy, onClick = { scope.launch { load(shown.rows.size.toUInt()) } }) {
                            Text(t("courses.loadMoreCourses"))
                        }
                    }
                }
            }
        }
    }
}

/** Department, this year, quarter, with reviews, and the five tags. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Filters(filter: BrowseFilter, departments: List<FinderDepartment>, change: (BrowseFilter) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        var pickingDepartment by remember { mutableStateOf(false) }
        Box {
            val chosen = departments.firstOrNull { it.id == filter.department }
            FilterChip(
                selected = chosen != null,
                onClick = { pickingDepartment = true },
                label = { Text(chosen?.let(::departmentName) ?: t("courseReviews.filter.department"), maxLines = 1) },
            )
            DropdownMenu(pickingDepartment, { pickingDepartment = false }) {
                DropdownMenuItem({ Text(t("courseReviews.filter.department")) }, onClick = {
                    pickingDepartment = false
                    change(filter.copy(department = null))
                })
                departments.forEach { department ->
                    DropdownMenuItem({ Text(departmentName(department)) }, onClick = {
                        pickingDepartment = false
                        change(filter.copy(department = department.id))
                    })
                }
            }
        }
        FilterChip(
            selected = filter.offeredThisYear,
            onClick = { change(filter.copy(offeredThisYear = !filter.offeredThisYear)) },
            label = { Text(t("courseReviews.filter.offeredThisYear")) },
        )
        var pickingQuarter by remember { mutableStateOf(false) }
        Box {
            FilterChip(
                selected = filter.quarter != null,
                onClick = { pickingQuarter = true },
                label = { Text(filter.quarter?.let { "${it}Q" } ?: t("courseReviews.filter.quarter")) },
            )
            DropdownMenu(pickingQuarter, { pickingQuarter = false }) {
                DropdownMenuItem({ Text(t("courseReviews.filter.quarter")) }, onClick = {
                    pickingQuarter = false
                    change(filter.copy(quarter = null))
                })
                (1..4).forEach { quarter ->
                    DropdownMenuItem({ Text("${quarter}Q") }, onClick = {
                        pickingQuarter = false
                        change(filter.copy(quarter = quarter.toUByte()))
                    })
                }
            }
        }
        FilterChip(
            selected = filter.reviewed,
            onClick = { change(filter.copy(reviewed = !filter.reviewed)) },
            label = { Text(t("courseReviews.filter.reviewed")) },
        )
        BrowseTag.entries.forEach { tag ->
            val on = tag in filter.tags
            FilterChip(
                selected = on,
                onClick = { change(filter.copy(tags = if (on) filter.tags - tag else filter.tags + tag)) },
                label = { Text(t("courseReviews.filter.${tag.wire}")) },
            )
        }
    }
}

/** The finder's department name with its unit code, as the course finder lists it. */
private fun departmentName(department: FinderDepartment): String =
    listOf(department.unitCode, department.name).filter { it.isNotBlank() }.joinToString(" ")

/** A subject: title, codes and teachers, how many reviewed it, and up to
 * three facts on which its teachers' reviews agree. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SubjectRow(row: BrowseRow, open: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = open).padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(row.title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val meta = listOfNotNull(
                row.codes.joinToString(" / ").ifBlank { null },
                row.teachers.joinToString(" / ").ifBlank { null },
                t("courseReviews.people", "count" to row.people),
            ).joinToString(" · ")
            Text(meta, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (row.matchedTeachers.isNotEmpty()) {
                Note(t("courseReviews.matchedTeachers", "teachers" to row.matchedTeachers.joinToString(" / ")))
            }
            if (row.tags.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space2), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                    row.tags.take(3).forEach { Tag(ReviewLabels.tag(it), color = Theme.colors.muted, soft = Theme.colors.surface2) }
                }
            }
        }
        RowChevron()
    }
}
