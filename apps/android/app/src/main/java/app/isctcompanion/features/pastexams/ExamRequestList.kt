package app.isctcompanion.features.pastexams

import app.isctcompanion.ExamRequestRoute
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamRequestCursor
import app.isctcompanion.core.ExamRequestPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** Requests from everyone, or the person's own; each opens its detail. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RequestList(calls: ExamCalls, pulls: Int) {
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var mine by rememberSaveable { mutableStateOf(false) }
    var pages by remember { mutableStateOf(mapOf<Boolean, ExamRequestPage>()) }
    suspend fun load(cursor: ExamRequestCursor? = null) {
        val forMine = mine
        val page = calls.run { requests(forMine, cursor) } ?: return
        ExamViews.board(page)
        val previous = if (cursor == null) emptyList() else pages[forMine]?.items.orEmpty()
        pages = pages + (forMine to page.copy(items = previous + page.items))
    }
    // Shown, back from a request that changed, or pulled: read the list again.
    LifecycleResumeEffect(mine, pulls) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }
    val page = pages[mine]
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        item {
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                listOf(false to "examShare.openRequests", true to "examShare.myRequests").forEachIndexed { index, (value, key) ->
                    SegmentedButton(
                        selected = mine == value, onClick = { mine = value },
                        shape = SegmentedButtonDefaults.itemShape(index, 2),
                        label = { Text(t(key)) },
                    )
                }
            }
        }
        if (page == null) {
            if (calls.busy) item { Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() } }
        } else {
            if (page.items.isEmpty()) item {
                Text(t("examShare.noItems"), color = Theme.colors.muted)
            } else cardRows(page.items, { it.id }) { item ->
                ExamRow(
                    item.subject.name,
                    listOf(requestFacts(item), item.description).filter { it.isNotBlank() }.joinToString(" · "),
                    onClick = { navigator.open(ExamRequestRoute(item.id, mine)) },
                    trailing = if (item.status != "open") ({ StatusTag(item.status) }) else null,
                )
            }
            page.cursor?.let { cursor ->
                item { TextButton(enabled = !calls.busy, onClick = { scope.launch { load(cursor) } }) { Text(t("examShare.more")) } }
            }
        }
    }
}
