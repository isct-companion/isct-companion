package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.setValue
import app.isctcompanion.design.Format
import java.time.LocalDate
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** The pager keeps its last answer for each Monday while Core recomputes it. */
internal class TimetableWeeks {
    private val reads = ScheduleReads()
    private val shown = mutableStateMapOf<LocalDate, TimetablePage>()
    private val fresh = mutableSetOf<LocalDate>()
    /** The read that wrote [shown] last, with Core's digest of its answer. */
    private var lastWrite: Triple<LocalDate, UByte, String>? = null
    var revision by mutableLongStateOf(0L)
        private set

    operator fun get(monday: LocalDate): TimetablePage? = shown[monday]

    /** A week on screen reads again when a commit touched what it read, or
     * when its last read did not finish. */
    fun invalidateIfChanged(session: Session) {
        if (shown.isNotEmpty() && (fresh.isEmpty() || !reads.current(session))) invalidate()
    }

    fun invalidate(discard: Boolean = false) {
        reads.invalidate()
        fresh.clear()
        revision++
        if (discard) {
            shown.clear()
            lastWrite = null
        }
    }

    suspend fun week(
        monday: LocalDate,
        session: Session,
        read: suspend (WorkspaceQuery) -> ScheduleSnapshot,
    ): TimetablePage? {
        if (monday in fresh && reads.current(session)) return shown[monday]

        val generation = reads.generation
        // A cold read fills the swipe window. Refreshes cover the pages visible while swiping.
        val reach: UByte = if (shown[monday] == null) 4u else 1u
        val query = WorkspaceQuery.TimetableWeeks(Format.civil(monday), reach)

        while (generation == reads.generation) {
            val snapshot = read(query)
            currentCoroutineContext().ensureActive()
            val weeks = (snapshot.values.single() as WorkspaceQueryResult.TimetableWeeks).v1
            val previousVersion = reads.publishedVersion
            if (!reads.accept(snapshot, generation, session)) continue

            // A commit may already be visible to Core before its event arrives.
            if (reads.publishedVersion != previousVersion) fresh.clear()
            val loaded = weeks.associateBy { LocalDate.parse(it.monday) }
            // The same read answering as it did when it wrote last keeps its
            // weeks' instances: pages compare them by identity, so new equal
            // ones would recompose them all.
            val write = Triple(monday, reach, snapshot.hashes.single())
            if (write != lastWrite) {
                shown.putAll(loaded)
                lastWrite = write
            }
            fresh.addAll(loaded.keys)
            return shown[monday]
        }
        return null
    }
}
