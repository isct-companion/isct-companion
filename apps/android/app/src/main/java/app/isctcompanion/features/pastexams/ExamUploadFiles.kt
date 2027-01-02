package app.isctcompanion.features.pastexams

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import androidx.compose.foundation.layout.size
import app.isctcompanion.core.ExamUploadFile
import app.isctcompanion.core.SharedInbox
import java.io.File
import java.io.IOException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlin.math.roundToInt

internal val acceptedDocuments = arrayOf("application/pdf", "text/plain", "image/jpeg", "image/png", "image/webp", "image/heic", "image/heif")
private val photoExtensions = setOf("jpg", "jpeg", "png", "webp")

/** A picked file larger than the site takes. */
internal class TooLarge : IOException()

internal val ExamUploadFile.isPhoto: Boolean get() = File(path).extension.lowercase() in photoExtensions

/** Copy while the document picker URI grants are live, stopping at the
 * service's size [limit] for one file when it gives one. Android's decoder
 * supplies HEIF support; Core handles the common image/PDF preparation and
 * checks every size again. */
internal suspend fun stageFiles(context: Context, folder: File, uris: List<Uri>, limit: UInt?): List<ExamUploadFile> {
    if (!folder.mkdirs()) throw IOException()
    val resolver = context.contentResolver
    return uris.map { uri ->
        currentCoroutineContext().ensureActive()
        val type = resolver.getType(uri).orEmpty()
        val name = SharedInbox.displayName(context, uri)
        val extension = name.substringAfterLast('.', "").lowercase()
        val heif = type in setOf("image/heic", "image/heif") || extension in setOf("heic", "heif")
        val suffix = when {
            heif -> ".jpg"
            extension in setOf("pdf", "txt", "jpg", "jpeg", "png", "webp") -> ".$extension"
            else -> ".bin"
        }
        val file = File.createTempFile("source-", suffix, folder)
        if (heif) {
            val bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri)) { decoder, info, _ ->
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                val size = info.size
                val ratio = 4000.0 / maxOf(size.width, size.height)
                if (ratio < 1) decoder.setTargetSize((size.width * ratio).roundToInt().coerceAtLeast(1), (size.height * ratio).roundToInt().coerceAtLeast(1))
            }
            try {
                file.outputStream().use { if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 90, it)) throw IOException() }
            } finally {
                bitmap.recycle()
            }
        } else {
            val input = resolver.openInputStream(uri) ?: throw IOException()
            input.use {
                file.outputStream().use { output ->
                    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                    var size = 0L
                    while (true) {
                        currentCoroutineContext().ensureActive()
                        val count = input.read(buffer)
                        if (count < 0) break
                        size += count
                        if (limit != null && size > limit.toLong()) throw TooLarge()
                        output.write(buffer, 0, count)
                    }
                }
            }
        }
        val uploadName = when {
            heif -> name.substringBeforeLast('.') + ".jpg"
            type == "text/plain" && extension !in setOf("txt", "md", "markdown") -> "$name.txt"
            else -> name
        }
        ExamUploadFile(file.path, uploadName)
    }
}
