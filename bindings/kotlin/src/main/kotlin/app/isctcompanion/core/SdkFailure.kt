package app.isctcompanion.core

/**
 * A failure this shell raises into Core. [detail] is for the log only; the
 * person sees the copy of [code].
 */
fun sdkFailure(code: ErrorCode, detail: String): SdkException =
    SdkException.Failed(CoreFailure(code, emptyMap(), detail))

/** What a call on a closed session ends with. */
fun sessionClosed(): SdkException = sdkFailure(ErrorCode.STOPPED, "The session is closed.")

/** The failure an SDK call ended with; null for an error of another kind. */
val Throwable.sdkFailure: CoreFailure?
    get() = (this as? SdkException.Failed)?.failure

val Throwable.sdkCode: ErrorCode?
    get() = sdkFailure?.code
