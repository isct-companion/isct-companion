package app.isctcompanion.design

import android.util.Log
import app.isctcompanion.core.CoreFailure
import app.isctcompanion.core.errorCopyKey
import app.isctcompanion.core.sdkFailure

/** The copy to show for an error: an SDK failure's is its code's. */
fun errorText(error: Throwable): String {
    Log.w("isct", "core error", error)
    return error.sdkFailure?.let(::errorText) ?: error.message ?: error.toString()
}

fun errorText(failure: CoreFailure): String =
    t(errorCopyKey(failure.code), *failure.params.toList().toTypedArray())
