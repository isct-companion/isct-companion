package app.isctcompanion.features.pastexams

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Clear
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamAction
import app.isctcompanion.core.ExamAnswer
import app.isctcompanion.core.ExamSubject
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.delay

/** This quarter's courses, or what a search finds; each opens its course. */
@Composable
internal fun BrowseList(calls: ExamCalls) {
    val navigator = LocalNavigator.current
    var query by rememberSaveable { mutableStateOf("") }
    var hits by remember { mutableStateOf<Pair<String, List<ExamSubject>>?>(null) }
    val courses = rememberCurrentCourses()
    LaunchedEffect(query) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return@LaunchedEffect
        delay(300)
        (calls.call(ExamAction.Search(trimmed)) as? ExamAnswer.Subjects)?.v1?.let { hits = query to it }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        item {
            OutlinedTextField(
                query, { query = it },
                placeholder = { Text(t("examShare.search")) },
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = {
                    if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Clear, t("common.clear")) }
                },
                singleLine = true,
                shape = RoundedCornerShape(Theme.radiusControl),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (query.isNotBlank()) {
            val found = hits?.takeIf { it.first == query }?.second
            if (found != null) subjectResults(found) { navigator.openExamSubject(it) }
        } else {
            currentCourses(courses) { navigator.openPastExams(it) }
        }
        item { ExamCredit() }
    }
}

/** A search hit and a course candidate both open by their official subject code. */
internal fun LazyListScope.subjectResults(subjects: List<ExamSubject>, open: (String) -> Unit) {
    if (subjects.isEmpty()) {
        item { Text(t("examShare.noSubjects"), color = Theme.colors.muted) }
    } else {
        cardRows(subjects, { it.code }) { subject ->
            ExamRow(subject.name, subject.code, onClick = { open(subject.code) })
        }
    }
}
