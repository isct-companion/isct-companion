package app.isctcompanion.features.pastexams

import androidx.compose.ui.platform.LocalContext
import android.app.Activity
import android.text.format.Formatter
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.DocumentScanner
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.mlkit.vision.documentscanner.GmsDocumentScannerOptions
import com.google.mlkit.vision.documentscanner.GmsDocumentScanning
import com.google.mlkit.vision.documentscanner.GmsDocumentScanningResult
import java.io.File
import kotlinx.coroutines.launch

/** The picked files in the order their pages are sent, and the three ways to
 * pick: ML Kit's document scanner, the photo picker and Files. */
@Composable
internal fun UploadFiles(state: ExamUploadState) {
    val context = LocalContext.current
    if (state.files.size > 1) SectionLabel(t("examShare.upload.fileOrder"))
    state.files.forEachIndexed { index, picked ->
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Icon(if (picked.isPhoto) Icons.Rounded.Image else Icons.Rounded.Description, null, tint = Theme.colors.muted)
            Text(picked.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(Formatter.formatShortFileSize(context, File(picked.path).length()), color = Theme.colors.muted, style = MaterialTheme.typography.bodySmall)
            if (state.files.size > 1) {
                IconButton(enabled = state.canEdit && index > 0, onClick = { state.move(index, -1) }) {
                    Icon(Icons.Rounded.KeyboardArrowUp, t("examShare.upload.moveUp"))
                }
                IconButton(enabled = state.canEdit && index < state.files.lastIndex, onClick = { state.move(index, 1) }) {
                    Icon(Icons.Rounded.KeyboardArrowDown, t("examShare.upload.moveDown"))
                }
            }
            IconButton(enabled = state.canEdit, onClick = { state.remove(picked) }) { Icon(Icons.Rounded.Close, t("common.remove")) }
        }
    }
    UploadSources(state)
    Text(
        t("examShare.upload.fileSelection"),
        color = Theme.colors.muted,
        style = MaterialTheme.typography.bodySmall,
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun UploadSources(state: ExamUploadState) {
    val documents = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { state.stage(it, replace = true) }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { state.stage(it, replace = false) }
    val activity = LocalActivity.current
    // ML Kit's scanner runs in Google Play services; without them it has no button.
    val scans = remember(activity) {
        activity != null && GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(activity) == ConnectionResult.SUCCESS
    }
    val scanner = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
        if (result.resultCode != Activity.RESULT_OK) return@rememberLauncherForActivityResult
        val pages = GmsDocumentScanningResult.fromActivityResultIntent(result.data)?.pages.orEmpty()
        state.stage(pages.map { it.imageUri }, replace = false)
    }
    fun scan() {
        val host = activity ?: return
        val options = GmsDocumentScannerOptions.Builder()
            .setScannerMode(GmsDocumentScannerOptions.SCANNER_MODE_FULL)
            .setResultFormats(GmsDocumentScannerOptions.RESULT_FORMAT_JPEG)
            .setGalleryImportAllowed(false)
            .build()
        GmsDocumentScanning.getClient(options).getStartScanIntent(host)
            .addOnSuccessListener { scanner.launch(IntentSenderRequest.Builder(it).build()) }
            .addOnFailureListener { state.scannerFailed(it) }
    }

    FlowRow(horizontalArrangement = Arrangement.spacedBy(Theme.space4), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        if (scans) OutlinedButton(enabled = state.canEdit, onClick = ::scan) {
            Icon(Icons.Rounded.DocumentScanner, null); Text(" " + t("examShare.upload.scan"))
        }
        OutlinedButton(enabled = state.canEdit, onClick = {
            photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }) { Icon(Icons.Rounded.Image, null); Text(" " + t("examShare.upload.photoLibrary")) }
        OutlinedButton(enabled = state.canEdit, onClick = { documents.launch(acceptedDocuments) }) {
            Icon(Icons.Rounded.Folder, null); Text(" " + t("examShare.upload.chooseFiles"))
        }
    }
}
