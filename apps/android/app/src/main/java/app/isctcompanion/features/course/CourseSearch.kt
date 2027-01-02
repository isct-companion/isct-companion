package app.isctcompanion.features.course

import app.isctcompanion.design.name
import app.isctcompanion.design.ReadFailure
import app.isctcompanion.core.CoreRead
import app.isctcompanion.design.SkeletonRows
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.material.icons.Icons
import app.isctcompanion.design.EmptyState
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import app.isctcompanion.core.CourseSearch
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.core.AssignmentDetail
import app.isctcompanion.core.CourseContent
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

@Composable
internal fun SearchField(query: String, change: (String) -> Unit) {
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

internal data class FoundInCourse(val query: String, val found: CourseSearch)

/** The lessons with something found, each with only what was found (all of
 * it when the lesson's own text matched); assignments outside any lesson
 * last. Nothing found says so. */
@Composable
internal fun SearchResults(
    content: CourseContent,
    assignments: List<AssignmentDetail>,
    search: CoreRead<FoundInCourse>,
) {
    ReadFailure(search)
    val (searched, found) = search.value ?: run {
        if (search.loading) SkeletonRows(3)
        return
    }
    var expanded by remember { mutableStateOf(emptySet<String>()) }
    val expand = { id: String, open: Boolean -> expanded = if (open) expanded + id else expanded - id }
    val items = found.materialIds.toSet()
    val work = found.assignmentIds.toSet()
    val shown = content.lessons.filter { it.section in found.sections }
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
                content.courseId, expanded,
                caption = lesson.name, only = items, expand = expand,
            )
        }
        if (loose.isNotEmpty()) LessonPage(null, loose, content.courseId, expanded, expand = expand)
    }
}
