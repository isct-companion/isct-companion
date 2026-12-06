package app.isctcompanion.features.assignments

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.DeadlineGroups
import app.isctcompanion.core.SyncView
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.Card
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.FoldToggle
import app.isctcompanion.design.SkeletonRows
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.shared.rememberNow

private const val ALL_QUARTERS = "all"

@Composable
fun RecordScreen() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val now = rememberNow(60)
    var selected by rememberSaveable { mutableStateOf<String?>(null) }
    val term = selected ?: model.currentTerm
    var quarterRecord by remember(term) { mutableStateOf<DeadlineGroups?>(null) }
    var unfolded by rememberSaveable(term) { mutableStateOf(false) }
    var hiddenOpen by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) { model.open(SyncView.Assignments) }
    LaunchedEffect(term, model.contentRevision) {
        if (term != null && term != ALL_QUARTERS) quarterRecord = model.board(term)?.record
    }
    val record = if (term == ALL_QUARTERS) model.board?.record else quarterRecord
    TabPage(
        t("common.allAssignments"),
        navigationIcon = { BackButton { navigator.back() } },
        actions = { QuarterMenu(term, model.allTerms) { selected = it } },
        onRefresh = { model.refreshFromSchool() },
    ) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10)) {
            if (record == null) {
                item { SkeletonRows() }
            } else if (record.isOpenEmpty() && record.pastEarlier.isEmpty() && record.hidden.isEmpty()) {
                item { EmptyState(Icons.Rounded.CheckCircle, t("lectures.noAssignments")) }
            } else {
                assignmentGroup(t("common.pinned"), record.pinned, now)
                assignmentGroup(t("common.thisWeek"), record.dueThisWeek, now)
                assignmentGroup(t("assignments.nextWeekAndLater"), record.later, now)
                assignmentGroup(t("common.noDeadline"), record.undated, now)
                assignmentGroup(t("common.past"), record.pastRecent, now)
                if (record.pastEarlier.isNotEmpty()) {
                    if (unfolded) {
                        assignmentGroup(t("common.earlier"), record.pastEarlier, now)
                    } else {
                        item {
                            Card(Modifier.padding(top = Theme.space6)) {
                                Text(
                                    t("assignments.showCountEarlier", "count" to record.pastEarlier.size), color = Theme.colors.accent,
                                    modifier = Modifier.fillMaxWidth().clickable { unfolded = true }.padding(horizontal = Theme.rowX, vertical = Theme.space8),
                                )
                            }
                        }
                    }
                }
                // Hidden work stays folded, as on the desktop: hiding a row
                // means not seeing it until asked.
                if (record.hidden.isNotEmpty()) {
                    item(key = "hidden-fold") {
                        Box(Modifier.padding(top = Theme.space6)) {
                            FoldToggle(hiddenOpen, "${t("assignments.hiddenAssignments")} · ${record.hidden.size}") { hiddenOpen = !hiddenOpen }
                        }
                    }
                    if (hiddenOpen) assignmentGroup(t("assignments.hidden"), record.hidden, now, restores = true, labelled = false)
                }
            }
        }
    }
}

@Composable
private fun QuarterMenu(selected: String?, terms: List<String>, choose: (String) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    val all = t("lectures.allQuarters")
    Box {
        TextButton(onClick = { expanded = true }) {
            Text(if (selected == ALL_QUARTERS) all else selected ?: t("common.quarter"))
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for (term in listOf(ALL_QUARTERS) + terms.asReversed()) {
                DropdownMenuItem(
                    text = { Text(if (term == ALL_QUARTERS) all else term) },
                    trailingIcon = { if (term == selected) Icon(Icons.Rounded.Check, null) },
                    onClick = {
                        choose(term)
                        expanded = false
                    },
                )
            }
        }
    }
}
