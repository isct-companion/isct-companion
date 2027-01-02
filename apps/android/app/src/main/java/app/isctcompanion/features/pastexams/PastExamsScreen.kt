package app.isctcompanion.features.pastexams

import app.isctcompanion.ExamDocumentRoute
import app.isctcompanion.design.BackButton
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.ExamAccountStatus
import app.isctcompanion.core.ExamUploadPhase
import app.isctcompanion.design.Card
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

private enum class Tab(val key: String) {
    Browse("examShare.browse"),
    Requests("examShare.requests"),
    Library("examShare.library"),
}

/**
 * ScienceTokyoExam: this quarter's courses (or a search), requests and the
 * person's own documents, each a list that opens its course, request or
 * document as a destination of its own. Core decides everything shown here.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PastExamsScreen(onBack: (() -> Unit)? = null) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val links = rememberExamLinks()
    val scope = rememberCoroutineScope()
    val calls = rememberExamCalls()
    val site by rememberExamSite(calls)
    val account = model.exams.account
    var tab by rememberSaveable { mutableStateOf(Tab.Browse) }
    var pulls by remember { mutableIntStateOf(0) }

    // Returning to the page (from a pushed one, or to the app) reads the account again.
    LifecycleResumeEffect(Unit) {
        val refresh = scope.launch { calls.run { readAccount() } }
        onPauseOrDispose { refresh.cancel() }
    }

    ExamPage(
        calls,
        t("examShare.title"),
        navigationIcon = {
            if (onBack != null) BackButton(onBack)
        },
        actions = {
            // The tab's page; before connecting the tabs are hidden, so the search.
            site?.let { pages ->
                ExamLinkButton(links) {
                    if (account?.status != ExamAccountStatus.CONNECTED) pages.search
                    else when (tab) {
                        Tab.Browse -> pages.search
                        Tab.Requests -> pages.requests
                        Tab.Library -> pages.library
                    }
                }
            }
        },
        // The account, then the shown list, as returning to the page reads them.
        onRefresh = { calls.run { readAccount() }; pulls++ },
    ) {
        when (account?.status) {
            ExamAccountStatus.CONNECTED -> Column(Modifier.fillMaxSize()) {
                // An upload the site may have half-taken waits for recovery.
                account.upload.takeIf { it.phase == ExamUploadPhase.PENDING }?.let { upload ->
                    Card(Modifier.padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                        Row(
                            Modifier.padding(horizontal = Theme.space8, vertical = Theme.space4),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(Modifier.weight(1f)) { ExamUploadProgress(upload, false) }
                            TextButton(enabled = !calls.busy, onClick = {
                                scope.launch {
                                    calls.run {
                                        val document = recoverUpload()
                                        model.notices.show(t("examShare.upload.uploaded"))
                                        document?.let { navigator.open(ExamDocumentRoute(it)) }
                                    }
                                }
                            }) { Text(t("examShare.upload.recover")) }
                        }
                    }
                }
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                    Tab.entries.forEachIndexed { index, choice ->
                        SegmentedButton(
                            selected = tab == choice,
                            onClick = { tab = choice; calls.error = null },
                            shape = SegmentedButtonDefaults.itemShape(index, Tab.entries.size),
                            label = { Text(t(choice.key), maxLines = 1) },
                        )
                    }
                }
                when (tab) {
                    Tab.Browse -> BrowseList(calls)
                    Tab.Requests -> RequestList(calls, pulls)
                    Tab.Library -> LibraryList(calls, pulls)
                }
            }
            null -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            else -> AccountGate(calls, site)
        }
    }
}
