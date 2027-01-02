package app.isctcompanion.core

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The campus printer: whether a print would go through, and the one print
 * Core keeps from preparing its file to delivery. */
class CampusPrinter internal constructor(private val core: CoreClient) {
    /** Core verifies the student ID and tries the printer; null when the
     * check itself failed. */
    suspend fun state(): CampusPrinterState? = try {
        withContext(Dispatchers.IO) { core.call { it.campusPrinterState() } }
    } catch (error: CancellationException) {
        throw error
    } catch (_: Exception) {
        null
    }

    fun progress(): CampusPrintProgress = core.session?.campusPrintProgress() ?: CampusPrintProgress.Idle

    /** Closes the result of print [id]. */
    fun acknowledge(id: ULong) {
        core.session?.acknowledgeCampusPrint(id)
    }

    /** Null when Core cannot take a print now. */
    fun print(source: NativePrintSource, job: CampusPrintJob): Operation? =
        runCatching { core.session?.campusPrint(source, job) }.getOrNull()
}
