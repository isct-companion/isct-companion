package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.isctcompanion.design.AppNotices
import app.isctcompanion.design.Format
import app.isctcompanion.shared.screenNow
import java.time.Instant
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.launch

/** How the model's subjects read and write through the one open session, which
 * is [AppModel]'s to open. [readAgain] renews what the pages share after a
 * write; `force` renews all of it, whatever Core says changed. */
internal class CoreClient(
    private val scope: CoroutineScope,
    val notices: AppNotices,
    private val readAgain: suspend (force: Boolean) -> Unit,
) {
    var session: Session? = null

    /** Bumped whenever a commit may have changed what a screen shows. Open
     * screens then ask [held], which reads Core again only when a commit
     * touched what that screen read. */
    var contentRevision: Int by mutableIntStateOf(0)
        private set

    /** Undo for the last change that offers one (a hide, a lesson change). */
    var undo: UndoAction? by mutableStateOf(null)
        private set

    /** Core's answers to the screens' queries, until Core says what they read
     * changed (`approach/frontend-query-cache`, as the desktop's query
     * cache): a screen asks again only when one of its own reads moved. */
    private val answers = mutableMapOf<String, Answer>()

    /** [validUntil]: when it changes with time alone (Core's `validUntil`). */
    private class Answer(
        val value: WorkspaceQueryResult,
        val reads: List<WorkspaceChange>,
        val seq: ULong,
        val hash: String,
        val validUntil: Instant?,
    )

    // Reads

    /** Calls Core; a session not opened or already closed is a failure like any other. */
    suspend fun <T> call(work: suspend (Session) -> T): T = work(session ?: throw sessionClosed())

    /** [call] for a state Core also announces in events: a failed read keeps
     * what is shown until the next one. */
    suspend fun <T> peek(work: suspend (Session) -> T): T? = try {
        call(work)
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        null
    }

    /** Core's answer to one query, read each time. */
    suspend inline fun <reified A : WorkspaceQueryResult> ask(query: WorkspaceQuery): A =
        call { it.scheduleQuery(listOf(query)) }.values.single() as A

    /** [query]'s answer, kept under [key] until Core says it changed. */
    suspend inline fun <reified A : WorkspaceQueryResult> held(key: String, query: WorkspaceQuery): A =
        heldAnswer(key, query) as A

    /** The answer held under [key] while no commit since it was read touched
     * what it read and its time has not come, else Core's; an answer whose
     * digest is unchanged keeps the held value. [key] leaves out the moment a
     * query carries; a forced refresh (a boundary, the app coming back)
     * empties the answers. */
    suspend fun heldAnswer(key: String, query: WorkspaceQuery): WorkspaceQueryResult = call { session ->
        val held = answers[key]
        if (held != null &&
            held.validUntil?.isAfter(screenNow()) != false &&
            session.readVersion(held.reads) <= held.seq
        ) {
            return@call held.value
        }

        val snapshot = session.scheduleQuery(listOf(query))
        val value = snapshot.values.single()
        val hash = snapshot.hashes.single()
        val shown = if (held?.hash == hash) held.value else value
        answers[key] = Answer(shown, snapshot.reads, snapshot.seq, hash, snapshot.validUntil?.let(Format::date))
        shown
    }

    fun contentChanged(force: Boolean) {
        contentRevision += 1
        if (force) answers.clear()
    }

    // Writes

    /** What a control without a form asks for: it goes on when the page that
     * asked is left (a pin or hide takes its own row out of the list), and a
     * failure shows over whichever page is open. Whether Core took it. */
    fun change(intent: WorkspaceIntent, undoing: UndoAction? = null): Deferred<Boolean> = scope.async {
        notices.attempt {
            commit(intent)
            if (undoing != null) undo = undoing
        }
    }

    /** What a form saves: it goes on when the form is left, and a failure is
     * the form's to show. */
    suspend fun save(intent: WorkspaceIntent, undoing: UndoAction? = null) = finish {
        commit(intent)
        if (undoing != null) undo = undoing
    }

    /** A change Core makes outside the workspace's intents (a sign-in, a cloud
     * copy, the past-exam service): it goes on like a form's. */
    suspend fun <T> carryOut(work: suspend (Session) -> T): T = finish { call(work) }

    /** Runs [work] to its end though the page that asked for it is left:
     * stopping Core halfway would leave the change half made. */
    private suspend fun <T> finish(work: suspend () -> T): T {
        val running = scope.async { work() }
        try {
            return running.await()
        } catch (left: CancellationException) {
            // Nobody is there to show a failure any more.
            scope.launch { notices.attempt { running.await() } }
            throw left
        }
    }

    /** Undo: commits the intent that puts back what the change replaced. */
    fun applyUndo(operation: UndoAction) {
        if (undo != operation) return
        undo = null
        change(operation.intent)
    }

    fun dismissUndo(operation: UndoAction) {
        if (undo == operation) undo = null
    }

    /** Commits one intent, then reads again; after a failure too, since
     * another device may have changed the row the screen showed. */
    private suspend fun commit(intent: WorkspaceIntent) {
        try {
            call { it.commit(intent) }
        } catch (error: Exception) {
            readAgain(true)
            throw error
        }
        readAgain(false)
    }
}

/** A change the snackbar offers to undo: what it says, and the intent that
 * puts back what the change replaced. */
data class UndoAction(val text: String, val intent: WorkspaceIntent, val id: UUID = UUID.randomUUID())
