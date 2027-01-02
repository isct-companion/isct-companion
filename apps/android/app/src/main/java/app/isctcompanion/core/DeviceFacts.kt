package app.isctcompanion.core

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.PowerManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Reports the network and the battery saver to Core's planner, which weighs
 * them, for as long as the process lives. */
internal class DeviceFacts(
    private val context: Context,
    private val scope: CoroutineScope,
    private val report: (Hint) -> Unit,
) {
    private var network = SyncNetwork.UNKNOWN

    fun watch() {
        watchNetwork()
        watchPowerSaver()
    }

    private fun watchNetwork() {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return
        manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) = update(
                when {
                    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> SyncNetwork.WIFI
                    capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> SyncNetwork.CELLULAR
                    else -> SyncNetwork.UNKNOWN
                },
            )

            override fun onLost(network: Network) = update(SyncNetwork.OFFLINE)
        })
    }

    /** The system calls from a thread of its own. */
    private fun update(next: SyncNetwork) {
        scope.launch {
            if (network == next) return@launch
            network = next
            report(Hint.Network(next))
        }
    }

    private fun watchPowerSaver() {
        val power = context.getSystemService(PowerManager::class.java) ?: return
        report(Hint.PowerSaver(power.isPowerSaveMode))
        // A system broadcast still reaches a non-exported receiver.
        context.registerReceiver(
            object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) = report(Hint.PowerSaver(power.isPowerSaveMode))
            },
            IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED),
            Context.RECEIVER_NOT_EXPORTED,
        )
    }
}
