package app.isctcompanion.core

import android.webkit.CookieManager
import android.webkit.WebStorage
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewFeature
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** `NativeWebCookies` over the process `CookieManager`, the store every
 * school `WebView` reads. Core writes an account's sign-in cookies here
 * before it opens a school page, and clears every school sign-in, both
 * accounts', on sign-out and reset. It never reads this store back: it keeps
 * session cookies on disk itself (`SchoolBrowserHost.background` flushes it).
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
                if (!stored) throw sdkFailure(ErrorCode.CALLBACK, "WebView refused a school cookie")
            }
            // Session cookies would otherwise reach disk only on the next
            // periodic sync, after a process kill could already lose them.
            store.flush()
        }
    }

    /** Every view in this app is a school view (other sites open in the
     * browser), so clearing every school site clears the whole store, with
     * the pages' storage, and what a sign-in by hand left in its own when the
     * process was killed. */
    override suspend fun clear() {
        withContext(Dispatchers.Main) {
            suspendCancellableCoroutine<Unit> { done ->
                emptyStore(CookieManager.getInstance(), WebStorage.getInstance()) { done.resume(Unit) }
            }
            if (!WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) return@withContext
            val profiles = ProfileStore.getInstance()
            for (name in profiles.allProfileNames.filter { it.startsWith(SchoolBrowserHost.SIGN_IN_PROFILE) }) {
                val profile = profiles.getProfile(name) ?: continue
                suspendCancellableCoroutine<Unit> { done ->
                    emptyStore(profile.cookieManager, profile.webStorage) { done.resume(Unit) }
                }
            }
        }
    }
}

/** Removes a store's cookies and its pages' storage, on disk too. Runs on the
 * main thread, where [done] is called. */
fun emptyStore(cookies: CookieManager, storage: WebStorage, done: () -> Unit) {
    storage.deleteAllData()
    cookies.removeAllCookies {
        cookies.flush()
        done()
    }
}
