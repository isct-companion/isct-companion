package app.isctcompanion.core

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiManager
import android.net.wifi.WifiNetworkSuggestion
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.isctcompanion.IsctApplication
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
        val network = wifi ?: throw SdkException.Network("network")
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
            throw SdkException.Network("network")
        } finally {
            connection.disconnect()
        }
    }
}

/** One sign-in, from the settings row or [CampusWifiWork]; Core decides
 * whether there is anything to do and answers with a message key. */
internal suspend fun Session.signInOnCampusWifi(context: Context): String {
    val manager = context.getSystemService(ConnectivityManager::class.java) ?: throw SdkException.Unavailable("unavailable")
    // A one-shot snapshot on tap also sees Wi-Fi when cellular is the default.
    @Suppress("DEPRECATION")
    val wifi = manager.allNetworks.firstOrNull { network ->
        manager.getNetworkCapabilities(network)?.let {
            it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) && it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        } == true
    }
    val addresses = wifi?.let { manager.getLinkProperties(it)?.linkAddresses }.orEmpty()
        .mapNotNull { it.address.hostAddress?.substringBefore('%') }
    val key = (campusWifiSignIn(addresses, CampusWifiHttp(wifi)).value() as OperationResult.Text).value
    // Android validates again and moves traffic off cellular without waiting.
    wifi?.let { manager.reportNetworkConnectivity(it, true) }
    return key
}

/** Hands ScienceTokyo to the system, which joins it whenever it is in range
 * (it asks the person once), and wakes [CampusWifiReceiver] on each Wi-Fi
 * behind a sign-in portal. A reboot clears the wake, not the suggestion. */
internal fun armCampusWifi(context: Context) {
    val network = campusWifiNetwork()
    context.getSystemService(WifiManager::class.java)?.addNetworkSuggestions(listOf(
        WifiNetworkSuggestion.Builder().setSsid(network.ssid).setWpa2Passphrase(network.passphrase).build(),
    ))
    watchCampusWifi(context)
}

private fun watchCampusWifi(context: Context) {
    val wake = PendingIntent.getBroadcast(
        context, 0, Intent(context, CampusWifiReceiver::class.java),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
    )
    // The same PendingIntent replaces the earlier registration.
    context.getSystemService(ConnectivityManager::class.java)?.registerNetworkCallback(
        NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addCapability(NetworkCapabilities.NET_CAPABILITY_CAPTIVE_PORTAL)
            .build(),
        wake,
    )
}

/** After a reboot, the wake comes back for a phone that suggested the network. */
internal fun rewatchCampusWifi(context: Context) {
    if (context.getSystemService(WifiManager::class.java)?.networkSuggestions?.isNotEmpty() == true) {
        watchCampusWifi(context)
    }
}

/** A Wi-Fi with a sign-in portal came up; Core tells ScienceTokyo apart. */
class CampusWifiReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        WorkManager.getInstance(context).enqueueUniqueWork(
            "campus-wifi", ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<CampusWifiWork>()
                .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST).build(),
        )
    }
}

/** Signs in out of front, silently: the settings row reports what a tap does. */
class CampusWifiWork(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val model = (applicationContext as IsctApplication).model
        val session = withContext(Dispatchers.Main) {
            model.start()
            model.session
        } ?: return Result.success()
        runCatching { session.signInOnCampusWifi(applicationContext) }
            .onSuccess { Log.i("isct", "campus wifi: $it") }
            .onFailure { Log.w("isct", "campus wifi", it) }
        return Result.success()
    }
}
