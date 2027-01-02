package app.isctcompanion.features.tools

import app.isctcompanion.design.errorText
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.ActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.LocalModel
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.campusWifiCopyKey
import app.isctcompanion.core.sdkCode
import app.isctcompanion.core.signInOnCampusWifi
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.launch
/** Signs in on the campus Wi-Fi when [start] is called; [stage] is the copy
 * key of what Core reports meanwhile. */
internal class CampusWifiSignIn(val busy: Boolean, val stage: String?, val start: () -> Unit)

@Composable
internal fun rememberCampusWifiSignIn(): CampusWifiSignIn {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    // The copy key of the stage Core reports while a sign-in runs.
    var stage by remember { mutableStateOf<String?>(null) }
    // The system's dialog or Wi-Fi panel answers here; null when none is open.
    var answer by remember { mutableStateOf<CompletableDeferred<ActivityResult>?>(null) }
    val dialog = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        answer?.complete(result)
        answer = null
    }
    return CampusWifiSignIn(busy, stage) {
        busy = true
        scope.launch {
            try {
                val outcome = model.onCampusWifi { session -> session.signInOnCampusWifi(context, ask = { intent ->
                    CompletableDeferred<ActivityResult>().also {
                        answer = it
                        dialog.launch(intent)
                    }.await()
                }, progress = { stage = it }) }
                // The Wi-Fi panel may still cover the app.
                answer?.await()
                model.notices.show(t(campusWifiCopyKey(outcome)))
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                // Declining the system's dialog is no failure to report.
                if (error.sdkCode != ErrorCode.CANCELLED) {
                    answer?.await()
                    model.notices.show(errorText(error))
                }
            } finally {
                busy = false
                stage = null
            }
        }
    }
}
