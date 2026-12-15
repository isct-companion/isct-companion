package app.isctcompanion.design

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager

/** A tap on an empty part of a page, sheet or dialog leaves the field being
 * edited, which puts the keyboard away. Fields and buttons take their own
 * taps, so they act at once and the keyboard stays for them.
 *
 * Not `detectTapGestures`, which consumes the tap: an `AndroidView` inside (a
 * page drawn as HTML) would then lose it. `composed` reads the focus manager
 * where the modifier lands: a dialog's window has its own, not the caller's. */
fun Modifier.tapClearsFocus(): Modifier = composed {
    val focus = LocalFocusManager.current
    pointerInput(focus) {
        awaitEachGesture {
            awaitFirstDown()
            if (waitForUpOrCancellation() != null) focus.clearFocus()
        }
    }
}
