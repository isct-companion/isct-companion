package app.isctcompanion.features.assignments

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.Navigator
import app.isctcompanion.core.DeadlineItem
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.RowAction
import app.isctcompanion.design.SwipeActionRow
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** Where a tap on an assignment goes: its page, read from LMS by Core. その他
 * has none: its link opens, or its editor ([edit]). */
fun Navigator.openItem(item: DeadlineItem, edit: () -> Unit) {
    val url = item.sourceUrl
    when {
        !item.other -> openAssignment(item.assignmentId)
        url != null -> openPage(WebRouter.PushedPage(SchoolSite.SCIENCE_LMS, url, item.title))
        else -> edit()
    }
}

/** One assignment or deadline in a list: a tap opens it, and its page leads on
 * to the course and the LMS or link; a swipe left shows what changes the row,
 * in one order on both phones. */
@Composable
fun AssignmentRow(item: DeadlineItem, content: @Composable () -> Unit) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val colors = Theme.colors
    var editing by remember { mutableStateOf(false) }
    val actions = buildList {
        if (item.custom) {
            add(
                RowAction(t(if (item.submitted) "assignments.reopen" else "common.done"), Icons.Rounded.CheckCircle, colors.ok, colors.surface) {
                    scope.launch { model.setCustomDeadlineDone(item.assignmentId, !item.submitted) }
                },
            )
            add(RowAction(t("common.edit"), Icons.Rounded.Edit, colors.warn, colors.surface) { editing = true })
        }
        // その他 neither pins nor hides: completing deletes it.
        if (!item.other) {
            if (item.pinOffered && !item.hidden) {
                add(
                    RowAction(t(if (item.pinned) "common.unpin" else "common.pin"), Icons.Rounded.PushPin, colors.accent, colors.accentInk) {
                        model.setPinned(item, !item.pinned)
                        haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                    },
                )
            }
            add(
                RowAction(
                    t(if (item.hidden) "common.restore" else "common.hide"),
                    if (item.hidden) Icons.Rounded.Visibility else Icons.Rounded.VisibilityOff, colors.muted, colors.surface,
                ) {
                    model.setHidden(item, !item.hidden)
                    haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                },
            )
        }
        if (item.custom) {
            add(
                RowAction(t("common.delete"), Icons.Rounded.Delete, colors.danger, colors.surface) {
                    model.confirmDeleteCustomDeadline(item.title, item.assignmentId, scope)
                },
            )
        }
    }
    SwipeActionRow(actions, onClick = { navigator.openItem(item) { editing = true } }, content = content)
    if (editing) CustomDeadlineEditor(item.customValue()) { editing = false }
}
