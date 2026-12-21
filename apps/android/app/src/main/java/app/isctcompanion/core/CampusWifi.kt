package app.isctcompanion.core

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSuggestion
import android.provider.Settings
import android.widget.Toast
import androidx.activity.result.ActivityResult
import app.isctcompanion.design.t
import java.net.CookieManager
import java.net.CookiePolicy
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withContext

/** The phone's Wi-Fi during one sign-in, as [ConnectivityManager] tracks it.
 * Core reads its addresses, waits on its changes after saving ScienceTokyo,
 * and sends requests and DNS over that same [Network], also while cellular
 * still carries ordinary traffic. [ask] shows a system screen: the dialog that
 * keeps ScienceTokyo among the person's own networks, or the Wi-Fi panel, on
 * which [hintPick] tells the person to pick it. */
private class CampusWifi(
    private val manager: ConnectivityManager,
    private val ask: suspend (Intent) -> ActivityResult,
    private val hintPick: () -> Unit,
) : NativeAndroidWifi, AutoCloseable {
    // A one-shot snapshot also sees Wi-Fi when cellular is the default; the
    // callback below keeps it current.
    @Suppress("DEPRECATION")
    @Volatile
    var network: Network? = manager.allNetworks.firstOrNull { network ->
        manager.getNetworkCapabilities(network)?.let {
            it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) && it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        } == true
    }
        private set
    private val changes = Channel<Unit>(Channel.CONFLATED)
    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = changed(network)
        override fun onLinkPropertiesChanged(network: Network, properties: LinkProperties) = changed(network)
        override fun onLost(network: Network) {
            if (this@CampusWifi.network == network) this@CampusWifi.network = null
            changes.trySend(Unit)
        }
    }

    // The splash sets `Domain=network-auth.com` from apac.network-auth.com, which
    // the default policy's RFC 2965 domain match rejects; the jar lasts one tap.
    private val cookies = CookieManager(null, CookiePolicy.ACCEPT_ALL)

    init {
        val wifi = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
        manager.registerNetworkCallback(wifi, callback)
    }

    private fun changed(network: Network) {
        this.network = network
        changes.trySend(Unit)
    }

    override fun close() = manager.unregisterNetworkCallback(callback)

    override fun addresses(): List<String> =
        network?.let { manager.getLinkProperties(it)?.linkAddresses }.orEmpty()
            .mapNotNull { it.address.hostAddress?.substringBefore('%') }

    override suspend fun changed() = changes.receive()

    override suspend fun save(ssid: String, passphrase: String) {
        val before = network
        val network = WifiNetworkSuggestion.Builder().setSsid(ssid).setWpa2Passphrase(passphrase).build()
        val intent = Intent(Settings.ACTION_WIFI_ADD_NETWORKS)
            .putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, arrayListOf(network))
        val result = try {
            withContext(Dispatchers.Main) { ask(intent) }
        } catch (e: ActivityNotFoundException) {
            throw sdkFailure(ErrorCode.UNAVAILABLE, "no Wi-Fi add dialog: ${e.message}")
        }
        // One answer per network asked for; an existing ScienceTokyo is kept.
        val answers = if (result.resultCode == Activity.RESULT_OK) {
            result.data?.getIntegerArrayListExtra(Settings.EXTRA_WIFI_NETWORK_RESULT_LIST).orEmpty()
        } else {
            emptyList()
        }
        when {
            Settings.ADD_WIFI_RESULT_SUCCESS in answers -> Unit
            Settings.ADD_WIFI_RESULT_ALREADY_EXISTS in answers -> pick(before)
            else -> throw sdkFailure(ErrorCode.CANCELLED, "The person did not keep $ssid.")
        }
    }

    /** Lets the person pick a network on the system's Wi-Fi panel. Android stops
     * joining a kept ScienceTokyo by itself once it finds no internet behind
     * the sign-in page, and only a pick by hand gets past that. Returns once
     * the phone has an address on a Wi-Fi other than [before], or the panel
     * closes. */
    private suspend fun pick(before: Network?) = coroutineScope {
        val panel = async(Dispatchers.Main) {
            hintPick()
            ask(Intent(Settings.Panel.ACTION_WIFI))
        }
        val moved = async { while (network == before || addresses().none { '.' in it }) changed() }
        select {
            panel.onAwait {}
            moved.onAwait {}
        }
        panel.cancel()
        moved.cancel()
    }

    override suspend fun request(url: String, form: String?): WifiReply = withContext(Dispatchers.IO) {
        val address = URL(url)
        val network = network ?: throw sdkFailure(ErrorCode.NETWORK, "no Wi-Fi network")
        val connection = network.openConnection(address, Proxy.NO_PROXY) as HttpURLConnection
        try {
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.connectTimeout = 5000
            connection.readTimeout = 15000
            for ((key, values) in cookies.get(address.toURI(), emptyMap())) {
                for (value in values) connection.addRequestProperty(key, value)
            }
            if (form != null) {
                val body = form.toByteArray(Charsets.UTF_8)
                connection.requestMethod = "POST"
                connection.doOutput = true
                connection.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
                connection.setFixedLengthStreamingMode(body.size)
                connection.outputStream.use { it.write(body) }
            }
            val status = connection.responseCode
            cookies.put(address.toURI(), connection.headerFields)
            val body = if (status in 200..299) connection.inputStream.bufferedReader().use { it.readText() } else ""
            WifiReply(status.toUShort(), connection.getHeaderField("Location"), body)
        } catch (e: java.io.IOException) {
            // Core logs the detail: which of DNS, TLS or a timeout failed.
            throw sdkFailure(ErrorCode.NETWORK, "${e.javaClass.simpleName}: ${e.message}")
        } finally {
            connection.disconnect()
        }
    }
}

/** One tap: Core signs in when the phone is on ScienceTokyo, and otherwise
 * keeps it or has the person pick it through [ask], waits for the phone to
 * move onto it, then signs in.
 * [progress] gets the copy key of each stage as it starts. */
internal suspend fun Session.signInOnCampusWifi(
    context: Context,
    ask: suspend (Intent) -> ActivityResult,
    progress: (String) -> Unit,
): CampusWifiOutcome {
    val manager = context.getSystemService(ConnectivityManager::class.java)
        ?: throw sdkFailure(ErrorCode.UNAVAILABLE, "no ConnectivityManager")
    val stages = object : NativeWifiProgress {
        override fun show(copyKey: String) = progress(copyKey)
    }
    val hintPick = {
        Toast.makeText(context, t("tools.campusWifi.pickScienceTokyo"), Toast.LENGTH_LONG).show()
    }
    return CampusWifi(manager, ask, hintPick).use { wifi ->
        val outcome = (campusWifiSignIn(wifi, stages).value() as OperationResult.CampusWifi).outcome
        // Android validates again and moves traffic off cellular without waiting.
        wifi.network?.let { manager.reportNetworkConnectivity(it, true) }
        outcome
    }
}
