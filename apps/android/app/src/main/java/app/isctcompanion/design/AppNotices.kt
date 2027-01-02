package app.isctcompanion.design

import app.isctcompanion.core.sdkCode
import app.isctcompanion.core.ErrorCode
import android.os.SystemClock
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableStateSetOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import app.isctcompanion.LocalModel
import app.isctcompanion.features.settings.WelcomeSheet
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

class AppNotices {
    data class Feedback(val text: String, val id: UUID = UUID.randomUUID())
    data class Action(val label: String, val run: () -> Unit)
    data class Message(
        val id: String,
        val title: String,
        val body: String? = null,
        val primary: Action,
        val secondary: List<Action> = emptyList(),
        /** The changes a release's notes list, under "What's new". */
        val notes: List<String> = emptyList(),
        val cancelled: () -> Unit = {},
        val destructive: Boolean = false,
    )

    var feedback by mutableStateOf<Feedback?>(null)
        private set
    private val requests = mutableStateListOf<Message>()
    val nextRequest get() = requests.firstOrNull()
    /** Screens where an automatic message must wait, such as the sign-in form. */
    private val flows = mutableStateSetOf<UUID>()
    val inFlow get() = flows.isNotEmpty()
    fun setFlow(id: UUID, open: Boolean) { if (open) flows += id else flows -= id }

    fun show(text: String) { feedback = Feedback(text) }

    /** Runs what the person asked for; a failure shows its reason as a
     * snackbar, in the words of [failureKey] when the reason alone does not say
     * what failed. Closing a system prompt is the person's own answer, not a
     * failure. Whether it succeeded. */
    suspend fun attempt(failureKey: String? = null, work: suspend () -> Unit): Boolean = try {
        work()
        true
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        val reason = errorText(error)
        if (error.sdkCode != ErrorCode.CANCELLED) show(failureKey?.let { t(it, "reason" to reason) } ?: reason)
        false
    }
    fun expire(id: UUID) { if (feedback?.id == id) feedback = null }

    /** A dialog with nothing to decide. */
    fun inform(title: String, body: String, closeLabel: String) {
        requests += Message(UUID.randomUUID().toString(), title, body, primary = Action(closeLabel) {})
    }

    fun confirm(title: String, action: String, body: String? = null, destructive: Boolean = false,
                cancelLabel: String = t("common.cancel"), run: () -> Unit) {
        requests += Message(UUID.randomUUID().toString(), title, body,
            primary = Action(action, run), secondary = listOf(Action(cancelLabel) {}), destructive = destructive)
    }

    /** What to do about something that did not work: the first action is the
     * likeliest, and closing does nothing. */
    fun choose(title: String, body: String?, actions: List<Action>) {
        val choices = actions + Action(t("common.close")) {}
        requests += Message(UUID.randomUUID().toString(), title, body, primary = choices.first(), secondary = choices.drop(1))
    }

    fun takeRequest(): Message? = requests.removeFirstOrNull()
}

/** While this is composed and [open], automatic messages (the update prompt,
 * the welcome sheet) wait: they never cover a form the person is filling in,
 * such as signing in. */
@Composable
fun NoticeFlow(open: Boolean = true) {
    val notices = LocalModel.current.notices
    val id = remember { UUID.randomUUID() }
    DisposableEffect(open) {
        notices.setFlow(id, open)
        onDispose { notices.setFlow(id, false) }
    }
}

/** Automatic messages share the same presentation as user confirmations.
 * Focus comes from the activity window, including when a native page,
 * permission prompt, sheet or file picker takes it away. */
@Composable
fun AppNoticeLayer(snackbar: SnackbarHostState, userFlow: Boolean, openSync: () -> Unit, connect: () -> Unit) {
    val model = LocalModel.current
    val notices = model.notices
    val scope = rememberCoroutineScope()
    val resumed = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.RESUMED)
    val interactive = resumed && LocalWindowInfo.current.isWindowFocused
    var welcome by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<AppNotices.Message?>(null) }
    val release = model.updater.offer
    val undo = model.undo
    val request = notices.nextRequest
    val busy = userFlow || notices.inFlow

    LaunchedEffect(resumed, interactive, busy, welcome, message, request, undo, Guide.welcome, release) {
        if (!resumed || message != null || welcome) return@LaunchedEffect
        if (request != null) {
            message = notices.takeRequest()
            return@LaunchedEffect
        }
        if (!interactive || busy || undo != null) return@LaunchedEffect
        if (!Guide.welcome) {
            welcome = true
            return@LaunchedEffect
        }
        if (release != null) {
            val close = { model.updater.setAside(release.version) }
            message = AppNotices.Message(
                id = "update:${release.version}",
                title = t("appUpdate.prompt.available", "version" to release.version),
                notes = release.notes,
                primary = AppNotices.Action(t("appUpdate.prompt.update")) { close(); model.updater.install(release) },
                secondary = listOf(
                    AppNotices.Action(t("common.later"), close),
                    AppNotices.Action(t("appUpdate.prompt.skip")) {
                        model.updater.answered(release.version)
                        model.settings.skipUpdate(release.version)
                    },
                ),
                cancelled = close,
            )
        }
    }

    val feedback = notices.feedback
    val showFeedback = interactive && !busy && !welcome && message == null
    if (undo != null) {
        var remaining by remember(undo.id) { mutableStateOf(4_000L) }
        LaunchedEffect(undo.id, showFeedback) {
            if (!showFeedback) return@LaunchedEffect
            val start = SystemClock.elapsedRealtime()
            val result = try {
                withTimeoutOrNull(remaining) {
                    snackbar.showSnackbar(
                        undo.text,
                        actionLabel = t("common.undo"),
                        duration = SnackbarDuration.Indefinite,
                    )
                }
            } finally {
                remaining = (remaining - (SystemClock.elapsedRealtime() - start)).coerceAtLeast(0)
            }
            if (result == SnackbarResult.ActionPerformed) scope.launch { model.applyUndo(undo) }
            else model.dismissUndo(undo)
        }
    } else if (feedback != null) {
        LaunchedEffect(feedback.id, showFeedback) {
            if (showFeedback) {
                snackbar.showSnackbar(feedback.text, duration = SnackbarDuration.Short)
                notices.expire(feedback.id)
            }
        }
    }

    if (welcome) WelcomeSheet(onClosed = { welcome = false }, openSync = openSync, connect = connect)
    message?.let { shown ->
        fun close(action: () -> Unit) {
            if (message?.id != shown.id) return
            message = null
            action()
        }
        AlertDialog(
            onDismissRequest = { close(shown.cancelled) },
            title = { Text(shown.title) },
            text = if (shown.body == null && shown.notes.isEmpty()) null else {
                {
                    Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
                        shown.body?.let { Text(it) }
                        if (shown.notes.isNotEmpty()) ReleaseNotes(shown.notes)
                    }
                }
            },
            confirmButton = {
                Button(
                    onClick = { close(shown.primary.run) },
                    colors = if (shown.destructive) ButtonDefaults.buttonColors(containerColor = Theme.colors.danger, contentColor = Theme.colors.surface)
                    else ButtonDefaults.buttonColors(),
                ) { Text(shown.primary.label) }
            },
            dismissButton = {
                Row {
                    shown.secondary.forEach { action ->
                        TextButton(onClick = { close(action.run) }) { Text(action.label) }
                    }
                }
            },
        )
    }
}

/** A release's changes under "What's new", one bullet each. */
@Composable
private fun ReleaseNotes(notes: List<String>) {
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
        Text(t("appUpdate.prompt.whatsNew"), style = MaterialTheme.typography.titleSmall)
        notes.forEach { note ->
            Row(horizontalArrangement = Arrangement.spacedBy(Theme.space3)) {
                Text("•", style = MaterialTheme.typography.bodyMedium)
                Text(note, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
