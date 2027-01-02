package app.isctcompanion.features.web

import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.t
import android.content.ActivityNotFoundException
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.HorizontalDivider
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.compose.foundation.background
import androidx.compose.material.icons.rounded.Person
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.TextButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import app.isctcompanion.LocalModel
import app.isctcompanion.core.LoadFailure
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SchoolWebFailure
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Theme

/** Holds the front page only while this screen owns its site. */
@Composable
private fun SiteWebView(
    site: SchoolSite,
    host: SchoolBrowserHost,
    surface: String,
    modifier: Modifier = Modifier,
) {
    val web = LocalModel.current.web
    AndroidView(
        factory = { context ->
            val container = FrameLayout(context)
            SwipeRefreshLayout(context).apply {
                addView(container)
                // The layout's own spinner is a child too, so keep the container.
                tag = container
                // The container never scrolls; the page inside it does.
                setOnChildScrollUpCallback { _, _ -> (container.getChildAt(0) as? WebView)?.canScrollVertically(-1) == true }
            }
        },
        update = { pull ->
            val container = pull.tag as FrameLayout
            pull.setOnRefreshListener {
                web.reload(site)
                // The page shows its own progress; the spinner only answers the pull.
                pull.postDelayed({ pull.isRefreshing = false }, 600)
            }
            val webView = host.front(site).takeIf { host.presented?.id == surface && host.presented?.site == site }
            val shown = (0 until container.childCount).map { container.getChildAt(it) }
            for (child in shown) if (child !== webView && child is WebView) container.removeView(child)
            if (webView != null && webView.parent !== container) {
                (webView.parent as? ViewGroup)?.removeView(webView)
                container.addView(webView, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            }
        },
        onRelease = { pull ->
            val container = pull.tag as FrameLayout
            (0 until container.childCount).map { container.getChildAt(it) }.filterIsInstance<WebView>().forEach(container::removeView)
        },
        modifier = modifier,
    )
}

/** The page area both web screens share: the account being signed in by hand
 * with its Cancel, a close bar while a popup is in front, Core's notice about
 * the page, the page itself, and the dialogs it asks for. A page that did not
 * load is covered by the notice, so WebView's own error page never shows. */
@Composable
internal fun SchoolPage(site: SchoolSite, surface: String, modifier: Modifier = Modifier) {
    val web = LocalModel.current.web
    val context = LocalContext.current
    val page = web.pages[site]
    Column(modifier) {
        page?.account?.takeIf { page.byHand && page.access == null }?.let { account ->
            Row(
                Modifier.fillMaxWidth().background(Theme.colors.surface).padding(start = Theme.space8),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                Icon(Icons.Rounded.Person, null, tint = Theme.colors.muted)
                Text(
                    t("web.signIn.byHand", "account" to accountName(account)),
                    style = MaterialTheme.typography.labelLarge,
                    color = Theme.colors.muted,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = { web.closePopup(site) }) { Text(t("common.cancel")) }
            }
            HorizontalDivider()
        }
        if ((page?.popups ?: 0uL) > 0uL) {
            Row(
                Modifier.fillMaxWidth().background(Theme.colors.surface).padding(start = Theme.space8),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(t("web.popupWindow"), style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                IconButton(onClick = { web.closePopup(site) }) { Icon(Icons.Rounded.Close, t("web.closeWindow")) }
            }
            HorizontalDivider()
        }
        page?.otp?.let { OtpEnrollmentNotice(it) }
        when (web.notices[site]) {
            WebRouter.Notice.REOPENED -> NoticeBanner(t("web.reopenedThisPageWithoutSending"), Theme.colors.accentSoft)
            null -> Unit
        }
        val failure = page?.notice
        if (failure?.reason == LoadFailure.CLEARTEXT) {
            NoticeBanner(t(failureText(failure.reason)), Theme.colors.warnSoft) {
                failure.url?.let { url -> TextButton(onClick = { openInBrowser(context, url) }) { Text(t("common.openInBrowser")) } }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            SiteWebView(site, web.browser, surface, Modifier.fillMaxSize())
            if (failure != null && failure.reason != LoadFailure.CLEARTEXT) FailedPage(site, failure)
            SignInCover(site)
        }
    }
    SignInDialog(web.browser)
    PageFiles(web.browser)
}

/** The system picker a page's file input asked for. Closing it chooses
 * nothing; a phone with no picker answers the same. */
@Composable
private fun PageFiles(host: SchoolBrowserHost) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        host.files?.answer(SchoolBrowserHost.chosen(result.resultCode, result.data))
    }
    val request = host.files ?: return
    LaunchedEffect(request) {
        if (request.launched) return@LaunchedEffect
        request.launched = true
        try {
            picker.launch(request.intent)
        } catch (_: ActivityNotFoundException) {
            request.answer(null)
        }
    }
}

/** Core's notice in place of a page that did not load: reopen it (a form
 * result is opened again with GET), go back, or try the browser. */
@Composable
private fun FailedPage(site: SchoolSite, failure: SchoolWebFailure) {
    val web = LocalModel.current.web
    val context = LocalContext.current
    Column(
        Modifier.fillMaxSize().background(Theme.colors.bg).padding(Theme.space10),
        verticalArrangement = Arrangement.spacedBy(Theme.space6, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(t(failureText(failure.reason)), style = MaterialTheme.typography.bodyLarge)
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            TextButton(onClick = { web.retry(site) }) { Text(t("web.reopenThisPage")) }
            if (web.pages[site]?.back == true) TextButton(onClick = { web.back(site) }) { Text(t("common.back")) }
            failure.url?.let { url -> TextButton(onClick = { openInBrowser(context, url) }) { Text(t("common.openInBrowser")) } }
        }
    }
}

/** What the notice says when a page did not load, as the desktop's. */
private fun failureText(reason: LoadFailure): String = when (reason) {
    LoadFailure.OFFLINE -> "web.thisPageCouldNotBe"
    LoadFailure.HOST_NOT_FOUND -> "web.thisPageCouldNotBeOpened"
    LoadFailure.UNREACHABLE -> "web.thisPageCouldNotBeOpenedIts"
    LoadFailure.INSECURE -> "web.thisPageCouldNotBeOpenedThe"
    LoadFailure.CLEARTEXT -> "web.thisPageUsesAnUnencrypted"
    else -> "web.thisPageCouldNotBeOpened2"
}

@Composable
internal fun ProblemNote(text: String, modifier: Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.bodyMedium,
        modifier = modifier
            .padding(Theme.space8)
            .clip(RoundedCornerShape(Theme.radiusSurface))
            .background(Theme.colors.dangerSoft)
            .padding(Theme.space6),
    )
}
