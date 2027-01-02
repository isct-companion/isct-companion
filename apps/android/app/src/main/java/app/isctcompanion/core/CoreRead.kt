package app.isctcompanion.core

import app.isctcompanion.design.errorText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import app.isctcompanion.LocalModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** One of Core's answers as a screen shows it: loading, a value or a failure.
 * The value stays while it is read again and after a read that failed, so a
 * page can show both what it had and why it is not newer. */
@Stable
class CoreRead<T> internal constructor() {
    var value: T? by mutableStateOf(null)
        private set
    /** Core answered at least once: a null [value] is then its answer. */
    var answered by mutableStateOf(false)
        private set
    /** Why the last read failed, in words to show. */
    var failure: String? by mutableStateOf(null)
        private set
    internal var attempt by mutableIntStateOf(0)
        private set

    val loading: Boolean get() = !answered && failure == null

    fun readAgain() {
        failure = null
        attempt++
    }

    internal suspend fun load(read: suspend () -> T) {
        try {
            val answer = read()
            // The screen asks for something else by now.
            currentCoroutineContext().ensureActive()
            value = answer
            answered = true
            failure = null
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            failure = errorText(error)
        }
    }
}

/** Reads from Core for as long as the caller is shown, and again whenever a
 * commit may have changed the answer. [subject] is everything [read] asks
 * about: another subject starts from nothing, and the answer to the former one
 * is dropped. A change of [follows] alone asks again and keeps the value
 * meanwhile, as results do while more of a search is typed. Nothing is read
 * until [enabled]. Remote reads set [followsWorkspace] to false and name
 * the changes that affect them in [follows]. */
@Composable
fun <T> rememberCoreRead(
    vararg subject: Any?,
    follows: Any? = null,
    enabled: Boolean = true,
    followsWorkspace: Boolean = true,
    read: suspend (AppModel) -> T,
): CoreRead<T> {
    val model = LocalModel.current
    val state = remember(*subject) { CoreRead<T>() }
    val latestRead by rememberUpdatedState(read)
    val revision = if (followsWorkspace) model.contentRevision else null
    LaunchedEffect(state, follows, enabled, revision, state.attempt) {
        if (enabled) state.load { latestRead(model) }
    }
    return state
}
