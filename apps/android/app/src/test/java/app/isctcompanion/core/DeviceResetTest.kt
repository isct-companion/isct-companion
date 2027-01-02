package app.isctcompanion.core

import app.isctcompanion.design.AppNotices
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceResetTest {
    @Test
    fun recreatingThePageDuringRestoreCannotClearTheDeviceAgain() = runBlocking {
        // Only the timing of the two device operations is under test. Hold
        // the pull open without clearing any real data or signing in to Drive.
        val pulling = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        var clears = 0
        val notices = AppNotices()
        val reset = DeviceReset(
            this, notices,
            clear = { clears++ },
            restoreCloud = {
                pulling.complete(Unit)
                release.await()
            },
        )
        val providers = listOf(CloudProvider.GOOGLE_DRIVE)
        reset.start("original", ResetRequest.Everything, providers)
        withTimeout(2_000) { pulling.await() }
        assertTrue(reset.busy)
        assertNull(reset.completedPage)
        // Both a restored page and another route must join the same lock.
        reset.start("original", ResetRequest.Everything, providers)
        reset.start("another", ResetRequest.SchoolCaches(false, false), emptyList())
        yield()
        assertEquals(1, clears)
        assertNull(notices.feedback)
        release.complete(Unit)
        yield()
        assertFalse(reset.busy)
        assertEquals("original", reset.completedPage)
        assertEquals("settings.reset.full.done", notices.feedback?.text)
    }
}
