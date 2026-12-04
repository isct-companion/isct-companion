package app.isctcompanion.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import app.isctcompanion.LocalModel
import app.isctcompanion.core.ScreenTime
import app.isctcompanion.core.Session
import app.isctcompanion.core.clockOffsetMs
import java.time.Instant

private val clockOffset = clockOffsetMs()
internal fun screenNow(): Instant = Instant.now().plusMillis(clockOffset)

internal suspend fun Session.waitForScreen(time: ScreenTime): Boolean {
    val wait = screenWait(time)
    try {
        return wait.reached()
    } finally {
        wait.cancel()
        wait.close()
    }
}

@Composable
fun rememberMinute(): Instant {
    val session = LocalModel.current.session
    var now by remember { mutableStateOf(screenNow()) }
    LaunchedEffect(session) {
        if (session != null) {
            now = screenNow()
            while (session.waitForScreen(ScreenTime.Minute)) now = screenNow()
        }
    }
    return now
}

@Composable
fun LaunchedAt(at: Instant?, block: suspend () -> Unit) {
    val session = LocalModel.current.session
    val action by rememberUpdatedState(block)
    LaunchedEffect(session, at) {
        if (at != null && session?.waitForScreen(ScreenTime.At(at.toEpochMilli())) == true) action()
    }
}
