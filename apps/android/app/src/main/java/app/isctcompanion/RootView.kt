package app.isctcompanion

import app.isctcompanion.features.print.CampusPrintResultDialog
import android.Manifest
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.NotificationScheduler
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** The app once its session is open; until then a spinner, or why it could
 * not open. [widgetLink] is a widget's link still to follow. */
@Composable
internal fun RootView(widgetLink: String?, followed: () -> Unit) {
    val model = LocalModel.current
    NotificationPermissionAsk()
    CampusPrintResultDialog()
    when (val status = model.status) {
        AppModel.Status.Opening -> Box(Modifier.fillMaxSize().background(Theme.colors.bg), Alignment.Center) {
            CircularProgressIndicator()
        }
        is AppModel.Status.Failed -> StartFailure(status.message, model::retryStart)
        AppModel.Status.Ready -> AppTabs(widgetLink, followed)
    }
}

@Composable
private fun StartFailure(reason: String, retry: () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(Theme.space11),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(Icons.Rounded.WarningAmber, null, tint = Theme.colors.muted)
        Text(t("common.couldNotStart"), style = MaterialTheme.typography.titleLarge)
        Text(reason, color = Theme.colors.muted, textAlign = TextAlign.Center)
        TextButton(onClick = retry) { Text(t("common.retry")) }
    }
}

/** Reminder switches sync from the other devices, so this phone may have
 * reminders to post without ever having been asked: it asks once when Core
 * has some, then schedules them. */
@Composable
private fun NotificationPermissionAsk() {
    val model = LocalModel.current
    val context = LocalContext.current
    var asked by rememberSaveable { mutableStateOf(false) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) model.resyncNotifications()
    }
    LaunchedEffect(model.notificationsBlocked) {
        // Once refused, only the settings page leads on (as iOS asks only
        // while undetermined).
        if (model.notificationsBlocked && !asked && !NotificationScheduler.denied(context)) {
            asked = true
            NotificationScheduler.asking(context)
            launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
