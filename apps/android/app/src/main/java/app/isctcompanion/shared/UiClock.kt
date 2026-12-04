package app.isctcompanion.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.flowWithLifecycle
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.shareIn
import kotlinx.coroutines.flow.update

/** The shell's one screen clock, for redrawing what is in front. Screens that
 * show the time follow its ticks ([rememberMinute]); a wait for an instant Core
 * gave (a deadline label's `nextChangeAt`, Today's `nextBoundary`) registers
 * that instant while it waits ([LaunchedAt], [until]). One ticker sleeps until
 * the nearest minute boundary or registered instant and ticks, and each wait
 * that came due runs. Core decides every "when"; this only redraws. Nothing
 * sleeps while no screen is started, and each sleep is measured again from the
 * wall clock when one starts, since `delay` counts uptime, which stops in deep
 * sleep. */
object UiClock {
    /** The instants waits are registered for, one entry per wait. */
    private val wakes = MutableStateFlow<List<Instant>>(emptyList())

    /** The time now, then at each minute boundary and registered instant: one
     * ticker shared by every collector, stopped with the last one. */
    val ticks: Flow<Instant> = channelFlow {
        send(Instant.now())
        wakes.collectLatest { instants ->
            while (true) {
                val now = Instant.now()
                val minute = Instant.ofEpochMilli(now.toEpochMilli() - now.toEpochMilli() % 60_000 + 60_000)
                val next = instants.filter { it.isAfter(now) && it.isBefore(minute) }.minOrNull() ?: minute
                delay(maxOf(1L, Duration.between(now, next).toMillis()))
                send(Instant.now())
            }
        }
    }.shareIn(MainScope(), SharingStarted.WhileSubscribed(replayExpirationMillis = 0), replay = 1)

    /** Suspends until [at] has passed, counting only while [lifecycle] is
     * started; a wait that ran out while it was stopped ends when it starts. */
    suspend fun until(at: Instant, lifecycle: Lifecycle) {
        wakes.update { it + at }
        try {
            ticks.flowWithLifecycle(lifecycle).first { !Instant.now().isBefore(at) }
        } finally {
            wakes.update { it - at }
        }
    }
}

/** The screen clock's ticks for a screen: advances at each minute while the
 * screen is started. */
@Composable
fun rememberMinute(): Instant = UiClock.ticks.collectAsStateWithLifecycle(Instant.now()).value

/** Runs [block] once [at] has passed, while the screen is started; a wait that
 * ran out while it was stopped fires when it starts again. Restarts when [at]
 * changes; null waits for nothing. */
@Composable
fun LaunchedAt(at: Instant?, block: suspend () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val action by rememberUpdatedState(block)
    LaunchedEffect(at, lifecycle) {
        if (at == null) return@LaunchedEffect
        UiClock.until(at, lifecycle)
        action()
    }
}
