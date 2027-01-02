package app.isctcompanion.features.pastexams

import app.isctcompanion.ExamDocumentRoute
import app.isctcompanion.core.PastExams
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamLibrary
import app.isctcompanion.core.ExamUploadPhase
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** A destructive step to confirm: [key] titles it, [body] explains it and
 * [confirmKey] names its button with the verb it performs, never a bare OK. */
private class Confirmation(
    val key: String,
    val confirmKey: String,
    val body: String? = null,
    val act: suspend PastExams.() -> Unit,
)

/** The phases in which an upload is under way. */
private val uploadRunning = setOf(
    ExamUploadPhase.PREPARING, ExamUploadPhase.TRANSFERRING, ExamUploadPhase.REGISTERING, ExamUploadPhase.CLEANING,
)

/** Saved, downloaded and shared documents; the account at the foot. */
@Composable
internal fun LibraryList(calls: ExamCalls, pulls: Int) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var library by remember { mutableStateOf<ExamLibrary?>(null) }
    suspend fun load() { calls.run { library = library() } }
    fun confirm(request: Confirmation) {
        model.notices.confirm(t(request.key), t(request.confirmKey), request.body?.let { t(it) }, destructive = true) {
            scope.launch { calls.run(request.act) }
        }
    }
    LifecycleResumeEffect(pulls) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        val content = library
        if (content == null) {
            if (calls.busy) item { Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() } }
        } else {
            val groups = buildList {
                if (!content.offline) add(Triple("examShare.saved", content.saved, null))
                add(Triple("examShare.downloaded", content.downloaded, "examShare.removeDownload"))
                if (!content.offline) add(Triple("examShare.submitted", content.submitted, "examShare.deleteSubmission"))
            }
            if (content.offline) item { Text(t("examShare.libraryUnavailable"), color = Theme.colors.muted) }
            if (groups.all { it.second.isEmpty() }) item { Text(t("examShare.noItems"), color = Theme.colors.muted) }
            groups.filter { it.second.isNotEmpty() }.forEach { (title, items, removal) ->
                item(key = "label:$title") { SectionLabel(t(title)) }
                cardRows(items, { "$title:${it.id}" }) { document ->
                    ExamRow(
                        document.subjects.joinToString(" / ") { it.name }.ifBlank { document.fileName },
                        listOfNotNull(
                            ExamLabels.sitting(document).ifBlank { null },
                            ExamLabels.role(document.role, document.roleText),
                            ExamLabels.teachers(document.teachers, document.allTeachers),
                        ).joinToString(" · "),
                        onClick = { navigator.open(ExamDocumentRoute(document.id)) },
                        trailing = removal?.let { key ->
                            {
                                // A download is removed from this device; a submission is deleted from the service.
                                val download = key == "examShare.removeDownload"
                                val verb = if (download) "common.remove" else "common.delete"
                                TextButton(enabled = !calls.busy, onClick = {
                                    confirm(Confirmation(key, confirmKey = verb) {
                                        library = if (download) removeDownload(document.id) else deleteSubmission(document.id)
                                    })
                                }) { Text(t(verb), color = Theme.colors.danger) }
                            }
                        },
                    )
                }
            }
        }
        item { SectionLabel(t("examShare.account")) }
        item {
            Card {
                model.exams.account?.email?.let { ExamRow(it, null, onClick = null) }
                TextButton(
                    enabled = !calls.busy,
                    onClick = { confirm(Confirmation("examShare.disconnectHint", confirmKey = "examShare.disconnect") { disconnect() }) },
                    modifier = Modifier.padding(horizontal = Theme.space2),
                ) { Text(t("examShare.disconnect"), color = Theme.colors.danger) }
                // Not while an upload runs: it would lose the account mid-transfer.
                TextButton(
                    enabled = !calls.busy && model.exams.account?.upload?.phase?.let { it in uploadRunning } != true,
                    onClick = {
                        confirm(Confirmation(
                            "examShare.deleteAccountTitle",
                            confirmKey = "examShare.deleteAccount", body = "examShare.deleteAccountBody",
                        ) {
                            deleteAccount()
                            model.notices.show(t("examShare.accountDeleted"))
                        })
                    },
                    modifier = Modifier.padding(horizontal = Theme.space2),
                ) { Text(t("examShare.deleteAccount"), color = Theme.colors.danger) }
            }
            ExamCredit()
        }
    }

}
