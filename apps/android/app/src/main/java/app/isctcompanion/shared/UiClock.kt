package app.isctcompanion.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.rememberUpdatedState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.isctcompanion.core.clockOffsetMs
import app.isctcompanion.design.Format
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.delay

private val clockOffset = clockOffsetMs()

/** The app's one wall clock, Core's (`app_core::clock`), as iOS's `AppClock.now`. */
internal fun screenNow(): Instant = Instant.now().plusMillis(clockOffset)

/** The system clock's reading when Core's clock reaches [at], for system
 * schedulers such as AlarmManager. */
internal fun systemTime(at: Instant): Instant = at.minusMillis(clockOffset)

internal suspend fun waitUntil(at: Instant) {
    val remaining = Duration.between(screenNow(), at)
    if (!remaining.isNegative && !remaining.isZero) delay(remaining.toMillis() + 1)
}

@Composable
fun rememberMinute(): Instant {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val now by produceState(screenNow(), lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                value = screenNow()
                delay(60_000L - Math.floorMod(value.toEpochMilli(), 60_000L))
            }
        }
    }
    return now
}

@Composable
fun LaunchedAt(at: String?, block: suspend () -> Unit) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val action by rememberUpdatedState(block)
    LaunchedEffect(at, lifecycle) {
        val deadline = Format.date(at) ?: return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            waitUntil(deadline)
            action()
        }
    }
}
