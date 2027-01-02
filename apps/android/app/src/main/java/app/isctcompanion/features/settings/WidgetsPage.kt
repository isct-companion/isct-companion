package app.isctcompanion.features.settings

import androidx.compose.material.icons.rounded.Widgets
import app.isctcompanion.design.t
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import androidx.compose.material.icons.Icons
import androidx.compose.runtime.Composable
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.IntentFilter
import androidx.core.content.ContextCompat
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.lifecycle.compose.currentStateAsState
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.widgets.AssignmentsWidgetReceiver
import app.isctcompanion.widgets.ClassesWidgetReceiver
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SectionLabel

/** Whether the launcher takes a widget from the app (`requestPinAppWidget`);
 * otherwise its own widget list is the way, and Settings has no page for it. */
internal fun pinsWidgets(context: Context): Boolean =
    context.getSystemService(AppWidgetManager::class.java)?.isRequestPinAppWidgetSupported == true

/** One tap puts a widget on the Home screen. */
@Composable
internal fun WidgetsPage() {
    val context = LocalContext.current
    val widgets = context.getSystemService(AppWidgetManager::class.java) ?: return
    val pinned = "${context.packageName}.WIDGET_PINNED"
    var checks by remember { mutableIntStateOf(0) }
    DisposableEffect(context) {
        val listener = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) { checks++ }
        }
        ContextCompat.registerReceiver(context, listener, IntentFilter(pinned), ContextCompat.RECEIVER_NOT_EXPORTED)
        onDispose { context.unregisterReceiver(listener) }
    }
    val resumed = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.RESUMED)
    val receivers = listOf<Class<*>>(ClassesWidgetReceiver::class.java, AssignmentsWidgetReceiver::class.java)
    val placed = remember(checks, resumed) {
        receivers.filter { widgets.getAppWidgetIds(ComponentName(context, it)).isNotEmpty() }.toSet()
    }
    fun pin(receiver: Class<*>) {
        val success = PendingIntent.getBroadcast(context, 0, Intent(pinned).setPackage(context.packageName), PendingIntent.FLAG_IMMUTABLE)
        widgets.requestPinAppWidget(ComponentName(context, receiver), null, success)
    }
    @Composable
    fun PinRow(title: String, receiver: Class<*>) {
        val on = receiver in placed
        ActionRow(title, Icons.Rounded.Widgets, enabled = !on, detail = if (on) t("widget.onHomeScreen") else null) { pin(receiver) }
    }
    Page {
        SectionLabel(t("widget.pin"))
        Card {
            PinRow(t("widget.courses"), ClassesWidgetReceiver::class.java)
            RowDivider(inset = ICON_ROW_INSET)
            PinRow(t("widget.assignments"), AssignmentsWidgetReceiver::class.java)
        }
        // Some phones (HyperOS, ColorOS, OriginOS) gate pinning behind their own
        // home-screen shortcut permission, with no API to read or ask for it, and
        // drop the request silently while it is off.
        Footer(t("widget.pinHint"))
    }
}
