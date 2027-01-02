package app.isctcompanion.core

import android.content.Context
import app.isctcompanion.BackgroundWake
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Wakes Core when its directive says so: a timer while the app is in front,
 * WorkManager requests while it is not (`approach/core-deadline-plan`). */
internal class CoreWake(private val context: Context, private val scope: CoroutineScope, private val core: CoreClient) {
    private var directive: WakeDirective? = null
    /** The one timer for Core's next deadline. */
    private var timer: Job? = null

    /** Takes Core's directive, unless an older one. */
    fun follow(next: WakeDirective) {
        val current = directive
        if (current != null && current.revision >= next.revision) return
        directive = next
        if (inFront()) arm() else scope.launch { schedule() }
    }

    /** Asks Core for the directive, after a start or a missed event. */
    fun read() {
        runCatching { core.session?.wakeDirective() }.getOrNull()?.let(::follow)
    }

    /** One job sleeps until the directive's deadline and tells Core; the next
     * directive arms it again. */
    fun arm() {
        disarm()
        val session = core.session ?: return
        val directive = directive ?: return
        val at = directive.at ?: return
        timer = scope.launch {
            while (true) {
                val wait = wakeDelayMs(at)
                if (wait == 0L) break
                delay(wait)
            }
            runCatching { session.deadlineReached(directive.revision) }
        }
    }

    fun disarm() {
        timer?.cancel()
        timer = null
    }

    suspend fun schedule() = BackgroundWake.schedule(context, directive)
}
