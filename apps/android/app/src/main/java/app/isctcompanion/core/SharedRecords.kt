package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.isctcompanion.design.Format
import app.isctcompanion.design.Localizer
import app.isctcompanion.design.errorText
import app.isctcompanion.shared.screenNow
import app.isctcompanion.shared.waitUntil
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** What most pages show, kept current together: today, the assignments, the
 * settings and the quarters. [readAgain] asks for all of it once more. */
class SharedRecords internal constructor(private val scope: CoroutineScope, private val readAgain: () -> Unit) {
    var today: TodayView? by mutableStateOf(null)
        private set
    var board: AssignmentBoard? by mutableStateOf(null)
        private set
    var announcements: AnnouncementsView? by mutableStateOf(null)
        private set
    var periods: List<TeachingPeriod> by mutableStateOf(emptyList())
        private set
    var currentTerm: String? by mutableStateOf(null)
        private set
    var allTerms: List<String> by mutableStateOf(emptyList())
        private set
    /** Course id → Core's display colour, identical on every surface. */
    var colors: Map<String, String> by mutableStateOf(emptyMap())
        private set
    private var shownPreferences by mutableStateOf<Preferences?>(null)
    /** The settings the screens show, typed (`WorkspaceQuery.Preferences`). */
    var preferences: Preferences?
        get() = shownPreferences
        private set(value) {
            shownPreferences = value
            Localizer.use(value?.locale.orEmpty())
        }
    /** Why these could not be read again; they keep what they had. */
    var failure: String? by mutableStateOf(null)
        private set

    private val reads = ScheduleReads()
    /** Core's digests of the views as shown, by query. */
    private var hashes: List<String> = emptyList()
    private var boundaryJob: Job? = null

    fun retry() {
        failure = null
        readAgain()
    }

    internal fun refresh(session: Session, force: Boolean): Job {
        if (force) reads.invalidate()
        return reads.refresh(scope, session, { read(session, it) }, { failure = errorText(it) })
    }

    private suspend fun read(session: Session, generation: Long) {
        val now = screenNow().toString()
        val result = session.scheduleQuery(
            listOf(
                WorkspaceQuery.Preferences, WorkspaceQuery.Today(now),
                WorkspaceQuery.AssignmentBoard(now, null), WorkspaceQuery.TeachingPeriods, WorkspaceQuery.Announcements,
            ),
        )
        val overview = readOverview(session)
        val snapshot = if (overview == null) result else result.copy(reads = (result.reads + overview.reads).distinct())
        val boundary = result.values.filterIsInstance<WorkspaceQueryResult.Today>().firstOrNull()?.v1?.nextBoundary
        // Today turned while it was read: the caller reads once more.
        if (Format.date(boundary)?.isAfter(screenNow()) == false) return
        if (!reads.accept(snapshot, generation, session)) return

        // Everything is shown before the next suspension.
        show(result)
        (overview?.values?.firstOrNull() as? WorkspaceQueryResult.WorkspaceOverview)?.v1?.let { view ->
            colors = view.colors
            currentTerm = view.currentTerm
            allTerms = view.allTerms
        }
        failure = null
        waitForBoundary()
    }

    /** Null on a new install, which may have no term for an overview yet. */
    private suspend fun readOverview(session: Session): ScheduleSnapshot? = try {
        session.scheduleQuery(listOf(WorkspaceQuery.WorkspaceOverview("")))
    } catch (error: CancellationException) {
        throw error
    } catch (_: SdkException) {
        null
    }

    /** A view whose digest Core reports unchanged is not set again. */
    private fun show(result: ScheduleSnapshot) {
        result.values.forEachIndexed { index, value ->
            if (hashes.getOrNull(index) == result.hashes[index]) return@forEachIndexed
            when (value) {
                is WorkspaceQueryResult.Preferences -> preferences = value.v1
                is WorkspaceQueryResult.Today -> today = value.v1
                is WorkspaceQueryResult.AssignmentBoard -> board = value.v1
                is WorkspaceQueryResult.TeachingPeriods -> periods = value.v1
                is WorkspaceQueryResult.Announcements -> announcements = value.v1
                else -> Unit
            }
        }
        hashes = result.hashes.take(result.values.size)
    }

    /** Reads again when today next turns (a class starts, one ends), while
     * the app is in front. */
    private fun waitForBoundary() {
        stopWaiting()
        if (!inFront()) return
        val at = Format.date(today?.nextBoundary) ?: return
        boundaryJob = scope.launch {
            waitUntil(at)
            reads.invalidate()
            readAgain()
        }
    }

    internal fun stopWaiting() {
        boundaryJob?.cancel()
    }
}

/** Whether an activity is in front; WorkManager can start the process without one. */
internal fun inFront(): Boolean =
    ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
