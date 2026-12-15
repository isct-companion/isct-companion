package app.isctcompanion.design

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.SavedSecret
import app.isctcompanion.core.SdkException
import app.isctcompanion.core.copiedSecretSeconds
import app.isctcompanion.core.readSavedSecret
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** What a saved secret shows while it is hidden. */
internal const val HIDDEN_SECRET = "••••••••"

/** Copies a secret: hidden in clipboard previews, and gone after
 * [lifetimeMs], by default the time Core gives a copied secret. Whatever the
 * person copies after it stays. */
internal fun copySecret(context: Context, text: String, lifetimeMs: Long = copiedSecretSeconds().toLong() * 1000): Boolean {
    val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return false
    val clip = ClipData.newPlainText(null, text)
    clip.description.extras = PersistableBundle().apply {
        putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
    }
    clipboard.setPrimaryClip(clip)
    val copied = clipboard.primaryClipDescription?.timestamp
    Handler(Looper.getMainLooper()).postDelayed({
        if (copied != null && clipboard.primaryClipDescription?.timestamp == copied) {
            clipboard.clearPrimaryClip()
        }
    }, lifetimeMs)
    return true
}

/** A saved secret a page can show or copy. Core reads it only after the phone
 * confirmed its owner; once shown, copying it asks nothing more. */
@Stable
class SavedSecretAccess internal constructor(
    private val secret: SavedSecret,
    private val model: AppModel,
    private val context: Context,
    private val scope: CoroutineScope,
) {
    /** The plain text while it is shown. */
    var value by mutableStateOf<String?>(null)
        private set

    /** The system's prompt is open. */
    var busy by mutableStateOf(false)
        private set
    var copied by mutableStateOf(false)
        private set

    fun hide() { value = null }

    fun toggle() = if (value != null) hide() else read { value = it }

    fun copy() = value?.let(::finishCopy) ?: read(::finishCopy)

    private fun finishCopy(text: String) {
        if (!copySecret(context, text)) return
        copied = true
        scope.launch {
            delay(2_000)
            copied = false
        }
    }

    private fun read(done: (String) -> Unit) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                done(model.readSavedSecret(secret))
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (closed: SdkException.Cancelled) {
                // The person closed the system's prompt.
            } catch (failure: Exception) {
                model.notices.show(AppModel.describe(failure))
            } finally {
                busy = false
            }
        }
    }
}

/** Hidden at first, and hidden again once the page or the app is left. */
@Composable
fun rememberSavedSecret(secret: SavedSecret): SavedSecretAccess {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val access = remember(secret, model, context) { SavedSecretAccess(secret, model, context, scope) }
    LifecycleResumeEffect(access) { onPauseOrDispose { access.hide() } }
    return access
}

/** The eye and the copy button of a saved secret. */
@Composable
fun SavedSecretButtons(saved: SavedSecretAccess) {
    RevealButton(saved.value != null, enabled = !saved.busy, onClick = saved::toggle)
    SecretCopyButton(saved.copied, enabled = !saved.busy, onClick = saved::copy)
}

/** The copy button beside a secret. */
@Composable
fun SecretCopyButton(copied: Boolean, enabled: Boolean = true, onClick: () -> Unit) {
    IconButton(onClick = onClick, enabled = enabled) {
        Icon(
            if (copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
            t(if (copied) "settings.credentialImport.copied" else "settings.schoolAccounts.copy"),
            tint = Theme.colors.muted,
        )
    }
}
