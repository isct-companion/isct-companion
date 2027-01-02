package app.isctcompanion.features.settings

import kotlinx.coroutines.CancellationException
import app.isctcompanion.design.errorText
import app.isctcompanion.shared.StillCameraResult
import app.isctcompanion.shared.rememberStillCamera
import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.DocumentScanner
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.MatrixCameraSession
import app.isctcompanion.core.MatrixConfidence
import app.isctcompanion.core.MatrixOrder
import app.isctcompanion.core.parseMatrixText
import app.isctcompanion.design.SavedSecretAccess
import app.isctcompanion.design.SavedSecretButtons
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import java.io.ByteArrayOutputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The Matrix card: photograph it (or pick a photo), Core reads the 70 cells,
 * and the person checks the grid against the card before saving. Pasting all
 * 70 letters (copied from the desktop app) fills the grid too. [saved] is the
 * saved card, when there is one. */
@Composable
fun MatrixImportSection(saved: SavedSecretAccess?, onMatrix: (String) -> Unit) {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val cells = remember { mutableStateListOf(*Array(70) { "" }) }
    val confidence = remember { mutableStateListOf<MatrixConfidence?>(*Array(70) { null }) }
    var editing by remember { mutableStateOf(false) }
    var reading by remember { mutableStateOf(false) }
    var note by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val canScan = model.matrix.available

    fun publish() = onMatrix(cells.joinToString(""))

    // Core reads letters along rows, or titech-app's export (down columns).
    fun paste(text: String) {
        runCatching { parseMatrixText(text) }
            .onSuccess { pasted ->
                error = null
                pasted.cells.forEachIndexed { index, c ->
                    cells[index] = c.toString()
                    confidence[index] = null
                }
                note = if (pasted.order == MatrixOrder.COLUMNS) t("settings.credentialImport.matrixImportedFromTitechApp") else null
                publish()
                editing = true
            }
            .onFailure { error = t("settings.credentialImport.pasteExactly70LettersIn") }
    }

    suspend fun scanImage(uri: Uri) {
        reading = true
        error = null
        note = null
        try {
            val jpeg = withContext(Dispatchers.IO) { jpeg(context, uri) }
            val result = model.matrix.read(jpeg)
            if (result.size != 70) {
                error = t("settings.credentialImport.couldNotFindTheGrid")
            } else {
                result.forEachIndexed { index, cell ->
                    cells[index] = cell.text
                    confidence[index] = cell.level
                }
                publish()
                editing = true
                note = t("settings.credentialImport.checkTheColouredCellsAgainst")
            }
        } catch (left: CancellationException) {
            throw left
        } catch (failure: Exception) {
            error = errorText(failure)
        }
        reading = false
    }

    fun scan(uri: Uri) {
        scope.launch { scanImage(uri) }
    }

    var live by remember { mutableStateOf<MatrixCameraSession?>(null) }
    live?.let { session ->
        MatrixCameraDialog(session) { result ->
            live = null
            // The final state of a live scan fills the same draft as a photo.
            if (result != null && result.size == 70) {
                result.forEachIndexed { index, cell ->
                    cells[index] = cell.text
                    confidence[index] = cell.level
                }
                publish()
                editing = true
                note = t("settings.credentialImport.checkTheColouredCellsAgainst")
            }
        }
    }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        uri?.let(::scan)
    }
    var choosing by remember { mutableStateOf(false) }
    val camera = rememberStillCamera<Unit> { _, result ->
        when (result) {
            is StillCameraResult.Captured -> scanImage(result.uri)
            StillCameraResult.Denied -> error = t("settings.matrixCamera.cameraAccessWasDeniedAllow")
            StillCameraResult.Cancelled -> Unit
        }
    }

    val shown = saved?.value?.takeIf { !editing }
    val shownCells = remember(shown) {
        mutableStateListOf(*shown.orEmpty().filterNot { it.isWhitespace() }.map { it.toString() }.toTypedArray())
    }
    if (!editing) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (saved != null) t("settings.credentialImport.saved") else t("settings.studyProfile.notSet"),
                color = if (saved != null) Theme.colors.ok else Theme.colors.muted,
                modifier = Modifier.weight(1f),
            )
            if (saved != null) {
                SavedSecretButtons(saved)
            }
        }
    }
    ChipRow {
        if (canScan) {
            if (camera.available) {
                SourceChip(t("settings.credentialImport.autoScan"), Icons.Rounded.DocumentScanner, enabled = !reading) {
                    error = null
                    note = null
                    runCatching { model.matrix.beginCamera() }
                        .onSuccess { live = it }
                        .onFailure { error = errorText(it) }
                }
            }
            Box {
                SourceChip(t("settings.credentialImport.uploadImage"), Icons.Rounded.Image, enabled = !reading) { choosing = true }
                DropdownMenu(expanded = choosing, onDismissRequest = { choosing = false }) {
                    if (camera.available) {
                        DropdownMenuItem(text = { Text(t("settings.credentialImport.takePhoto")) }, onClick = {
                            choosing = false
                            error = null
                            camera.take(Unit)
                        })
                    }
                    DropdownMenuItem(text = { Text(t("settings.credentialImport.chooseFromLibrary")) }, onClick = {
                        choosing = false
                        photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    })
                }
            }
        }
        SourceChip(t("settings.credentialImport.paste"), Icons.Rounded.ContentPaste, enabled = !reading) {
            // An image on the clipboard is read like a photo, as on iOS;
            // otherwise its text must be the 70 letters.
            clipboardImage(context)?.takeIf { canScan }?.let {
                scan(it)
                return@SourceChip
            }
            val text = clipboardText(context)
            if (text == null) {
                error = t("settings.credentialImport.theClipboardHasNoImage")
            } else {
                paste(text)
            }
        }
        if (!editing) SourceChip(t("settings.credentialImport.enterManually"), Icons.Rounded.Keyboard) { editing = true }
    }
    if (reading) {
        Text(t("settings.credentialImport.readingDone70", "done" to model.matrix.progress), style = MaterialTheme.typography.bodySmall)
        LinearProgressIndicator(progress = { model.matrix.progress / 70f }, modifier = Modifier.fillMaxWidth())
    }
    if (editing || shownCells.size == 70) {
        MatrixGrid(if (editing) cells else shownCells, confidence) {
            // The first changed letter makes the card on show a new one to save.
            if (!editing) {
                shownCells.forEachIndexed { index, letter -> cells[index] = letter }
                editing = true
                saved?.hide()
            }
            publish()
        }
    }
    if (editing) {
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
            Swatch(Theme.colors.okSoft, t("settings.credentialImport.certain"))
            Swatch(Theme.colors.warnSoft, t("settings.credentialImport.check"))
            Swatch(Theme.colors.dangerSoft, t("settings.credentialImport.unreadable"))
        }
    }
    note?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted) }
    error?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.danger) }
    Text(
        if (canScan) t("settings.credentialImport.layTheCardFlatAnd")
        else t("settings.credentialImport.readingIsNotAvailableOn"),
        style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
    )
}

@Composable
private fun Swatch(color: Color, label: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Box(Modifier.size(12.dp).clip(RoundedCornerShape(3.dp)).background(color))
        Text(label, style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted)
    }
}

/** 7 rows × 10 columns (A–J), one letter each, tinted by Core's review level. */
@Composable
private fun MatrixGrid(cells: MutableList<String>, confidence: MutableList<MatrixConfidence?>, changed: () -> Unit) {
    val focus = remember { List(70) { FocusRequester() } }
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            Box(Modifier.width(16.dp))
            for (column in 0 until 10) {
                Text(
                    ('A' + column).toString(), modifier = Modifier.weight(1f), textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted,
                )
            }
        }
        for (row in 0 until 7) {
            Row(horizontalArrangement = Arrangement.spacedBy(3.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("${row + 1}", modifier = Modifier.width(16.dp), style = MaterialTheme.typography.labelSmall, color = Theme.colors.muted)
                for (column in 0 until 10) {
                    val index = row * 10 + column
                    val fill = when (confidence[index]) {
                        MatrixConfidence.HIGH -> Theme.colors.okSoft
                        MatrixConfidence.MEDIUM -> Theme.colors.warnSoft
                        MatrixConfidence.LOW -> Theme.colors.dangerSoft
                        null -> Theme.colors.surface2
                    }
                    BasicTextField(
                        value = cells[index],
                        onValueChange = { value ->
                            val letter = value.uppercase().filter { it in 'A'..'Z' }.takeLast(1)
                            cells[index] = letter
                            // A corrected cell is the person's own entry now.
                            confidence[index] = null
                            changed()
                            if (letter.isNotEmpty() && index < 69) focus[index + 1].requestFocus()
                        },
                        singleLine = true,
                        textStyle = TextStyle(
                            fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold, fontSize = 15.sp,
                            textAlign = TextAlign.Center, color = Theme.colors.ink,
                        ),
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Ascii,
                        ),
                        modifier = Modifier
                            .weight(1f)
                            .height(32.dp)
                            .clip(RoundedCornerShape(5.dp))
                            .background(fill)
                            .padding(top = Theme.space3)
                            .focusRequester(focus[index]),
                    )
                }
            }
        }
    }
}

/** OCR reads PNG/JPEG/WebP; the decoder also applies the photo's rotation and
 * turns HEIF into JPEG. */
private fun jpeg(context: Context, uri: Uri): ByteArray {
    val bitmap = ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, _, _ ->
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }
    return ByteArrayOutputStream().use { out ->
        bitmap.compress(Bitmap.CompressFormat.JPEG, 95, out)
        out.toByteArray()
    }
}
