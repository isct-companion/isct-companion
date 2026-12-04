package app.isctcompanion.core

import app.isctcompanion.design.t
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONObject

/** Which school page is on screen. Two entries share the resident views: the
 * ウェブ tab (site switcher) and pushes from a course or assignment. Opening a
 * page asks Core (`openSchool`), which seeds the account's sign-in, then
 * ensures and navigates the view; the visibility fact goes back to Core
 * (`schoolBrowsing`), which publishes that site's page. What the screen says
 * about the page (address, popups, Back and Forward, a failed load) is Core's
 * `SchoolWebPage`, never read from the views. */
class WebRouter(val browser: SchoolBrowserHost, private val scope: CoroutineScope, context: Context, feedback: (String) -> Unit) {
    /** The site the ウェブ tab opens on at launch, kept on this device (設定 › ウェブ). */
    private val preferences = context.getSharedPreferences("web", Context.MODE_PRIVATE)
    var firstSite: SchoolSite by mutableStateOf(
        tabSites.firstOrNull { wireName(it) == preferences.getString(FIRST_SITE, null) } ?: SchoolSite.SCIENCE_LMS,
    )
        private set
    var tabSite by mutableStateOf(firstSite)
        private set
    /** The page the person sees of each site: the higher `revision` of
     * Core's `school-web-page` and its `schoolWebPage` snapshot. */
    val pages = mutableStateMapOf<SchoolSite, SchoolWebPage>()
    /** Core's one-time note about a site's page (`school-web-notice`). */
    enum class Notice {
        /** A reload was opened again without resending a form. */
        REOPENED,
    }

    /** The note each site shows, until its job hides it again. */
    val notices = mutableStateMapOf<SchoolSite, Notice>()
    private val noticeJobs = mutableMapOf<SchoolSite, Job>()
    var loading by mutableStateOf<SchoolSite?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    /** Bumped when Core opened a page, so containers re-attach its view. */
    var attachRevision by mutableIntStateOf(0)
        private set
    var session: Session? = null
    private val opened = mutableSetOf<SchoolSite>()

    private val downloads = SchoolDownloads(context, feedback)

    /** A file a school page handed over that the app shows itself; the
     * screen on top opens it and clears this. */
    var viewing by mutableStateOf<ViewedFile?>(null)

    class ViewedFile(val path: String, val name: String, val viewer: Viewer)

    init {
        // Plain HTTP and other sites Core sends out; cleartext stays off in the app.
        browser.onOpenExternal = { uri ->
            runCatching {
                context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        }
        browser.onDownload = { url, referer, contentDisposition, mimeType ->
            session?.let { session ->
                scope.launch {
                    downloads.save(
                        session, url, referer, contentDisposition, mimeType,
                        openExternal = { uri -> browser.onOpenExternal?.invoke(uri) },
                        openInApp = { file, name, viewer -> viewing = ViewedFile(file.path, name, viewer) },
                    )
                }
            }
        }
    }

    /** Core's school web events, from the app's event stream. */
    fun handle(name: String, payload: String) {
        when (name) {
            "school-web-page" -> runCatching { decodeSchoolWebPage(payload) }.onSuccess(::adopt)
            "school-web-notice" -> {
                val row = runCatching { JSONObject(payload) }.getOrNull() ?: return
                val site = site(row.optString("site")) ?: return
                val notice = when (row.optString("kind")) {
                    "reopened" -> Notice.REOPENED
                    else -> return
                }
                noticeJobs.remove(site)?.cancel()
                notices[site] = notice
                noticeJobs[site] = scope.launch {
                    delay(6_000)
                    notices.remove(site)
                    noticeJobs.remove(site)
                }
            }
        }
    }

    /** Core's `schoolWebPage` snapshot of `site`. Events are already
     * streaming, so whichever of the two is newer wins. */
    private suspend fun readPage(site: SchoolSite) {
        val session = session ?: return
        val page = runCatching { session.schoolWebPage(site).value() as? OperationResult.SchoolWebPage }.getOrNull()
        page?.let { adopt(it.page) }
    }

    /** Keeps `page` unless a newer one of its site is already here. */
    private fun adopt(page: SchoolWebPage) {
        val held = pages[page.site]
        if (held == null || page.revision > held.revision) pages[page.site] = page
    }

    /** The pages read before the event stream lost events, read again. */
    fun refreshPages() {
        for (site in pages.keys.toList()) scope.launch { readPage(site) }
    }

    /** A page pushed from context (course → LMS, assignment → submission). */
    data class PushedPage(val site: SchoolSite, val target: String?, val title: String, val uploadId: String? = null)

    fun cancelHandIn(id: String) { runCatching { session?.cancelHandIn(id) } }

    /** The ウェブ tab shows `site`, restoring its last page. */
    fun showTab(site: SchoolSite) {
        tabSite = site
        open(site, target = null, restore = true)
    }

    /** 設定 › ウェブ › 最初のサイト; takes effect at the next launch. */
    fun chooseFirstSite(site: SchoolSite) {
        firstSite = site
        preferences.edit().putString(FIRST_SITE, wireName(site)).apply()
    }

    /** Back to the site's own start page (Core's `schoolStartUrl`), as tapping
     * the tab again does. */
    fun goHome(site: SchoolSite) {
        tabSite = site
        open(site, target = runCatching { schoolStartUrl(site) }.getOrNull())
    }

    /** Picks a site in the switcher: Core shows a page of it, the start page
     * of the one marked (`SchoolWebEntry::Pick`). Core's opening makes the
     * site the one on screen; telling it before would change what is marked. */
    fun choose(site: SchoolSite) {
        tabSite = site
        load(site) { it.pickSchool(site) }
    }

    /** The site the switcher marks: the one whose page Core says the ウェブ
     * tab shows, which a link in it may have left [tabSite] for; null on a
     * page of no school site. */
    val markedSite: SchoolSite?
        get() {
            val page = pages[tabSite] ?: return tabSite
            return page.shownSite
        }

    /** The ウェブ tab's title: the marked site, or the page's host outside
     * every school site. */
    val tabTitle: String
        get() = markedSite?.let { name(it) }
            ?: pages[tabSite]?.url?.let { Uri.parse(it).host }
            ?: name(tabSite)

    /** Opens `site` in its resident view. A site already open, or opening,
     * keeps its page unless a target is given. */
    fun open(site: SchoolSite, target: String?, restore: Boolean = false) {
        if (restore && target == null && (loading == site || site in opened && browser.webView(site) != null)) return
        load(site) { it.openSchool(site, target) }
    }

    /** The ウェブ tab shows `site`'s start page as it is, signed in nowhere
     * (`openSchoolUnsigned`): the Connect form's way to the Science Tokyo
     * portal, where the person sets up App OTP by hand. */
    fun openUnsigned(site: SchoolSite) {
        tabSite = site
        load(site) { it.openSchoolUnsigned(site) }
    }

    /** Settings consent starts the shared Core enrollment on the visible portal. */
    fun openOtpSetup(username: String) {
        tabSite = SchoolSite.SCIENCE_PORTAL
        load(tabSite) { it.openSchoolOtpSetup(username) }
    }

    fun otpIntent(otp: SchoolOtpEnrollment, intent: SchoolOtpIntent) {
        val session = session ?: return
        scope.launch {
            runCatching { session.schoolOtpIntent(otp.id, intent).value() }
                .onFailure { error = AppModel.describe(it) }
        }
    }

    /** Runs Core's opening of `site`, then re-attaches its view and reads
     * its page. */
    private fun load(site: SchoolSite, opening: (Session) -> Operation) {
        val session = session ?: return
        loading = site
        error = null
        scope.launch {
            try {
                opening(session).value()
                opened.add(site)
                attachRevision++
                readPage(site)
            } catch (failure: Exception) {
                error = AppModel.describe(failure)
            }
            if (loading == site) loading = null
        }
    }

    /** A web page appeared or disappeared on screen. Core publishes
     * `school-web-page` only for the site on screen, so once it is, the
     * snapshot fills in what changed while it was not. */
    fun setVisible(site: SchoolSite?) {
        val browsing = runCatching { session?.schoolBrowsing(site) }.getOrNull() ?: return
        site ?: return
        scope.launch {
            runCatching { browsing.value() }
            readPage(site)
        }
    }

    fun back(site: SchoolSite) {
        runCatching { session?.backSchool(site) }
    }

    fun forward(site: SchoolSite) {
        runCatching { session?.forwardSchool(site) }
    }

    fun reload(site: SchoolSite) {
        runCatching { session?.reloadSchool(site) }
    }

    /** "Cancel, I'll sign in myself" while Core signs `site`'s view in. */
    fun cancelSignIn(site: SchoolSite) {
        runCatching { session?.cancelSchoolSignIn(site) }
    }

    /** The notice's Reopen: loads the page that failed again with GET, in the
     * page the person sees, as on iOS; a form result is opened by its address,
     * never sent again. The notice stays until Core hears how it went. */
    fun retry(site: SchoolSite) {
        val url = pages[site]?.notice?.url ?: return
        browser.front(site)?.loadUrl(url)
    }

    /** The close bar over a popup; Core hears it closed and closes its own. */
    fun closePopup(site: SchoolSite) {
        browser.closeFront(site)
    }

    companion object {
        private const val FIRST_SITE = "firstSite"

        /** Sites in the ウェブ tab's switcher, in order. */
        val tabSites = listOf(
            SchoolSite.SCIENCE_PORTAL, SchoolSite.SCIENCE_LMS, SchoolSite.KYOMU, SchoolSite.TOKYO_PORTAL, SchoolSite.TOKYO_MAIL,
            SchoolSite.LIBRARY, SchoolSite.TSUBAME,
        )

        fun name(site: SchoolSite): String = when (site) {
            SchoolSite.SCIENCE_PORTAL -> t("webRouter.portal")
            SchoolSite.SCIENCE_LMS -> "LMS"
            SchoolSite.KYOMU -> t("webRouter.kyomuWeb")
            SchoolSite.TOKYO_MAIL -> t("webRouter.mail")
            SchoolSite.LIBRARY -> t("webRouter.library")
            SchoolSite.TOKYO_PORTAL -> t("webRouter.tokyoTechPortal")
            SchoolSite.TSUBAME -> "TSUBAME"
            SchoolSite.SYLLABUS -> t("common.syllabus")
            SchoolSite.STUDY_GUIDE -> t("webRouter.studyGuide")
        }

        fun site(raw: String?): SchoolSite? = SchoolSite.entries.firstOrNull { wireName(it) == raw }

        /** Core's wire name for a site (`SchoolSite` serde names). */
        fun wireName(site: SchoolSite): String = when (site) {
            SchoolSite.SCIENCE_PORTAL -> "science-portal"
            SchoolSite.SCIENCE_LMS -> "science-lms"
            SchoolSite.TOKYO_PORTAL -> "tokyo-portal"
            SchoolSite.TOKYO_MAIL -> "tokyo-mail"
            SchoolSite.KYOMU -> "kyomu"
            SchoolSite.LIBRARY -> "library"
            SchoolSite.TSUBAME -> "tsubame"
            SchoolSite.SYLLABUS -> "syllabus"
            SchoolSite.STUDY_GUIDE -> "study-guide"
        }
    }
}
