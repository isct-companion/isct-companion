package app.isctcompanion.features.course

import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ConflictLabel
import app.isctcompanion.design.SkeletonRows
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.FolderOpen
import app.isctcompanion.design.EmptyState
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.FileCopy
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import app.isctcompanion.core.CourseSearch
import app.isctcompanion.design.roomChangedText
import kotlinx.coroutines.delay
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.CourseDetail
import app.isctcompanion.core.CourseKey
import app.isctcompanion.core.ExamView
import app.isctcompanion.core.LessonContent
import app.isctcompanion.core.LessonItem
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SyncScope
import app.isctcompanion.core.SyncView
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Card
import app.isctcompanion.features.assignments.CustomDeadlineEditor
import app.isctcompanion.features.assignments.DeadlineCourseChoice
import app.isctcompanion.design.ExamConflictLabel
import app.isctcompanion.design.Format
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.HtmlText
import app.isctcompanion.design.MaterialButton
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.PageSubtitle
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.features.map.RoomMapButton
import kotlinx.coroutines.launch

/** The course page as the desktop Lecture Desk lays it out: the course, then
 * its lessons (一般, 1, 2, 演習 1, …) one at a time, each with its own text (授業
 * 計画), its files, the pages, labels and announcements shown in place, and
 * the assignments set in it, which open in place. Content comes from Core's
 * `CourseContent`; links and the files folder from `CourseDetail`. A search
 * lists what Core's `CourseSearch` finds, lesson by lesson. */
@Composable
fun CourseDetailScreen(courseId: String) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    var detail by remember { mutableStateOf<CourseDetail?>(null) }
    var content by remember { mutableStateOf<CourseContent?>(null) }
    var assignments by remember { mutableStateOf<List<AssignmentDetail>>(emptyList()) }
    var query by rememberSaveable { mutableStateOf("") }
    val searching = query.trim()
    // Core's answer for `searched`; null until it comes.
    var found by remember { mutableStateOf<CourseSearch?>(null) }
    var searched by remember { mutableStateOf("") }
    // Asked once typing pauses, and again when the course's content changes.
    LaunchedEffect(searching, model.contentRevision) {
        if (searching.isEmpty()) {
            found = null
            return@LaunchedEffect
        }
        delay(200)
        found = model.courseSearch(courseId, searching)
        searched = searching
    }
    LaunchedEffect(courseId, model.contentRevision) {
        val loaded = model.courseDetail(courseId) ?: return@LaunchedEffect
        detail = loaded
        content = model.courseContent(courseId)
        assignments = loaded.assignmentIds.mapNotNull { model.assignmentDetail(it) }
    }
    // Runs once the LMS id is known: Core's planner moves this course's
    // reads ahead while it is on screen.
    val lmsCourseId = detail?.lmsCourseId
    LaunchedEffect(lmsCourseId) { lmsCourseId?.let { model.open(SyncView.Course(it)) } }
    val title = detail?.title.orEmpty()
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    var aligning by remember { mutableStateOf(false) }
    // Each class-day or lesson change is confirmed with Undo; the page
    // re-reads Core's answer.
    val edit: (suspend (LessonEdits) -> Unit) -> Unit = { change ->
        content?.let { shown ->
            scope.launch {
                change(LessonEdits(model, courseId, shown))
                haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                model.courseContent(courseId)?.let { content = it }
            }
        }
    }
    TabPage(
        title,
        navigationIcon = {
            BackButton { navigator.back() }
        },
        actions = {
            if (content != null) {
                // An icon alone: a calendar on a course reads as its dates.
                IconButton(onClick = { aligning = true }) {
                    Icon(Icons.Rounded.CalendarMonth, t("lessonDates.title"))
                }
            }
        },
        onRefresh = { lmsCourseId?.let { model.refresh(SyncScope.Course(it)) } },
    ) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = Theme.gutter)
                .padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space7),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space3)) {
                PageSubtitle(subtitle(detail))
                for (conflict in detail?.roomConflicts.orEmpty()) ConflictLabel(roomChangedText(conflict))
                for (exam in detail?.exams.orEmpty()) {
                    Text(
                        examLine(exam), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium,
                        color = Theme.colors.warn,
                        textDecoration = if (exam.status == "cancelled") TextDecoration.LineThrough else null,
                    )
                    exam.conflict?.let { ExamConflictLabel(it) }
                }
                Links(detail, title, courseId)
                RoomPlaces(detail)
            }
            val lessons = content?.lessons.orEmpty()
            if (lessons.isNotEmpty()) {
                SearchField(query) { query = it }
            }
            if (lessons.isNotEmpty() && searching.isNotEmpty()) {
                SearchResults(courseId, content!!, lessons, assignments, found, searched)
            } else if (lessons.isNotEmpty()) {
                Lessons(content!!, lessons, assignments, edit)
            } else if (detail != null) {
                EmptyState(Icons.Rounded.FolderOpen, t("course.noMaterialsYet"))
            } else {
                // Nothing read yet: rows in the shape of the materials to come.
                SkeletonRows(4)
            }
        }
    }
    if (aligning) LessonDatesSheet(courseId, edit) { aligning = false }
}

/** The lesson chips and the pages under them, one lesson per page; Core
 * picks where to open (the marked lesson, else the last with material). */
@Composable
private fun Lessons(
    content: CourseContent,
    lessons: List<LessonContent>,
    assignments: List<AssignmentDetail>,
    edit: (suspend (LessonEdits) -> Unit) -> Unit,
) {
    val opening = lessons.indexOfFirst { it.section == content.currentSection }.coerceAtLeast(0)
    val pager = rememberPagerState(opening) { lessons.size }
    var expanded by remember { mutableStateOf(emptySet<String>()) }
    var picking by remember { mutableStateOf<LessonContent?>(null) }
    GuideTip("lesson-mark", "guide.todaysLesson", "guide.longPressALessonTo")
    LessonChips(
        lessons, pager, content,
        mark = { lesson -> content.classAt?.let { at -> edit { it.set(at, lesson) } } },
        choose = { picking = it },
    )
    picking?.let { lesson ->
        ClassDatePickerSheet(lesson, content.classes.filter { it.takesPlace }, pick = { item ->
            picking = null
            edit { it.set(item.occurrence, lesson) }
        }) { picking = null }
    }
    PageRelease.Ticks(pager)
    HorizontalPager(
        pager, verticalAlignment = Alignment.Top, pageSpacing = Theme.gutter,
        flingBehavior = PageRelease.flingBehavior(pager),
    ) { index ->
        val lesson = lessons[index]
        // Assignments outside any section go with the first page.
        val set = lesson.assignmentIds + if (index == 0) content.otherAssignmentIds else emptyList()
        LessonPage(
            lesson,
            assignments.filter { it.assignmentId in set },
            content.courseId,
            expanded,
        ) { id, open -> expanded = if (open) expanded + id else expanded - id }
    }
}

@Composable
private fun SearchField(query: String, change: (String) -> Unit) {
    val focus = LocalFocusManager.current
    OutlinedTextField(
        query, change,
        singleLine = true,
        placeholder = { Text(t("lms.searchThisCourse")) },
        leadingIcon = { Icon(Icons.Rounded.Search, null) },
        trailingIcon = {
            if (query.isNotEmpty()) {
                IconButton(onClick = { change("") }) { Icon(Icons.Rounded.Cancel, t("common.clear")) }
            }
        },
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        // Compose gives Search no default action.
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
        modifier = Modifier.fillMaxWidth(),
    )
}

/** The lessons with something found, each with only what was found (all of
 * it when the lesson's own text matched); assignments outside any lesson
 * last. Nothing found says so. */
@Composable
private fun SearchResults(
    courseId: String,
    content: CourseContent,
    lessons: List<LessonContent>,
    assignments: List<AssignmentDetail>,
    found: CourseSearch?,
    searched: String,
) {
    if (found == null) {
        SkeletonRows(3)
        return
    }
    var expanded by remember { mutableStateOf(emptySet<String>()) }
    val expand = { id: String, open: Boolean -> expanded = if (open) expanded + id else expanded - id }
    val items = found.materialIds.toSet()
    val work = found.assignmentIds.toSet()
    val shown = lessons.filter { it.section in found.sections }
    val loose = assignments.filter { it.assignmentId in work && it.assignmentId in content.otherAssignmentIds }
    if (shown.isEmpty() && loose.isEmpty()) {
        EmptyState(Icons.Rounded.SearchOff, t("lms.nothingInThisCourseMatches", "query" to searched))
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space10)) {
        for (lesson in shown) {
            LessonPage(
                lesson,
                assignments.filter { it.assignmentId in lesson.assignmentIds && it.assignmentId in work },
                courseId, expanded,
                caption = lesson.name, only = items, expand = expand,
            )
        }
        if (loose.isNotEmpty()) LessonPage(null, loose, courseId, expanded, expand = expand)
    }
}

/** Core's rail labels (一般, 1, 2, 演習 1, …), as on the desktop lesson rail;
 * the chosen one stays in view. A dot marks where the course is (Core's
 * `currentSection`); a long press makes a lesson the one of the coming (or
 * today's) class, or of a class date the person chooses. */
@Composable
private fun LessonChips(
    lessons: List<LessonContent>,
    pager: PagerState,
    content: CourseContent,
    mark: (LessonContent) -> Unit,
    choose: (LessonContent) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val row = rememberLazyListState()
    LaunchedEffect(pager.currentPage) { row.animateScrollToItem(maxOf(pager.currentPage - 2, 0)) }
    val classDay = Format.date(content.classAt)?.let { Format.shownDate(Format.tokyo(it).toLocalDate()) }
    LazyRow(state = row, horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
        itemsIndexed(lessons, key = { _, lesson -> lesson.section }) { index, lesson ->
            val selected = index == pager.currentPage
            var menu by remember { mutableStateOf(false) }
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                Box {
                    Text(
                        lesson.label,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodyMedium.tabular(), fontWeight = FontWeight.SemiBold,
                        // A single digit is narrower than the chip's least width.
                        textAlign = TextAlign.Center,
                        color = if (selected) Theme.colors.accentInk else Theme.colors.ink,
                        modifier = Modifier
                            .clip(CircleShape)
                            .background(if (selected) Theme.colors.accent else Theme.colors.surface)
                            .combinedClickable(
                                onClick = { scope.launch { pager.animateScrollToPage(index, animationSpec = PageRelease.spring()) } },
                                onLongClick = { if (lesson.sectionId != null) menu = true },
                            )
                            .defaultMinSize(minWidth = 34.dp)
                            .widthIn(max = 160.dp)
                            .padding(horizontal = Theme.space5, vertical = Theme.space3),
                    )
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        if (classDay != null) {
                            DropdownMenuItem(
                                text = { Text(t("course.makeThisTheDayClass", "day" to classDay)) },
                                leadingIcon = { Icon(Icons.Rounded.CheckCircle, null) },
                                onClick = {
                                    menu = false
                                    mark(lesson)
                                },
                            )
                        }
                        DropdownMenuItem(
                            text = { Text(t("lessonDates.chooseClassDate")) },
                            leadingIcon = { Icon(Icons.Rounded.CalendarMonth, null) },
                            onClick = {
                                menu = false
                                choose(lesson)
                            },
                        )
                    }
                }
                Box(
                    Modifier.size(5.dp).clip(CircleShape)
                        .background(if (lesson.section == content.currentSection) Theme.colors.accent else Color.Transparent),
                )
            }
        }
    }
}

/** One lesson's whole content: its title, its text (授業計画), its items in
 * LMS order, and the assignments set in it. */
@Composable
private fun LessonPage(
    lesson: LessonContent?,
    work: List<AssignmentDetail>,
    courseId: String,
    expanded: Set<String>,
    /** Above the heading: which lesson this is, for a search's list. */
    caption: String? = null,
    /** The items to show, by material id; all when null. */
    only: Set<String>? = null,
    expand: (String, Boolean) -> Unit,
) {
    val items = lesson?.items.orEmpty().filter { only == null || it.materialId in only }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Theme.space7)) {
        caption?.let {
            Text(it, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.muted)
        }
        // Headed by the plan's first line, as a desktop lesson is, else by its title.
        (lesson?.summary?.ifEmpty { null } ?: lesson?.title)?.takeIf { it.isNotEmpty() }?.let {
            Text(it, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
        }
        if (lesson != null && lesson.summaryHtml.isNotEmpty()) {
            Surface { HtmlText(lesson.summaryHtml, courseId, originalHtml = lesson.originalSummaryHtml) }
        }
        for (group in groups(items)) {
            val item = group.first()
            if (group.size == 1 && item.hasInlineContent) {
                InlineItem(item, courseId)
            } else {
                Card {
                    group.forEachIndexed { index, row ->
                        if (index > 0) RowDivider()
                        MaterialButton(row.title, row.kind, row.source, courseId)
                    }
                }
            }
        }
        if (work.isNotEmpty()) {
            Text(
                t("common.assignments"), style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.muted, modifier = Modifier.padding(horizontal = Theme.space8),
            )
            for (assignment in work) {
                AssignmentCard(assignment, assignment.assignmentId in expanded) { expand(assignment.assignmentId, it) }
            }
        }
        if (items.isEmpty() && lesson?.summaryHtml.isNullOrEmpty() && work.isEmpty()) {
            EmptyState(Icons.Rounded.Description, t("course.noMaterialsForThisLesson"))
        }
    }
}

private val LessonItem.hasInlineContent get() = bodyHtml != null || posts.isNotEmpty()

/** Items in LMS order: text shown in place stands on its own; runs of files
 * and links share one card. */
private fun groups(items: List<LessonItem>): List<List<LessonItem>> {
    val groups = mutableListOf<MutableList<LessonItem>>()
    for (item in items) {
        if (groups.isEmpty() || item.hasInlineContent || groups.last().last().hasInlineContent) {
            groups.add(mutableListOf(item))
        } else {
            groups.last().add(item)
        }
    }
    return groups
}

/** A page, label or announcement shown in place, as on the desktop. */
@Composable
private fun InlineItem(item: LessonItem, courseId: String) {
    Surface {
        when (item.kind) {
            LessonItemKind.PAGE -> Text(item.title, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            LessonItemKind.FORUM -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                Icon(Icons.Rounded.Campaign, null, tint = Theme.colors.ink, modifier = Modifier.size(18.dp))
                Text(item.title, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            }
            else -> Unit
        }
        item.bodyHtml?.let { HtmlText(it, courseId, originalHtml = item.originalBodyHtml) }
        for (post in item.posts) {
            Text(post.title.ifEmpty { t("lms.announcement") }, style = MaterialTheme.typography.titleSmall,
                fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
            Format.date(post.postedAt)?.let { date ->
                Text("${Format.shownDate(Format.tokyo(date).toLocalDate())} ${Format.time(date)}",
                    style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            }
            HtmlText(post.body.preferred, courseId, originalHtml = post.body.original)
        }
    }
}

/** Text shown in place: the shared [Card], padded as a block of prose. */
@Composable
private fun Surface(content: @Composable () -> Unit) {
    Card {
        Column(Modifier.fillMaxWidth().padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space4)) { content() }
    }
}

/** `CSC.T273 · 月 3–4限 · W5-101`, `CSC.T273 · Mon Periods 3–4 · W5-101` */
private fun subtitle(detail: CourseDetail?): String {
    val parts = listOfNotNull(detail?.code).toMutableList()
    val meeting = detail?.meetings?.firstOrNull()
    if (meeting != null) {
        val periods = meeting.periods?.takeIf { it.isNotEmpty() }
            ?.let { Format.periods(byteArrayOf(it.first(), it.last())) }
        val day = meeting.days.firstOrNull()?.toInt() ?: 0
        parts.add("${Format.weekday(day)} ${periods ?: "${meeting.startTime}–${meeting.endTime}"}")
        meeting.roomLabel.takeIf { it.isNotEmpty() }?.let { parts.add(it) }
    }
    return parts.joinToString(" · ")
}

/** `試験 · 2026/11/27 5–6限 · W9-202`, one line per exam or quiz of this course. */
private fun examLine(exam: ExamView): String {
    var time = Format.shownDate(exam.date)
    val periods = Format.periods(exam.periods)
    val start = exam.startTime
    val end = exam.endTime
    if (periods != null) time += " $periods" else if (start != null && end != null) time += " $start–$end"
    return (listOf(if (exam.kind == "quiz") t("common.quiz") else t("common.exam"), time) + listOfNotNull(exam.roomLabel.ifEmpty { null })).joinToString(" · ")
}

/** The course's links as one wrapping flow of chips, never a row to swipe:
 * シラバス, LMS, each room on the campus map (a room chip shows only once Core can
 * place it), adding a deadline,
 * then the course's past exams. iOS keeps the same order. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Links(detail: CourseDetail?, title: String, courseId: String) {
    val navigator = LocalNavigator.current
    var adding by remember { mutableStateOf(false) }
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        verticalArrangement = Arrangement.spacedBy(Theme.space4),
    ) {
        detail?.syllabusUrl?.let { url ->
            LinkChip(t("common.syllabus"), Icons.Rounded.Description) { navigator.openPage(WebRouter.PushedPage(SchoolSite.SYLLABUS, url, title)) }
        }
        detail?.lmsUrl?.let { url ->
            LinkChip("LMS", Icons.Rounded.Language) { navigator.openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, title)) }
        }
        for (room in detail?.rooms.orEmpty()) {
            RoomMapButton(room.room, Modifier.clip(CircleShape)) { LinkChip(room.label, Icons.Rounded.Map) }
        }
        if (detail != null) {
            LinkChip(t("assignments.addAssignment"), Icons.Rounded.Add) { adding = true }
            LinkChip(t("examShare.openCourse"), Icons.Rounded.FileCopy) { navigator.openPastExams(courseId) }
        }
    }
    if (adding) CustomDeadlineEditor(null, DeadlineCourseChoice(courseId, null, title)) { adding = false }
}

/** Where each room is. */
@Composable
private fun RoomPlaces(detail: CourseDetail?) {
    for (room in detail?.rooms.orEmpty()) {
        room.line?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
    }
}

/** A capsule link; without [onClick] it is the label of a button around it. */
@Composable
private fun LinkChip(title: String, icon: ImageVector, onClick: (() -> Unit)? = null) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space2),
        modifier = Modifier
            .clip(CircleShape)
            .background(Theme.colors.accentSoft)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = Theme.space5, vertical = Theme.space3),
    ) {
        Icon(icon, null, tint = Theme.colors.accent, modifier = Modifier.size(14.dp))
        Text(
            title, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.SemiBold,
            color = Theme.colors.accent, maxLines = 1,
        )
    }
}
