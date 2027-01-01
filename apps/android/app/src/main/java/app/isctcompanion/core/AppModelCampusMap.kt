package app.isctcompanion.core

import app.isctcompanion.design.t
import android.util.Log
import kotlinx.coroutines.CancellationException
import app.isctcompanion.core.AppModel.Companion.describe

// Campus map

/** Whether Core can place the course on the locally stored map. */
internal suspend fun AppModel.campusMapHas(room: String): Boolean {
    val session = session ?: return false
    return try {
        session.campusMapHas(room)
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        if (error.sdkCode != ErrorCode.UNAVAILABLE) Log.w("isct", "campus map has", error)
        false
    }
}

/** Opens Core's map page on a room string, or on none to browse. */
internal suspend fun AppModel.campusMapOpen(room: String?): CampusMapOpening {
    val session = session ?: return CampusMapOpening.Failed(t("error.internal"))
    return try {
        CampusMapOpening.Ready(session.campusMapOpen(room))
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        if (error.sdkCode == ErrorCode.UNAVAILABLE) CampusMapOpening.Missing
        else CampusMapOpening.Failed(describe(error))
    }
}

/** One intent on an open map page; null when nothing drawn changed or
 * the page is gone. A failure is logged: the page keeps its last scene. */
/** Sends one floor photo to the maintainers' inbox; `null` once stored,
 * else what to show. */
internal suspend fun AppModel.campusMapUploadPhoto(buildingId: String, jpeg: ByteArray): String? {
    val session = session ?: return t("error.internal")
    return try {
        session.campusMapUploadPhoto(buildingId, jpeg)
        null
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Log.w("isct", "campus map photo", error)
        describe(error)
    }
}

internal suspend fun AppModel.campusMapSend(page: ULong, hash: String, intent: CampusMapIntent): CampusMapScene? {
    val session = session ?: return null
    return try {
        session.campusMapSend(page, hash, intent)
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Log.w("isct", "campus map send", error)
        null
    }
}

/** What a map search's text names; Core echoes the text so the page can
 * drop answers to text since changed. A failure carries the text to show. */
internal suspend fun AppModel.campusMapSearch(page: ULong, query: String): Result<CampusMapSearch> {
    val session = session ?: return Result.failure(IllegalStateException(t("error.internal")))
    return try {
        Result.success(session.campusMapSearch(page, query))
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Result.failure(IllegalStateException(describe(error)))
    }
}

/** Drops Core's map page, and its open if it is still loading. */
internal fun AppModel.campusMapClose() {
    session?.campusMapClose()
}
