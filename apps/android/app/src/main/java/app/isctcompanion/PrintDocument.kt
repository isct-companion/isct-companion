package app.isctcompanion

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color as AndroidColor
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.pdf.PdfDocument
import android.graphics.pdf.PdfRenderer
import android.media.ExifInterface
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.util.Log
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import app.isctcompanion.core.CampusPrintPaper
import app.isctcompanion.core.campusPrinterCapabilities
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.File
import java.io.IOException
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** A document larger than Core takes (`maxDocumentBytes`): not read whole,
 * and not sent. */
internal class DocumentTooLarge : IOException()

/** The most Core sends in one job. */
internal fun maxDocumentBytes(): Long =
    campusPrinterCapabilities().maxDocumentBytes.toLong()

/** A reader-owned file or a bounded cache copy of an external share. [pages] is 0 when a PDF's pages
 * cannot be counted (one locked with a password): it prints whole. */
internal class PrintDocument(
    val file: File,
    val name: String,
    val isPdf: Boolean,
    val pages: Int,
    val landscape: Boolean,
    private val temporary: Boolean,
) {
    // The screen and a reader on Rust's blocking pool may overlap.
    private var owners = 1
    @Synchronized fun retain() { owners++ }
    @Synchronized fun release() {
        owners--
        if (temporary && owners == 0) file.delete()
    }
}

internal sealed interface LoadedPrintDocument {
    data object Loading : LoadedPrintDocument
    data class Ready(val document: PrintDocument) : LoadedPrintDocument
    data object Unsupported : LoadedPrintDocument
    data object TooLarge : LoadedPrintDocument
}

internal fun loadPrintDocument(context: Context, uri: Uri?, localFile: File?, given: String?): LoadedPrintDocument {
    var temporary: File? = null
    try {
        val file = localFile ?: run {
            if (uri == null) return LoadedPrintDocument.Unsupported
            val root = File(context.cacheDir, "print-share").apply { mkdirs() }
            root.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > DAY_MS }?.forEach { it.deleteRecursively() }
            val copy = File.createTempFile("print-", null, root)
            temporary = copy
            val limit = maxDocumentBytes()
            val source = context.contentResolver.openInputStream(uri) ?: return LoadedPrintDocument.Unsupported
            source.use { input ->
                copy.outputStream().use { output ->
                    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                    var remaining = limit
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        remaining -= count
                        if (remaining < 0) return LoadedPrintDocument.TooLarge
                        output.write(buffer, 0, count)
                    }
                }
            }
            copy
        }
        val name = given ?: uri?.let {
            context.contentResolver.query(it, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) cursor.getString(0)?.takeIf { it.isNotBlank() } else null
            }
        } ?: "document"
        val document = if (isPdf(file)) {
            val pages = runCatching {
                ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { descriptor ->
                    PdfRenderer(descriptor).use { it.pageCount }
                }
            }.getOrDefault(0)
            PrintDocument(file, name, true, pages, false, temporary != null)
        } else {
            val size = imageSize(file) ?: return LoadedPrintDocument.Unsupported
            PrintDocument(file, name, false, 1, size.first > size.second, temporary != null)
        }
        temporary = null
        return LoadedPrintDocument.Ready(document)
    } catch (error: Exception) {
        Log.w("isct-print", "Could not read the shared document", error)
        return LoadedPrintDocument.Unsupported
    } finally {
        temporary?.delete()
    }
}

private fun isPdf(file: File): Boolean = file.inputStream().use { input ->
    val head = ByteArray(1024)
    val read = input.read(head).coerceAtLeast(0)
    String(head, 0, read, Charsets.ISO_8859_1).contains("%PDF-")
}

/** An image's size as shown (EXIF rotation applied); `null` if not an image. */
private fun imageSize(file: File): Pair<Int, Int>? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.path, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    return if (rotation(file) % 180 == 0) bounds.outWidth to bounds.outHeight else bounds.outHeight to bounds.outWidth
}

private fun rotation(file: File): Int = try {
    when (ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)) {
        ExifInterface.ORIENTATION_ROTATE_90 -> 90
        ExifInterface.ORIENTATION_ROTATE_180 -> 180
        ExifInterface.ORIENTATION_ROTATE_270 -> 270
        else -> 0
    }
} catch (_: IOException) {
    0
}

/** The image at most [maxSide] pixels on its longer side, upright and
 * then turned [turn] degrees clockwise more. */
internal fun decodeUpright(file: File, maxSide: Int, turn: Int = 0): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.path, bounds)
    var sample = 1
    while (max(bounds.outWidth, bounds.outHeight) / (sample * 2) >= maxSide) sample *= 2
    val decoded = BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
    val degrees = (rotation(file) + turn) % 360
    if (degrees == 0) return decoded
    val turned = Bitmap.createBitmap(decoded, 0, 0, decoded.width, decoded.height, Matrix().apply { postRotate(degrees.toFloat()) }, true)
    if (turned !== decoded) decoded.recycle()
    return turned
}

/** How an image is put on its page: the paper, which way the page lies,
 * and how far the person turned the image. */
internal data class ImageLayout(val paper: CampusPrintPaper, val landscape: Boolean, val turn: Int) {
    /** The page in points. */
    val page: Pair<Int, Int>
        get() = if (landscape) paper.heightPoints to paper.widthPoints else paper.widthPoints to paper.heightPoints
}

/** The bytes to send: a PDF as it is, read at most one byte past Core's
 * limit so a larger one is refused ([DocumentTooLarge]) without being read
 * whole; an image as [layout] puts it, as large as fits inside the
 * printer's margin and centred. */
internal fun documentBytes(document: PrintDocument, layout: ImageLayout, marginMils: Int): ByteArray? {
    if (document.isPdf) {
        val limit = maxDocumentBytes()
        val bytes = document.file.inputStream().use { input -> input.readNBytes((limit + 1).coerceAtMost(Int.MAX_VALUE.toLong()).toInt()) }
        if (bytes.size > limit) throw DocumentTooLarge()
        return bytes
    }
    val bitmap = decodeUpright(document.file, MAX_PHOTO_SIDE, layout.turn) ?: return null
    val (pageWidth, pageHeight) = layout.page
    val margin = marginMils * 72f / 1000f
    val pdf = PdfDocument()
    try {
        val page = pdf.startPage(PdfDocument.PageInfo.Builder(pageWidth, pageHeight, 1).create())
        val scale = min((pageWidth - 2 * margin) / bitmap.width, (pageHeight - 2 * margin) / bitmap.height)
        val drawnWidth = bitmap.width * scale
        val drawnHeight = bitmap.height * scale
        val left = (pageWidth - drawnWidth) / 2
        val top = (pageHeight - drawnHeight) / 2
        page.canvas.drawBitmap(bitmap, null, RectF(left, top, left + drawnWidth, top + drawnHeight), Paint(Paint.FILTER_BITMAP_FLAG))
        pdf.finishPage(page)
        return ByteArrayOutputStream().also { pdf.writeTo(it) }.toByteArray()
    } finally {
        pdf.close()
        bitmap.recycle()
    }
}

/** Page pictures for the thumbnails, drawn one at a time (a renderer
 * keeps one page open) off the main thread. */
internal class Thumbnails(private val document: PrintDocument) : Closeable {
    private val lock = Mutex()
    private var descriptor: ParcelFileDescriptor? = null
    private var renderer: PdfRenderer? = null

    suspend fun page(index: Int, widthPx: Int): ImageBitmap? = lock.withLock {
        withContext(Dispatchers.IO) {
            runCatching {
                val open = renderer ?: ParcelFileDescriptor.open(document.file, ParcelFileDescriptor.MODE_READ_ONLY).let { opened ->
                    descriptor = opened
                    PdfRenderer(opened).also { renderer = it }
                }
                open.openPage(index).use { page ->
                    val heightPx = (widthPx.toFloat() * page.height / page.width).toInt().coerceAtLeast(1)
                    val bitmap = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
                    bitmap.eraseColor(AndroidColor.WHITE)
                    page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                    bitmap.asImageBitmap()
                }
            }.getOrNull()
        }
    }

    override fun close() {
        runCatching { renderer?.close() }
        runCatching { descriptor?.close() }
    }
}

private const val DAY_MS = 24 * 60 * 60 * 1000L
private const val MAX_PHOTO_SIDE = 4000
