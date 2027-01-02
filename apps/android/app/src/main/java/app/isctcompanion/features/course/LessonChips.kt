package app.isctcompanion.features.course

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.CheckCircle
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CourseContent
import app.isctcompanion.core.LessonContent
import app.isctcompanion.design.Format
import app.isctcompanion.design.PageRelease
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import kotlinx.coroutines.launch

/** Core's rail labels (一般, 1, 2, 演習 1, …), as on the desktop lesson rail;
 * the chosen one stays in view. A dot marks where the course is (Core's
 * `currentSection`); a long press makes a lesson the one of the coming (or
 * today's) class, or of a class date the person chooses. */
@Composable
internal fun LessonChips(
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
