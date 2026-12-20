package app.isctcompanion

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import android.Manifest
import android.app.Notification
import android.app.PendingIntent
import android.content.Intent
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.pm.PackageManager
import android.util.Log
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.CampusPrintDocument
import app.isctcompanion.core.CampusPrintJob
import app.isctcompanion.core.CampusPrintMessage
import app.isctcompanion.core.CampusPrintProgress
import app.isctcompanion.core.NativePrintSource
import app.isctcompanion.core.value
import app.isctcompanion.design.t
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Core's words for how a print ended or why it would not go through. */
internal fun text(message: CampusPrintMessage): String =
    t(message.key, *message.args.map { (name, value) -> Pair<String, Any>(name, value) }.toTypedArray())

/** Presents the retained Rust operation and holds Android's foreground service. */
internal object CampusPrintRun {
    private val current = MutableStateFlow<CampusPrintProgress>(CampusPrintProgress.Idle)
    val state = current.asStateFlow()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    var visibleScreens by mutableIntStateOf(0)

    fun refresh(model: AppModel) {
        current.value = model.session?.campusPrintProgress() ?: CampusPrintProgress.Idle
    }

    fun acknowledge(model: AppModel, id: ULong) {
        model.session?.acknowledgeCampusPrint(id)
        refresh(model)
    }

    fun start(app: IsctApplication, job: CampusPrintJob, release: () -> Unit, document: () -> ByteArray?): ULong? {
        val source = object : NativePrintSource {
            override fun read(): CampusPrintDocument = try {
                document()?.let { CampusPrintDocument.Pdf(it) } ?: CampusPrintDocument.Unreadable
            } catch (_: DocumentTooLarge) {
                CampusPrintDocument.TooLarge
            } catch (error: Exception) {
                Log.w(TAG, "Could not read the print document", error)
                CampusPrintDocument.Unreadable
            } finally {
                release()
            }
        }
        val op = runCatching { app.model.session?.campusPrint(source, job) }.getOrNull()
        if (op == null) {
            release()
            refresh(app.model)
            return null
        }
        val id = op.id()
        CampusPrintSending.hold(app)
        refresh(app.model)
        scope.launch {
            try {
                runCatching { op.value() }
                refresh(app.model)
                val ended = current.value as? CampusPrintProgress.Ended
                // As on iOS: a notification only when the app is not in
                // front. In front, the print screen or the app's own
                // dialog (CampusPrintResultDialog) shows how it ended.
                if (ended != null && ended.id == id && !inFront()) notify(app, ended)
            } finally {
                CampusPrintSending.release(app)
            }
        }
        return id
    }

    private fun inFront(): Boolean =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    private fun notify(context: Context, ended: CampusPrintProgress.Ended) {
        if (context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(RESULT_CHANNEL, t("tools.campusPrinter.campusPrinter"), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val notification = Notification.Builder(context, RESULT_CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(ended.title)
            .setContentText(text(ended.report.message))
            .setStyle(Notification.BigTextStyle().bigText(text(ended.report.message)))
            .setContentIntent(PendingIntent.getActivity(
                context, RESULT_ID, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT),
                PendingIntent.FLAG_IMMUTABLE,
            ))
            .setAutoCancel(true)
            .build()
        manager.notify(RESULT_ID, notification)
    }

    private const val TAG = "isct-print"
    private const val RESULT_CHANNEL = "campus-print-result"
    private const val RESULT_ID = 7303
}


/** Return the result to the app even when system notifications are disabled. */
@Composable
internal fun CampusPrintResultDialog() {
    val model = LocalModel.current
    val state by CampusPrintRun.state.collectAsStateWithLifecycle()
    val ended = state as? CampusPrintProgress.Ended ?: return
    if (CampusPrintRun.visibleScreens > 0) return
    val done = { CampusPrintRun.acknowledge(model, ended.id) }
    AlertDialog(
        onDismissRequest = done,
        title = { Text(ended.title) },
        text = { Text(text(ended.report.message)) },
        confirmButton = { TextButton(onClick = done) { Text(t("common.done")) } },
    )
}
