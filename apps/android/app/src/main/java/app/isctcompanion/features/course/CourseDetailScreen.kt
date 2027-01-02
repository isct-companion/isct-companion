package app.isctcompanion.features.course

import app.isctcompanion.core.isCancelled
import app.isctcompanion.design.ReadFailure
import app.isctcompanion.core.rememberCoreRead
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.ConflictLabel
import app.isctcompanion.design.SkeletonRows
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.FolderOpen
import app.isctcompanion.design.EmptyState
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.IconButton
import androidx.compose.runtime.saveable.rememberSaveable
import app.isctcompanion.core.CourseSearch
import app.isctcompanion.design.roomChangedText
import kotlinx.coroutines.delay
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.CourseDetail
import app.isctcompanion.core.LessonContent
import app.isctcompanion.core.SyncScope
import app.isctcompanion.core.SyncView
import app.isctcompanion.design.ExamConflictLabel
import app.isctcompanion.design.GuideTip
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.PageSubtitle
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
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
    // Apart, so the course still says what it is while its content is read
    // or cannot be.
    val course = rememberCoreRead(courseId) { it.courses.detail(courseId) }
    val page = rememberCoreRead(courseId) { it.courses.lessons(courseId) }
    val detail = course.value
    val content = page.value?.content
    val assignments = page.value?.assignments.orEmpty()
    var query by rememberSaveable { mutableStateOf("") }
    val searching = query.trim()
    val search = rememberCoreRead(courseId, searching.isEmpty(), follows = searching, enabled = searching.isNotEmpty()) {
        // Asked once typing pauses.
        delay(200)
        FoundInCourse(searching, it.courses.search(courseId, searching))
    }
    // Runs once the LMS id is known: Core's planner moves this course's
    // reads ahead while it is on screen.
    val lmsCourseId = detail?.lmsCourseId
    LaunchedEffect(lmsCourseId) { lmsCourseId?.let { model.sync.open(SyncView.Course(it)) } }
    val title = detail?.title.orEmpty()
    var aligning by remember { mutableStateOf(false) }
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
        onRefresh = { lmsCourseId?.let { model.sync.refresh(SyncScope.Course(it)) } },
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
                        textDecoration = if (exam.isCancelled) TextDecoration.LineThrough else null,
                    )
                    exam.conflict?.let { ExamConflictLabel(it) }
                }
                Links(detail, title, courseId)
                RoomPlaces(detail)
                RoomLinks(detail)
            }
            ReadFailure(course, page)
            val lessons = content?.lessons.orEmpty()
            if (lessons.isNotEmpty()) {
                SearchField(query) { query = it }
            }
            when {
                page.loading -> SkeletonRows(4)
                content == null -> if (page.answered) EmptyState(Icons.Rounded.SearchOff, t("courses.notFound"))
                lessons.isEmpty() -> EmptyState(Icons.Rounded.FolderOpen, t("course.noMaterialsYet"))
                searching.isNotEmpty() -> SearchResults(content, assignments, search)
                else -> Lessons(content, assignments)
            }
        }
    }
    if (aligning) LessonDatesSheet(courseId) { aligning = false }
}

/** Records which lesson a class was; the phone confirms with a tick once it
 * is stored. */
@Composable
private fun rememberLessonRecording(content: CourseContent): (occurrence: String, lesson: LessonContent) -> Unit {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    return { occurrence, lesson ->
        val recording = model.courses.recordLesson(content, occurrence, lesson)
        scope.launch { if (recording.await()) haptics.performHapticFeedback(HapticFeedbackType.Confirm) }
    }
}

/** The lesson chips and the pages under them, one lesson per page; Core
 * picks where to open (the marked lesson, else the last with material). */
@Composable
private fun Lessons(content: CourseContent, assignments: List<AssignmentDetail>) {
    val lessons = content.lessons
    val record = rememberLessonRecording(content)
    val opening = lessons.indexOfFirst { it.section == content.currentSection }.coerceAtLeast(0)
    val pager = rememberPagerState(opening) { lessons.size }
    var expanded by remember { mutableStateOf(emptySet<String>()) }
    var picking by remember { mutableStateOf<LessonContent?>(null) }
    GuideTip("lesson-mark", "guide.todaysLesson", "guide.longPressALessonTo")
    LessonChips(
        lessons, pager, content,
        mark = { lesson -> content.classAt?.let { record(it, lesson) } },
        choose = { picking = it },
    )
    picking?.let { lesson ->
        ClassDatePickerSheet(lesson, content.classes.filter { it.takesPlace }, pick = { item ->
            picking = null
            record(item.occurrence, lesson)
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
