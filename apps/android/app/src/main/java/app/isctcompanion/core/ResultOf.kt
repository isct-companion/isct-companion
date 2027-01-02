package app.isctcompanion.core

import kotlinx.coroutines.CancellationException

/** What [work] gave, or why it failed. Leaving while it runs is neither, which
 * `runCatching` around a suspending call would report as a failure. */
internal inline fun <T> resultOf(work: () -> T): Result<T> = try {
    Result.success(work())
} catch (left: CancellationException) {
    throw left
} catch (error: Exception) {
    Result.failure(error)
}
