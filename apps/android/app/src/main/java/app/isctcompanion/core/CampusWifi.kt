package app.isctcompanion.core

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.net.wifi.WifiNetworkSuggestion
import android.provider.Settings
import androidx.activity.result.ActivityResult
import java.net.CookieManager
import java.net.CookiePolicy
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Requests and DNS use the same Android Network, including while the cell
 * network still carries ordinary internet traffic. The jar lasts for one tap. */
private class CampusWifiHttp(private val wifi: Network?) : NativeWifiHttp {
    // The splash sets `Domain=network-auth.com` from apac.network-auth.com, which
    // the default policy's RFC 2965 domain match rejects; the jar lasts one tap.
    private val cookies = CookieManager(null, CookiePolicy.ACCEPT_ALL)

    override suspend fun request(url: String, form: String?): WifiReply = withContext(Dispatchers.IO) {
        val address = URL(url)
        val network = wifi ?: throw sdkFailure(ErrorCode.NETWORK, "no Wi-Fi network")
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

/** Earlier builds suggested ScienceTokyo to the system, which kept it as a
 * second network of that name with its own MAC address: a sign-in on one did
 * not count on the other. Lingering keeps a connection over it until the
 * system moves to the person's own ScienceTokyo. */
internal fun forgetCampusWifiSuggestions(context: Context) {
    context.getSystemService(WifiManager::class.java)
        ?.removeNetworkSuggestions(emptyList(), WifiManager.ACTION_REMOVE_SUGGESTION_LINGER)
}

/** Saves ScienceTokyo among the person's own networks through the system's
 * dialog; `ask` shows it and answers with its result. */
internal class SystemWifiSave(private val ask: suspend (Intent) -> ActivityResult) : NativeWifiSave {
    override suspend fun save(ssid: String, passphrase: String): Boolean {
        val network = WifiNetworkSuggestion.Builder().setSsid(ssid).setWpa2Passphrase(passphrase).build()
        val intent = Intent(Settings.ACTION_WIFI_ADD_NETWORKS)
            .putParcelableArrayListExtra(Settings.EXTRA_WIFI_NETWORK_LIST, arrayListOf(network))
        val result = try {
            withContext(Dispatchers.Main) { ask(intent) }
        } catch (e: ActivityNotFoundException) {
            throw sdkFailure(ErrorCode.UNAVAILABLE, "no Wi-Fi add dialog: ${e.message}")
        }
        if (result.resultCode != Activity.RESULT_OK) return false
        // One answer per network asked for; an existing ScienceTokyo is kept.
        return result.data?.getIntegerArrayListExtra(Settings.EXTRA_WIFI_NETWORK_RESULT_LIST).orEmpty().any {
            it == Settings.ADD_WIFI_RESULT_SUCCESS || it == Settings.ADD_WIFI_RESULT_ALREADY_EXISTS
        }
    }
}

/** One tap: Core signs in when the phone is on ScienceTokyo, and asks [save]
 * to keep it when the phone is on neither campus network. */
internal suspend fun Session.signInOnCampusWifi(context: Context, save: NativeWifiSave): CampusWifiOutcome {
    val manager = context.getSystemService(ConnectivityManager::class.java)
        ?: throw sdkFailure(ErrorCode.UNAVAILABLE, "no ConnectivityManager")
    // A one-shot snapshot on tap also sees Wi-Fi when cellular is the default.
    @Suppress("DEPRECATION")
    val wifi = manager.allNetworks.firstOrNull { network ->
        manager.getNetworkCapabilities(network)?.let {
            it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) && it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        } == true
    }
    val addresses = wifi?.let { manager.getLinkProperties(it)?.linkAddresses }.orEmpty()
        .mapNotNull { it.address.hostAddress?.substringBefore('%') }
    val outcome = (campusWifiSignIn(addresses, CampusWifiHttp(wifi), save).value() as OperationResult.CampusWifi).outcome
    // Android validates again and moves traffic off cellular without waiting.
    wifi?.let { manager.reportNetworkConnectivity(it, true) }
    return outcome
}
