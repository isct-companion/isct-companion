package app.isctcompanion.design

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.LoadParams
import android.graphics.pdf.PdfRenderer
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** PdfRenderer owns its descriptor and allows one open page. Closing waits
 * for any page being rendered by the reader or print preview. */
internal class PdfPages private constructor(private val renderer: PdfRenderer) {
    private val lock = Mutex()

    suspend fun ratios(): List<Float> = withContext(Dispatchers.IO) {
        lock.withLock {
            (0 until renderer.pageCount).map { index ->
                renderer.openPage(index).use { it.width.toFloat() / it.height.coerceAtLeast(1) }
            }
        }
    }

    suspend fun render(index: Int, width: Int): Bitmap = withContext(Dispatchers.IO) {
        lock.withLock {
            renderer.openPage(index).use { page ->
                val height = (width.toLong() * page.height / page.width.coerceAtLeast(1)).toInt().coerceAtLeast(1)
                Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also {
                    it.eraseColor(Color.WHITE)
                    page.render(it, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                }
            }
        }
    }

    suspend fun close() = lock.withLock { renderer.close() }

    companion object {
        fun open(file: File, password: String?): PdfPages {
            val descriptor = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
            try {
                val renderer = if (password != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
                    PdfRenderer(descriptor, LoadParams.Builder().setPassword(password).build())
                } else {
                    PdfRenderer(descriptor)
                }
                return PdfPages(renderer)
            } catch (error: Exception) {
                descriptor.close()
                throw error
            }
        }
    }
}

@Composable
internal fun rememberPdfPages(file: File, password: String? = null): Result<PdfPages>? {
    val document by produceState<Result<PdfPages>?>(null, file, password) {
        value = null
        var opened: Result<PdfPages>? = null
        try {
            withContext(Dispatchers.IO) { opened = runCatching { PdfPages.open(file, password) } }
            value = opened
            awaitCancellation()
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { opened?.getOrNull()?.close() }
        }
    }
    return document
}
