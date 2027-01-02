package app.isctcompanion.features.map

import app.isctcompanion.design.NoticeBanner
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SourceView
import app.isctcompanion.core.SyncSource
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.schoolstatus.failureText
import app.isctcompanion.features.schoolstatus.heldText

/** What stands in for the map while it cannot be drawn. */
@Composable
internal fun MapUnavailable(map: CampusMapState, modifier: Modifier = Modifier) {
    val source = LocalModel.current.sync.source(SyncSource.REFERENCES)
    Box(modifier.fillMaxWidth().floating(RoundedCornerShape(Theme.radiusPanel), elevation = 8)) {
        when (val state = map.load) {
            MapLoad.Loading -> Box(Modifier.fillMaxWidth().padding(Theme.cardPadding), Alignment.Center) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            }
            MapLoad.Missing -> Notice(
                t("campusMap.unavailable"), missingText(source, map.downloading), t("campusMap.download"), map::download,
            )
            is MapLoad.Failed -> Notice(t("campusMap.failed"), state.message, t("common.retry"), map::retry)
            is MapLoad.Ready -> Unit
        }
    }
}

/** Why there is no map yet: what its download waits for or failed on, so a
 * download that does not arrive says so. */
private fun missingText(source: SourceView?, downloading: Boolean): String {
    val held = source?.held
    val failure = source?.failure
    return when {
        held != null -> heldText(held)
        downloading -> t("common.downloading")
        failure != null -> failureText(failure, t("campusMap.browse"))
        else -> t("campusMap.notDownloaded")
    }
}

@Composable
internal fun PhotoFailure(message: String, dismiss: () -> Unit, modifier: Modifier = Modifier) {
    NoticeBanner(Theme.colors.dangerSoft, modifier) {
        Text(t("campusMap.photos.failed"), style = MaterialTheme.typography.titleSmall)
        Text(message, color = Theme.colors.ink)
        TextButton(onClick = dismiss) { Text(t("common.close")) }
    }
}

/** The system no longer asks for the position; only its settings allow it. */
@Composable
internal fun LocationAccessDialog(close: () -> Unit) {
    val context = LocalContext.current
    AlertDialog(
        onDismissRequest = close,
        title = { Text(t("campusMap.locationAccessTitle")) },
        text = { Text(t("campusMap.locationAccessMessage")) },
        confirmButton = {
            TextButton(onClick = {
                close()
                runCatching {
                    context.startActivity(
                        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                    )
                }
            }) { Text(t("settings.main.openSettings")) }
        },
        dismissButton = { TextButton(onClick = close) { Text(t("common.cancel")) } },
    )
}
