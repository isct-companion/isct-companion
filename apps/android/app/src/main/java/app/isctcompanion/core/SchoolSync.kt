package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Core's sync planner: what it runs and last read, and the facts and wishes
 * it is told. Core decides what is due; nothing here waits for a read. */
class SchoolSync internal constructor(private val core: CoreClient) {
    /** Core's runs and sources, rendered as they are. */
    var snapshot: SyncSnapshot? by mutableStateOf(null)
        private set

    fun source(source: SyncSource): SourceView? = snapshot?.sources?.firstOrNull { it.source == source }

    /** The view now on screen, so Core reads what it shows first. */
    fun open(view: SyncView) = hint(Hint.Open(view))

    /** Pull to refresh: the snapshot shows what Core reads for it. */
    fun refresh(scope: SyncScope = SyncScope.Everything) = hint(Hint.Refresh(scope))

    fun retry(plan: RetryPlan) = plan.scopes.forEach(::refresh)

    /** Core logs a hint it cannot take; there is nothing to show for one. */
    internal fun hint(hint: Hint) {
        runCatching { core.session?.syncHint(hint) }
    }

    /** On start and after a missed stream; events carry every later one. */
    internal suspend fun read() {
        core.peek { it.syncSnapshot() }?.let(::show)
    }

    /** A read that started before a newer event does not replace it. */
    internal fun show(next: SyncSnapshot) {
        val shown = snapshot
        if (shown == null || next.generation >= shown.generation) snapshot = next
    }
}
