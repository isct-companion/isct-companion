package app.isctcompanion.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import app.isctcompanion.LocalModel
import app.isctcompanion.core.Deadline
import app.isctcompanion.core.awaitDeadline
import app.isctcompanion.core.clockOffsetMs
import java.time.Instant

private val clockOffset = clockOffsetMs()
internal fun screenNow(): Instant = Instant.now().plusMillis(clockOffset)

@Composable
fun rememberMinute(): Instant {
    val session = LocalModel.current.session
    var now by remember { mutableStateOf(screenNow()) }
    LaunchedEffect(session) {
        if (session != null) {
            now = screenNow()
            while (session.awaitDeadline(Deadline.Minute)) now = screenNow()
        }
    }
    return now
}

@Composable
fun LaunchedAt(at: String?, block: suspend () -> Unit) {
    val session = LocalModel.current.session
    val action by rememberUpdatedState(block)
    LaunchedEffect(session, at) {
        if (at != null && session?.awaitDeadline(Deadline.At(at)) == true) action()
    }
}
