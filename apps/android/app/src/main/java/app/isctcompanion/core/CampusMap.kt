package app.isctcompanion.core

import app.isctcompanion.design.errorText
import android.util.Log
import kotlinx.coroutines.CancellationException

/** What opening Core's campus map page answered. */
sealed interface CampusMapOpening {
    data class Ready(val scene: CampusMapScene) : CampusMapOpening

    /** No map file is stored yet: it comes with the data updates. */
    data object Missing : CampusMapOpening

    data class Failed(val message: String) : CampusMapOpening
}

/** Core's map page: opened on a room or to browse, then driven by intents. */
class CampusMap internal constructor(private val core: CoreClient) {
    /** Whether Core can place the room on the locally stored map. Without a
     * stored map it cannot. */
    suspend fun has(room: String): Boolean = try {
        core.call { it.campusMapHas(room) }
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        if (error.sdkCode != ErrorCode.UNAVAILABLE) Log.w("isct", "campus map has", error)
        false
    }

    /** Opens the page on a room string, or on none to browse. */
    suspend fun open(room: String?): CampusMapOpening = try {
        CampusMapOpening.Ready(core.call { it.campusMapOpen(room) })
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        if (error.sdkCode == ErrorCode.UNAVAILABLE) CampusMapOpening.Missing
        else CampusMapOpening.Failed(errorText(error))
    }

    /** One intent on an open page; null when nothing drawn changed or the page
     * is gone. A failure is logged: the page keeps its last scene. */
    suspend fun send(page: ULong, hash: String, intent: CampusMapIntent): CampusMapScene? = try {
        core.call { it.campusMapSend(page, hash, intent) }
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Log.w("isct", "campus map send", error)
        null
    }

    /** What a search's text names; Core echoes the text so the page can drop
     * answers to text since changed. */
    suspend fun search(page: ULong, query: String): CampusMapSearch = core.call { it.campusMapSearch(page, query) }

    /** Sends one floor photo to the maintainers' inbox. */
    suspend fun uploadPhoto(buildingId: String, jpeg: ByteArray) {
        core.carryOut { it.campusMapUploadPhoto(buildingId, jpeg) }
    }

    /** Drops the page, and its open if it is still loading. */
    fun close() {
        core.session?.campusMapClose()
    }
}
