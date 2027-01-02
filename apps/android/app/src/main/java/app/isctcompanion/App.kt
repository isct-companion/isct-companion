package app.isctcompanion

import app.isctcompanion.features.tools.PinnedTools
import app.isctcompanion.features.print.preparePrintShareDirectory
import app.isctcompanion.design.reducedMotion
import app.isctcompanion.design.LocalReducedMotion
import android.app.Application
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import androidx.lifecycle.lifecycleScope
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.SharedInbox
import app.isctcompanion.design.Guide
import app.isctcompanion.design.IsctTheme
import app.isctcompanion.design.Localizer
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

/** Holds the one `AppModel` for the process, so it outlives activities. */
class IsctApplication : Application() {
    internal val printShareDirectory by lazy { preparePrintShareDirectory(cacheDir) }
    val scope = MainScope()
    val model by lazy { AppModel(this, scope) }

    override fun onCreate() {
        super.onCreate()
        Localizer.attach(this)
        Guide.attach(this)
        PinnedTools.attach(this)
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = model.foreground(true)
            override fun onStop(owner: LifecycleOwner) = model.foreground(false)
        })
    }
}

class MainActivity : ComponentActivity() {
    private var widgetLink by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        holdPhonesUpright()
        enableEdgeToEdge()
        val app = application as IsctApplication
        val model = app.model
        model.browser.attachActivity(this)
        model.drive.attach(this)
        if (savedInstanceState == null) receiveShared(intent)
        widgetLink = savedInstanceState?.getString("widgetLink")
        if (savedInstanceState == null) receiveWidget(intent)
        app.scope.launch { model.start() }
        setContent {
            // The synced background theme; a change recomposes at once.
            IsctTheme(model.records.preferences?.theme ?: "warm") {
                val reduced = remember { reducedMotion(this) }
                CompositionLocalProvider(LocalModel provides model, LocalReducedMotion provides reduced) { RootView(widgetLink) { widgetLink = null } }
            }
        }
    }

    override fun onDestroy() {
        (application as IsctApplication).model.browser.detachActivity(this)
        super.onDestroy()
    }

    // Folding or unfolding recreates the activity, which asks again in
    // onCreate; this covers a size change delivered without recreating.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        holdPhonesUpright()
    }

    /** A phone stays upright, as iPhone does; a tablet or an unfolded
     * foldable turns freely, as iPad does. Only the manifest's `portrait`
     * would also lock tablets on targetSdk 35. */
    private fun holdPhonesUpright() {
        requestedOrientation =
            if (largeScreen()) ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED else ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receiveShared(intent)
        receiveWidget(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("widgetLink", widgetLink)
        super.onSaveInstanceState(outState)
    }

    private fun receiveWidget(intent: Intent?) {
        val uri = intent?.data ?: return
        if (intent.action == Intent.ACTION_VIEW && uri.scheme == "isctcompanion" && uri.host == "widget") {
            widgetLink = uri.toString()
        }
    }

    /** Copies the current system share while its grant lasts. */
    private fun receiveShared(intent: Intent?) {
        val uris = when (intent?.action) {
            Intent.ACTION_SEND -> listOfNotNull(intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java))
            Intent.ACTION_SEND_MULTIPLE ->
                intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
            else -> return
        }
        if (uris.isNotEmpty()) lifecycleScope.launch { SharedInbox.receive(this@MainActivity, uris) }
    }
}
