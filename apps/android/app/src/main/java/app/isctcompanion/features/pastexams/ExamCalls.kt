package app.isctcompanion.features.pastexams

import app.isctcompanion.core.PastExams
import app.isctcompanion.design.errorText
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ExamAccountStatus
import app.isctcompanion.core.ExamRequest
import app.isctcompanion.core.ExamRequestPage
import app.isctcompanion.core.ExamSitePages
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException

/** What one past-exams page hands the next across a navigation: Core answers
 * with values, which routes cannot carry. Lost with the process, when each
 * page loads its own again. */
internal object ExamViews {
    /** Requests listed on a board, read by the request page. */
    val requests = mutableMapOf<String, ExamRequest>()

    fun board(page: ExamRequestPage) {
        page.items.forEach { requests[it.id] = it }
    }
}

/** One page's work with the service: whether some is running, and the last
 * failure, which shows on the page. */
@Stable
internal class ExamCalls(private val model: AppModel) {
    private var running by mutableIntStateOf(0)
    val busy: Boolean get() = running > 0
    var error by mutableStateOf<String?>(null)

    /** What [work] answers; null once its failure shows, or when the person
     * cancelled it. */
    suspend fun <T> run(work: suspend PastExams.() -> T): T? {
        running++
        error = null
        return try {
            model.exams.work()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (e.sdkCode != ErrorCode.CANCELLED) error = errorText(e)
            null
        } finally {
            running--
        }
    }
}

@Composable
internal fun rememberExamCalls(): ExamCalls {
    val model = LocalModel.current
    return remember(model) { ExamCalls(model) }
}

/** The website's pages, read once per page without the network. */
@Composable
internal fun rememberExamSite(calls: ExamCalls): State<ExamSitePages?> = produceState<ExamSitePages?>(null) {
    value = calls.run { site() }
}

/** An exam page: a [TabPage] whose failure banner leads its content, under
 * the bar, and stays until dismissed or tried again. */
@Composable
internal fun ExamPage(
    calls: ExamCalls,
    title: String,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    onRefresh: (suspend () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val account = LocalModel.current.exams.account
    val problem = calls.error?.takeIf { account?.status != ExamAccountStatus.UNSUPPORTED }
    TabPage(title, navigationIcon, actions, onRefresh) {
        Column(Modifier.fillMaxSize()) {
            problem?.let {
                NoticeBanner(Theme.colors.dangerSoft, Modifier.padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                    Text(it, color = Theme.colors.danger)
                    TextButton(onClick = { calls.error = null }) { Text(t("common.close")) }
                }
            }
            Box(Modifier.weight(1f)) { content() }
        }
    }
}
