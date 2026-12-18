package app.isctcompanion.features.settings

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.ActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.SystemWifiSave
import app.isctcompanion.core.campusWifiCopyKey
import app.isctcompanion.core.signInOnCampusWifi
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch

@Composable
internal fun CampusWifiRow() {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    // The system's dialog that saves ScienceTokyo answers here.
    var answer by remember { mutableStateOf<CompletableDeferred<ActivityResult>?>(null) }
    val dialog = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        answer?.complete(result)
        answer = null
    }
    val save = remember {
        SystemWifiSave { intent ->
            CompletableDeferred<ActivityResult>().also {
                answer = it
                dialog.launch(intent)
            }.await()
        }
    }
    ActionRow(t(if (busy) "common.signingIn" else "tools.campusWifi.signIn"), Icons.Rounded.Wifi,
        enabled = !busy && model.session != null && model.credentials?.tokyoTech?.saved == true) {
        val session = model.session ?: return@ActionRow
        busy = true
        scope.launch {
            try {
                model.notices.show(t(campusWifiCopyKey(session.signInOnCampusWifi(context, save))))
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                model.notices.show(AppModel.describe(error))
            } finally {
                busy = false
            }
        }
    }
}
