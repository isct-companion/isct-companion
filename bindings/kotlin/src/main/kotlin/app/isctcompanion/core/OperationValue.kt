package app.isctcompanion.core

import kotlinx.coroutines.CancellationException

/** Coroutine cancellation detaches the waiter; Core retains admitted work. */
suspend fun Operation.value(): OperationResult = try {
    awaitResult()
} catch (error: CancellationException) {
    detach()
    throw error
}

/** This wait belongs to its coroutine, including the pending Core registration. */
suspend fun Session.awaitDeadline(deadline: Deadline, foregroundOnly: Boolean = true): Boolean {
    return try {
        subscribeDeadline(deadline, foregroundOnly).use { subscription ->
            try {
                subscription.next() is StreamUpdate.Due
            } finally {
                subscription.unsubscribe()
            }
        }
    } catch (_: SdkException.Closed) {
        false
    }
}
