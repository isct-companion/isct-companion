package app.isctcompanion.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.flowWithLifecycle
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.shareIn

/** The shell's one screen clock, for redrawing a screen that is in front:
 * a tick at each minute boundary, and a wake-up at an instant Core gave
 * (a deadline label's `nextChangeAt`, Today's `nextBoundary`). Core decides
 * every "when"; this only redraws. Nothing waits while no screen is started,
 * and each wait is measured again from the wall clock when one starts, since
 * `delay` counts uptime, which stops in deep sleep. */
object UiClock {
    /** The time now, then at each minute boundary: one ticker shared by every
     * collector, stopped with the last one. */
    val minutes: Flow<Instant> = flow {
        while (true) {
            val now = Instant.now()
            emit(now)
            delay(60_000 - now.toEpochMilli() % 60_000)
        }
    }.shareIn(MainScope(), SharingStarted.WhileSubscribed(replayExpirationMillis = 0), replay = 1)

    /** Emits once [at] has passed, at once if it already has. */
    fun reached(at: Instant): Flow<Unit> = flow {
        while (Instant.now().isBefore(at)) delay(maxOf(1L, Duration.between(Instant.now(), at).toMillis()))
        emit(Unit)
    }
}

/** [UiClock.minutes] for a screen: advances at each minute while the screen is
 * started. */
@Composable
fun rememberMinute(): Instant = UiClock.minutes.collectAsStateWithLifecycle(Instant.now()).value

/** Runs [block] once [at] has passed, while the screen is started; a wait that
 * ran out while it was stopped fires when it starts again. Restarts when [at]
 * changes; null waits for nothing. */
@Composable
fun LaunchedAt(at: Instant?, block: suspend () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val action by rememberUpdatedState(block)
    LaunchedEffect(at, lifecycle) {
        if (at == null) return@LaunchedEffect
        UiClock.reached(at).flowWithLifecycle(lifecycle).first()
        action()
    }
}
