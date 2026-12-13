package app.isctcompanion.core

import android.webkit.CookieManager
import android.webkit.WebStorage
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** `NativeWebCookies` over the process `CookieManager`, the store every
 * school `WebView` reads. Core writes an account's sign-in cookies and the
 * web's site session here before it opens a school page, reads the school
 * cookies back for its cookie manager (a page landed signed in, the app went
 * to the background), and clears every school sign-in, both accounts', on
 * sign-out and reset.
 *
 * Core runs the calls one at a time and drops stale writes; each call here
 * answers once `CookieManager` reported it done, however long that takes.
 * `CookieManager` answers on the calling thread's looper, so every call is
 * made on the main thread. */
class WebCookieSeed : NativeWebCookies {
    override suspend fun write(cookies: List<WebCookie>) {
        withContext(Dispatchers.Main) {
            val store = CookieManager.getInstance()
            for (cookie in cookies) {
                // WebView's own parser takes the header as the school sent
                // it; a cookie rebuilt from its parts would lose the leading
                // dot of `Domain`.
                val stored = suspendCancellableCoroutine<Boolean> { done ->
                    store.setCookie(cookie.url, cookie.setCookie) { done.resume(it == true) }
                }
                if (!stored) throw SdkException.Callback("WebView refused a school cookie")
            }
            // Session cookies would otherwise reach disk only on the next
            // periodic sync, after a process kill could already lose them.
            store.flush()
        }
    }

    /** The school cookies at each URL Core names (`schoolCookieUrls`).
     * `CookieManager` gives only names and values per URL; Core completes
     * the domain, path and the rest by the known school host rules. */
    override suspend fun read(): List<WebCookieRead> =
        withContext(Dispatchers.Main) {
            val store = CookieManager.getInstance()
            schoolCookieUrls().flatMap { url ->
                val header = store.getCookie(url) ?: return@flatMap emptyList()
                header.split(";").mapNotNull { part ->
                    val pair = part.trim()
                    val split = pair.indexOf('=')
                    if (split <= 0) return@mapNotNull null
                    WebCookieRead(
                        url = url,
                        name = pair.substring(0, split),
                        value = pair.substring(split + 1),
                        domain = null,
                        path = null,
                        secure = null,
                        httpOnly = null,
                        expires = null,
                    )
                }
            }
        }

    /** Every view in this app is a school view (other sites open in the
     * browser), so clearing every school site clears the whole store, with
     * the pages' storage. */
    override suspend fun clear() {
        withContext(Dispatchers.Main) {
            val store = CookieManager.getInstance()
            suspendCancellableCoroutine<Unit> { done -> store.removeAllCookies { done.resume(Unit) } }
            WebStorage.getInstance().deleteAllData()
            store.flush()
        }
    }
}
