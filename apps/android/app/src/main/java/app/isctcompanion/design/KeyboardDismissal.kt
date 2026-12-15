package app.isctcompanion.design

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager

/** Not `detectTapGestures`, which consumes the tap: an `AndroidView` inside
 * would lose it. `composed`, because a dialog's window has its own focus
 * manager, not the caller's. */
fun Modifier.tapClearsFocus(): Modifier = composed {
    val focus = LocalFocusManager.current
    pointerInput(focus) {
        awaitEachGesture {
            awaitFirstDown()
            if (waitForUpOrCancellation() != null) focus.clearFocus()
        }
    }
}
