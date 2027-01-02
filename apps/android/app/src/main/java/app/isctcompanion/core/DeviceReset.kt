package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.isctcompanion.design.AppNotices
import app.isctcompanion.design.errorText
import app.isctcompanion.design.t
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** The process owns the work. Only the page that requested it should pop
 * when it finishes, including a new instance of that page after rotation. */
internal class DeviceReset(
    private val scope: CoroutineScope,
    private val notices: AppNotices,
    private val clear: suspend (ResetRequest) -> Unit,
    private val restoreCloud: suspend (List<CloudProvider>) -> Unit,
) {
    var busy by mutableStateOf(false)
        private set
    var completedPage by mutableStateOf<String?>(null)
        private set
    private data class Failure(val page: String, val message: String)
    private var failure by mutableStateOf<Failure?>(null)

    fun failureFor(page: String): String? = failure?.takeIf { it.page == page }?.message

    fun start(page: String, request: ResetRequest, restore: List<CloudProvider>) {
        if (busy || completedPage == page) return
        busy = true
        failure = null
        scope.launch {
            try {
                resultOf { clear(request) }.onFailure {
                    val reason = errorText(it).ifEmpty { t("settings.reset.failed") }
                    failure = Failure(page, reason)
                    return@launch
                }
                val message = when {
                    request != ResetRequest.Everything -> "settings.reset.caches.done"
                    restore.isEmpty() -> "settings.reset.full.done"
                    resultOf { restoreCloud(restore) }.isFailure -> "settings.reset.full.restoreFailed"
                    else -> "settings.reset.full.done"
                }
                completedPage = page
                notices.show(t(message))
            } finally {
                busy = false
            }
        }
    }
}
