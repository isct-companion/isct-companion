package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue

/** Reading the Matrix card from the camera or a photo. */
class MatrixScan internal constructor(private val core: CoreClient) {
    /** Cells read so far by a running scan, from Core's `ocr-progress`. */
    var progress: Int by mutableIntStateOf(0)
        private set
    private var running: ULong? = null

    /** Whether this build can read a card (arm64; not the x86_64 emulator). */
    val available: Boolean
        get() = runCatching { core.session?.capabilities()?.ocr }.getOrNull() == true

    /** Starts a live scan; its ten-second budget starts now. */
    fun beginCamera(): MatrixCameraSession = core.session?.beginMatrixCamera() ?: throw sessionClosed()

    /** Reads the 70 cells from one JPEG/PNG, in row order (A1…J1, A2…). */
    suspend fun read(image: ByteArray): List<MatrixCell> = core.call { session ->
        progress = 0
        val operation = session.scanMatrix(image)
        val id = operation.id()
        running = id
        try {
            (operation.value() as? OperationResult.Recognitions)?.cells.orEmpty()
        } finally {
            if (running == id) running = null
        }
    }

    internal fun show(operation: ULong, completed: ULong) {
        if (operation == running) progress = completed.toInt()
    }
}
