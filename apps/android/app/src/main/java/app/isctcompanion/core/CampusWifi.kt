package app.isctcompanion.core

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import java.net.CookieManager
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Requests and DNS use the same Android Network, including while the cell
 * network still carries ordinary internet traffic. The jar lasts for one tap. */
private class CampusWifiHttp(private val wifi: Network?) : NativeWifiHttp {
    private val cookies = CookieManager()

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
    return (campusWifiSignIn(addresses, CampusWifiHttp(wifi)).value() as OperationResult.Text).value
}
