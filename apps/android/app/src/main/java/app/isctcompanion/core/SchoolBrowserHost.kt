package app.isctcompanion.core

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.MutableContextWrapper
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.print.PrintAttributes
import android.print.PrintManager
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.DownloadListener
import android.webkit.HttpAuthHandler
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.MimeTypeMap
import android.webkit.RenderProcessGoneDetail
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.webkit.CookieManagerCompat
import androidx.webkit.Profile
import androidx.webkit.ProfileStore
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONTokener

/** Native storage and UI transport for Core’s resident views and popup trees. */
class SchoolBrowserHost(private val context: Context) : NativeBrowser {
    private val lock = Any()
    private var events: BrowserEvents? = null
    private var closedForGood = false
    private val main = Handler(Looper.getMainLooper())

    // Main-thread state.
    private val views = mutableStateMapOf<SchoolSite, Tab>()
    private val tabs = mutableMapOf<BrowserId, Tab>()

    /** A view for signing in by hand (`ensureApart`), and the sites whose
     * views it stands in for. */
    private class Apart(val tab: Tab, val over: List<SchoolSite>)
    private val apart = mutableStateListOf<Apart>()

    /** The surface Core last put in front: the screen that holds its site's
     * front page, and the only site whose pages hand over files. */
    var presented by mutableStateOf<SchoolWebSurface?>(null)
        private set
    /** The activity in front. Views outlive it, so each holds it through a
     * MutableContextWrapper: WebView adds the windows for a page's own
     * controls (a `<select>` list, a date picker) with that context, and an
     * application context has no window token to add them under. */
    private var activity: Activity? = null
    var onOpenExternal: ((Uri) -> Unit)? = null
    /** A file a page handed over: its URL, the linking page, and WebView's
     * Content-Disposition and MIME type. Core fetches and names it. */
    var onDownload: ((url: String, referer: String?, contentDisposition: String?, mimeType: String?) -> Unit)? = null

    /** The sign-in a server of the page on screen asked for. */
    var signIn by mutableStateOf<SignInRequest?>(null)
        private set

    /** The files the page on screen asked to choose, while its picker is
     * due or open. */
    var files by mutableStateOf<FileRequest?>(null)
        private set

    /** Where the chosen text scale is kept on this device (設定 › ウェブ). */
    private val preferences = context.getSharedPreferences("web", Context.MODE_PRIVATE)

    /** Text scale for school pages, in percent; starts above 100 for readability. */
    var textScale by mutableIntStateOf(
        preferences.getInt(TEXT_SCALE, 115).takeIf { it in textScales } ?: 115,
    )
        private set

    /** The sites' looks Core sent (`setLook`), for every view and popup from
     * the start of each document. */
    private var look: List<String> = emptyList()

    /** The app left the screen and may be killed there: the session cookies
     * the school pages set go to disk now, not at the next periodic sync.
     * Without a view none were set, and the store is left alone. */
    fun background() {
        if (tabs.isNotEmpty()) CookieManager.getInstance().flush()
    }

    // NativeBrowser (Core worker threads)

    override fun attach(events: BrowserEvents) {
        synchronized(lock) { this.events = events }
    }

    override fun ensure(browser: BrowserId, initialUrl: String) {
        admit()
        main.post { create(browser, initialUrl) }
    }

    override fun ensureApart(browser: BrowserId, initialUrl: String, over: List<SchoolSite>) {
        admit()
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE) ||
            !WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)
        ) {
            throw sdkFailure(ErrorCode.CALLBACK, "This WebView keeps one cookie store")
        }
        main.post { createApart(browser, initialUrl, over) }
    }

    override suspend fun apartCookies(browser: BrowserId): List<WebCookieRead> = withContext(Dispatchers.Main) {
        val view = apart.firstOrNull { it.tab.id == browser }?.tab ?: throw sessionClosed()
        val store = WebViewCompat.getProfile(view.webView).cookieManager
        identityPages(browser.site)
            .flatMap { CookieManagerCompat.getCookieInfo(store, it) }
            .distinct()
            .mapNotNull(::readCookieInfo)
    }

    override fun dispatch(command: BrowserCommand) {
        admit()
        main.post { perform(command) }
    }

    override fun dispose(browser: BrowserId) {
        main.post {
            tabs[browser]?.let(::discard)
            runCatching { listener()?.closed(browser) }
        }
    }

    override fun setLook(scripts: List<String>) {
        admit()
        main.post {
            look = scripts
            for (tab in tabs.values) addLook(tab)
        }
    }

    override fun present(front: SchoolWebSurface?) {
        main.post { presented = front }
    }

    /** While Core signs a view in, it and its popups are out of sight and take
     * no touch; the web screen shows Core's panel (`access`) instead. */
    override fun cover(browser: BrowserId, covered: Boolean) {
        main.post {
            val view = tabs[browser]?.takeIf { it.opener == null } ?: return@post
            for (tab in view.popups + view) {
                tab.webView.visibility = if (covered) android.view.View.INVISIBLE else android.view.View.VISIBLE
            }
        }
    }

    override fun shutdown() {
        synchronized(lock) {
            closedForGood = true
        }
        main.post {
            for (view in views.values + apart.map { it.tab }) discard(view)
        }
    }

    private fun admit() {
        if (synchronized(lock) { closedForGood }) throw sessionClosed()
    }

    private fun listener(): BrowserEvents? = synchronized(lock) { events }

    // Presentation (main thread)

    /** What stands for `site`: its resident view, if Core created one, or
     * the sign-in by hand in its place. */
    private fun view(site: SchoolSite): Tab? = signInOver(site) ?: views[site]

    private fun signInOver(site: SchoolSite): Tab? = apart.firstOrNull { site in it.over }?.tab

    fun webView(site: SchoolSite): WebView? = view(site)?.webView

    /** What the person sees for `site`: its newest popup, else its view. */
    fun front(site: SchoolSite): WebView? = view(site)?.front?.webView

    /** Closes the popup in front of `site`'s view, or leaves the sign-in by
     * hand in its place, as the bar over it does. */
    fun closeFront(site: SchoolSite) {
        (signInOver(site) ?: views[site]?.popups?.lastOrNull())?.let(::close)
    }

    /** Prints the page on screen through the system print panel. Pages that
     * call `window.print()` reach nothing: WebView has no hook for it, and
     * no script is injected to add one. */
    fun print(site: SchoolSite, activity: Context) {
        val webView = front(site) ?: return
        val name = webView.title?.takeIf { it.isNotBlank() } ?: WebRouter.name(site)
        activity.getSystemService(PrintManager::class.java)
            ?.print(name, webView.createPrintDocumentAdapter(name), PrintAttributes.Builder().build())
    }

    /** Hands every view the activity now in front, for the windows its
     * page's own controls add. */
    fun attachActivity(activity: Activity) {
        this.activity = activity
        for (tab in tabs.values) (tab.webView.context as? MutableContextWrapper)?.baseContext = activity
    }

    /** Lets go of a destroyed activity, so no view keeps it alive. */
    fun detachActivity(activity: Activity) {
        if (this.activity !== activity) return
        this.activity = null
        for (tab in tabs.values) (tab.webView.context as? MutableContextWrapper)?.baseContext = context
    }

    /** Applies and keeps a text scale on every open page. */
    fun chooseTextScale(percent: Int) {
        textScale = percent
        preferences.edit().putInt(TEXT_SCALE, percent).apply()
        for (tab in tabs.values) tab.webView.settings.textZoom = percent
    }

    /** A view over the app's one store, or over that of `profile`. */
    @SuppressLint("SetJavaScriptEnabled")
    private fun newWebView(profile: Profile? = null): WebView {
        val webView = WebView(MutableContextWrapper(activity ?: context))
        // Before anything else is asked of the view.
        profile?.let { WebViewCompat.setProfile(webView, it.name) }
        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            javaScriptCanOpenWindowsAutomatically = true
            // WebView names no address for a new window, so Core could not
            // open one in a sign-in's place; without windows WebView does.
            setSupportMultipleWindows(profile == null)
            // Larger text without zooming the layout, so fixed-width pages still fit.
            textZoom = textScale
            builtInZoomControls = true
            displayZoomControls = false
            loadWithOverviewMode = true
            useWideViewPort = true
        }
        // One cookie store, which Core seeds with the account's sign-in; SSO
        // crosses sites.
        (profile?.cookieManager ?: CookieManager.getInstance()).setAcceptThirdPartyCookies(webView, true)
        return webView
    }

    private fun create(id: BrowserId, initialUrl: String) {
        if (views[id.site]?.id == id) return
        views[id.site]?.let(::discard)
        val view = Tab(id, newWebView(), opener = null)
        views[id.site] = view
        register(view)
        if (Uri.parse(initialUrl).scheme.isNullOrEmpty()) {
            close(view)
            return
        }
        view.webView.loadUrl(initialUrl)
    }

    /** The sign-in's store is a profile of its own, one per account (`id`
     * names the account's portal). A profile is on disk and cannot be deleted
     * once used, so it is emptied before the first page, whatever a killed
     * process left, and again as the view goes (`discard`). */
    private fun createApart(id: BrowserId, initialUrl: String, over: List<SchoolSite>) {
        val profile = ProfileStore.getInstance().getOrCreateProfile(SIGN_IN_PROFILE + id.site.name)
        val view = Tab(id, newWebView(profile), opener = null)
        apart.add(Apart(view, over))
        register(view)
        emptyStore(profile.cookieManager, profile.webStorage) {
            if (tabs[id] === view) view.webView.loadUrl(initialUrl)
        }
    }

    /** A window Core admitted as `id`, handed to WebView to load the page's
     * own request into, so a posted form and `window.opener` survive. */
    private fun openPopup(id: BrowserId, opener: Tab): Tab {
        val popup = Tab(id, newWebView(), opener)
        popup.root.popups.add(popup)
        register(popup)
        // No history yet: Core's Back closes it until it has some.
        popup.reportHistory()
        return popup
    }

    /** Puts the looks in place of those `tab` had, from its next document
     * on: before its first, for a tab being registered. WebView runs them in
     * every frame; each script leaves frames alone itself. */
    private fun addLook(tab: Tab) {
        tab.look.forEach(ScriptHandler::remove)
        tab.look = if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            look.map { WebViewCompat.addDocumentStartJavaScript(tab.webView, it, setOf("*")) }
        } else {
            if (look.isNotEmpty()) Log.w("school-web", "This WebView runs no document-start scripts")
            emptyList()
        }
    }

    private fun register(tab: Tab) {
        addLook(tab)
        tabs[tab.id] = tab
        tab.webView.webViewClient = tab.client
        tab.webView.webChromeClient = tab.chrome
        tab.webView.setDownloadListener(tab.downloads)
    }

    private fun perform(command: BrowserCommand) {
        val tab = tabs[command.browser]
        if (tab == null) {
            // A command for a view that no longer exists closes that generation.
            runCatching { listener()?.closed(command.browser) }
            return
        }
        val webView = tab.webView
        when (val action = command.action) {
            is BrowserAction.Navigate -> {
                if (Uri.parse(action.url).scheme.isNullOrEmpty()) {
                    fail(tab, command.actionId, "Invalid URL")
                } else {
                    webView.loadUrl(action.url)
                }
            }
            is BrowserAction.GoBack -> webView.goBack()
            is BrowserAction.GoForward -> webView.goForward()
            is BrowserAction.EvaluateOnPage -> {
                val events = listener() ?: return
                // Recheck the visible main document after commands reach the UI thread.
                val allowed = tab.opener == null && tab.page == action.page && !tab.loading && webView.isShown
                    && webView.hasWindowFocus() && webView.windowVisibility == View.VISIBLE
                    && runCatching {
                        events.pageScriptAllowed(action.page, command.actionId, webView.url.orEmpty())
                    }.getOrDefault(false)
                if (!allowed) {
                    runCatching { events.pageScriptResult(action.page, command.actionId, null) }
                    return
                }
                webView.evaluateJavascript(action.script) { raw ->
                    val result = runCatching { JSONTokener(raw).nextValue() as? String }.getOrNull()
                    runCatching { events.pageScriptResult(action.page, command.actionId, result) }
                }
            }
            // Scripts report through navigation relays.
            is BrowserAction.Evaluate -> webView.evaluateJavascript(action.script, null)
        }
    }

    private fun fail(tab: Tab, cause: ULong?, detail: String) {
        runCatching { listener()?.loadFailed(tab.nextPage(), cause, null, LoadFailure.OTHER, detail) }
    }

    /** Closes `tab` for good and tells Core. Core closes the popups it opened. */
    private fun close(tab: Tab) {
        discard(tab)
        runCatching { listener()?.closed(tab.id) }
    }

    /** Destroys `tab` and every popup opened from it. */
    private fun discard(tab: Tab) {
        val root = tab.root
        val gone = root.popups.filter { it.descendsFrom(tab) } + listOfNotNull(root.takeIf { it === tab })
        for (each in gone) {
            if (signIn?.browser == each.id) signIn?.answer(null, null)
            if (files?.browser == each.id) files?.answer(null)
            tabs.remove(each.id)
            (each.webView.parent as? ViewGroup)?.removeView(each.webView)
            each.webView.destroy()
        }
        root.popups.removeAll(gone)
        if (views[tab.id.site] === tab) views.remove(tab.id.site)
        if (apart.removeAll { it.tab === tab }) {
            ProfileStore.getInstance().getProfile(SIGN_IN_PROFILE + tab.id.site.name)
                ?.let { emptyStore(it.cookieManager, it.webStorage) {} }
        }
    }

    private fun decide(request: NavigationRequest): NavigationDecision? =
        runCatching { listener()?.navigation(request) }.getOrNull()

    /** Whether the person is looking at `tab`: the front page of the site
     * Core presents, attached to a screen and not covered. */
    private fun shown(tab: Tab): Boolean =
        tab.webView.isShown && runCatching { listener()?.canPresentUi(tab.id) }.getOrNull() == true

    /** A view or popup, its load sequence and its WebView callbacks. */
    private inner class Tab(val id: BrowserId, val webView: WebView, val opener: Tab?) {
        val root: Tab = opener?.root ?: this

        /** On a resident view: its popups and theirs, oldest first. */
        val popups = mutableStateListOf<Tab>()

        val front: Tab get() = popups.lastOrNull() ?: this

        var look: List<ScriptHandler> = emptyList()

        var sequence: ULong = 0u
            private set

        val page: PageId get() = PageId(id, sequence)

        fun nextPage(): PageId {
            sequence++
            return page
        }

        /** The address whose main-frame load failed. WebView still commits
         * and finishes an error page for it, which is no page to report;
         * matched by address because WebView orders the error and the error
         * page's start differently across versions. */
        private var failedUrl: String? = null
        /** The server and realm last answered with a user name and password. */
        private var lastSignIn: Pair<String, String>? = null

        /** POST starts do not reach shouldOverrideUrlLoading. Keep the native
         * loading fact so a queued OTP command cannot use the previous document. */
        var loading = false
            private set

        /** A page loaded here; a popup that never got one is empty. */
        private var loaded = false

        fun descendsFrom(ancestor: Tab): Boolean = generateSequence(this) { it.opener }.any { it === ancestor }

        /** Where this view's or popup's own history can go, for Core's Back
         * and Forward. */
        fun reportHistory() {
            runCatching { listener()?.historyChanged(id, webView.canGoBack(), webView.canGoForward()) }
        }

        /** A popup whose first page went to the system browser or was refused
         * stays blank; close it as a browser closes such a tab. */
        private fun closeIfEmpty(request: WebResourceRequest) {
            if (opener != null && !loaded && request.isForMainFrame) main.post { if (tabs[id] === this) close(this) }
        }

        val client = object : WebViewClient() {
            // WebView asks here for links, GET forms, scripts and redirects in
            // any frame, never for a POST, back/forward or reload.
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                val navigation = NavigationRequest(
                    page,
                    request.url.toString(),
                    request.isForMainFrame,
                    if (request.isRedirect) NavigationKind.Other else NavigationKind.Unknown,
                    request.hasGesture(),
                    // Touch has no gesture for a new tab.
                    elsewhere = false,
                )
                return when (val decision = decide(navigation)) {
                    is NavigationDecision.Allow -> false
                    is NavigationDecision.External -> {
                        onOpenExternal?.invoke(Uri.parse(decision.url))
                        closeIfEmpty(request)
                        true
                    }
                    // SkipEntry answers only a resubmission from history,
                    // which WebView never makes (it fails with ERR_CACHE_MISS).
                    is NavigationDecision.Deny, is NavigationDecision.SkipEntry, null -> {
                        closeIfEmpty(request)
                        true
                    }
                }
            }

            /** A server asking for a user name and password gets the sign-in
             * dialog a browser shows, on the page on screen; a page off screen,
             * or one already asking, gets the server's own 401 page. The
             * credential is WebView's for this process and never stored. */
            override fun onReceivedHttpAuthRequest(view: WebView, handler: HttpAuthHandler, host: String, realm: String) {
                if (!shown(this@Tab) || signIn != null) return handler.cancel()
                // WebView asks again for the same server when the last answer failed.
                val retry = lastSignIn == host to realm
                lastSignIn = host to realm
                signIn = SignInRequest(id, host, retry) { user, password ->
                    signIn = null
                    if (user != null && password != null) handler.proceed(user, password) else handler.cancel()
                }
            }

            override fun onFormResubmission(view: WebView, dontResend: Message, resend: Message) {
                val navigation = NavigationRequest(
                    page, view.url.orEmpty(), true, NavigationKind.FormResubmit(fromHistory = false), false,
                    elsewhere = false,
                )
                // Core loads the page again with GET when it refuses.
                if (decide(navigation) is NavigationDecision.Allow) resend.sendToTarget() else dontResend.sendToTarget()
            }

            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                loading = true
                if (url != failedUrl) failedUrl = null
            }

            override fun onPageFinished(view: WebView, url: String?) {
                loading = false
                url ?: return
                if (url == failedUrl) {
                    failedUrl = null
                    return
                }
                if (url != BLANK) loaded = true
                // WebView exposes no request id here; never label a late load with an action.
                runCatching { listener()?.pageLoaded(nextPage(), null, url) }
            }

            // Every committed entry, same-document ones (`pushState`) included.
            override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
                reportHistory()
            }

            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (!request.isForMainFrame) return
                loading = false
                val url = request.url.toString()
                val detail = error.description.toString()
                val reason = failure(error.errorCode, detail)
                // Nothing commits for a cancelled load.
                if (reason != LoadFailure.CANCELLED) failedUrl = url
                runCatching { listener()?.loadFailed(nextPage(), null, url, reason, detail) }
            }

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                if (tabs[id] === this@Tab) close(this@Tab)
                return true
            }
        }

        /** WebView hands over a response it cannot show; Core downloads it
         * (`onDownload`), never the system DownloadManager. Only the site
         * Core presents saves files, whichever of its pages handed it over:
         * a popup opened for a file may not be attached yet. */
        val downloads = DownloadListener { url, _, contentDisposition, mimeType, _ ->
            val save = onDownload
            if (presented?.site != id.site || save == null) return@DownloadListener
            // The page that linked the file; a popup opened for it has none yet.
            val referer = generateSequence(this) { it.opener }
                .firstNotNullOfOrNull { tab -> tab.webView.url?.takeIf { it.startsWith("https:") } }
            save(url, referer, contentDisposition, mimeType)
            // A popup opened only for this file has nothing left; Core closes it.
            runCatching { listener()?.becameDownload(page, loaded, DownloadDisposition.SAVED) }
        }

        val chrome = object : WebChromeClient() {
            // WebView names no URL until the window navigates; that first
            // navigation reaches Core from the popup like any other.
            override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
                val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
                val request = NewWindowRequest(page, BLANK, NavigationKind.Unknown, isUserGesture, null, null, null)
                return when (val decision = runCatching { listener()?.newWindow(request) }.getOrNull()) {
                    is NewWindowDecision.Popup -> {
                        transport.webView = openPopup(decision.browser, this@Tab).webView
                        resultMsg.sendToTarget()
                        true
                    }
                    is NewWindowDecision.External -> {
                        onOpenExternal?.invoke(Uri.parse(decision.url))
                        false
                    }
                    is NewWindowDecision.Deny, null -> false
                }
            }

            override fun onCloseWindow(window: WebView) {
                if (opener != null && tabs[id] === this@Tab) close(this@Tab)
            }

            override fun onJsAlert(view: WebView, url: String, message: String, result: JsResult) =
                handleHiddenDialog(result)

            override fun onJsConfirm(view: WebView, url: String, message: String, result: JsResult) =
                handleHiddenDialog(result)

            override fun onJsPrompt(view: WebView, url: String, message: String, defaultValue: String?, result: JsPromptResult) =
                handleHiddenDialog(result)

            override fun onJsBeforeUnload(view: WebView, url: String, message: String, result: JsResult) =
                handleHiddenDialog(result, leaving = true)

            /** A file input opens the system picker for the page on screen,
             * as a dialog does; a page off screen chooses nothing. */
            override fun onShowFileChooser(
                view: WebView,
                callback: ValueCallback<Array<Uri>>,
                params: FileChooserParams,
            ): Boolean {
                if (!shown(this@Tab) || files != null) {
                    callback.onReceiveValue(null)
                    return true
                }
                files = FileRequest(id, chooser(params)) { uris ->
                    files = null
                    callback.onReceiveValue(uris)
                }
                return true
            }
        }

        // The default WebView dialog opens on the Activity, even for a detached tab.
        private fun handleHiddenDialog(result: JsResult, leaving: Boolean = false): Boolean {
            if (shown(this)) return false
            if (leaving) result.confirm() else result.cancel()
            return true
        }
    }

    /** A server's request for a user name and password (HTTP Basic, Digest,
     * NTLM). [answer] runs once: the typed pair, or nulls for Cancel. */
    class SignInRequest(
        val browser: BrowserId,
        val host: String,
        /** The last pair for this server was not accepted. */
        val retry: Boolean,
        answer: (String?, String?) -> Unit,
    ) {
        private var reply: ((String?, String?) -> Unit)? = answer

        fun answer(user: String?, password: String?) {
            val reply = reply ?: return
            this.reply = null
            reply(user, password)
        }
    }

    /** Files a page's file input asked for: the picker [intent] to launch,
     * once, and [answer], which runs once with the chosen files or null. */
    class FileRequest(val browser: BrowserId, val intent: Intent, answer: (Array<Uri>?) -> Unit) {
        /** Set once the picker is up, so a recreated screen does not open
         * it again; its result reaches the new screen. */
        var launched = false

        private var reply: ((Array<Uri>?) -> Unit)? = answer

        fun answer(uris: Array<Uri>?) {
            val reply = reply ?: return
            this.reply = null
            reply(uris)
        }
    }

    companion object {
        private const val TEXT_SCALE = "textScale"
        private const val BLANK = "about:blank"

        /** Starts the name of every profile a sign-in by hand uses. */
        const val SIGN_IN_PROFILE = "sign-in-"

        /** The text scales offered for school pages, in percent. */
        val textScales = listOf(100, 115, 130)

        /** The system picker for a file input. WebView's own
         * `FileChooserParams.createIntent` keeps only the first accepted type,
         * passes an extension such as `.pdf` as a MIME type and never asks
         * for several files, so the intent is built here: extensions are
         * looked up, and an unknown one accepts anything rather than nothing. */
        private fun chooser(params: WebChromeClient.FileChooserParams): Intent {
            val accepted = params.acceptTypes.flatMap { it.split(',') }.map { it.trim().lowercase() }.filter { it.isNotEmpty() }
            val types = accepted.map { if (it.startsWith('.')) MimeTypeMap.getSingleton().getMimeTypeFromExtension(it.drop(1)) else it }
            val mimes = if (types.isEmpty() || null in types) listOf("*/*") else types.filterNotNull().distinct()
            return Intent(Intent.ACTION_GET_CONTENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mimes.singleOrNull() ?: "*/*")
                .putExtra(Intent.EXTRA_MIME_TYPES, mimes.toTypedArray())
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, params.mode == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE)
        }

        /** The files a picker returned, one or several; null when it was
         * closed without a choice. */
        fun chosen(resultCode: Int, data: Intent?): Array<Uri>? {
            if (resultCode != Activity.RESULT_OK || data == null) return null
            val clip = data.clipData
            val uris = if (clip != null) (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri } else listOfNotNull(data.data)
            return uris.toTypedArray().takeIf { it.isNotEmpty() }
        }

        /** WebView's main-frame error, in Core's terms. Chromium's net error
         * name is more precise than the code for a few, so it is read first.
         * ERR_CACHE_MISS (back or forward to a form result WebView will not
         * resend) is `Other`: the notice's Reopen loads its address again
         * with GET. */
        private fun failure(code: Int, detail: String): LoadFailure = when {
            "ERR_ABORTED" in detail -> LoadFailure.CANCELLED
            "ERR_INTERNET_DISCONNECTED" in detail -> LoadFailure.OFFLINE
            "ERR_CLEARTEXT_NOT_PERMITTED" in detail -> LoadFailure.CLEARTEXT
            // A certificate WebView's default SSL handling refused.
            "ERR_CERT_" in detail || "ERR_SSL_" in detail -> LoadFailure.INSECURE
            else -> when (code) {
                WebViewClient.ERROR_HOST_LOOKUP -> LoadFailure.HOST_NOT_FOUND
                WebViewClient.ERROR_CONNECT, WebViewClient.ERROR_TIMEOUT, WebViewClient.ERROR_IO -> LoadFailure.UNREACHABLE
                WebViewClient.ERROR_FAILED_SSL_HANDSHAKE -> LoadFailure.INSECURE
                else -> LoadFailure.OTHER
            }
        }
    }
}
