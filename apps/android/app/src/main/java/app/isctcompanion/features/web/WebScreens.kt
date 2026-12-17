package app.isctcompanion.features.web

import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.rememberSecretReveal
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.t
import app.isctcompanion.design.Format
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.Context
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material.icons.rounded.ArrowDropDown
import android.net.Uri
import android.view.ViewGroup
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.statusBarsPadding
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.SchoolAuthProfile
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material3.LocalContentColor
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.material.icons.rounded.FormatSize
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.TextButton
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.viewinterop.AndroidView
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.LoadFailure
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.SharedInbox
import app.isctcompanion.core.SchoolWebEntry
import app.isctcompanion.core.SchoolWebAccess
import app.isctcompanion.core.SchoolWebAction
import app.isctcompanion.core.SchoolWebFailure
import app.isctcompanion.core.SchoolWebProblem
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Theme
import app.isctcompanion.design.tapClearsFocus
import java.util.UUID
import app.isctcompanion.core.schoolSiteName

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

/** The site's styles, the app's look and the person's own, on
 * or off, as on iOS: shown only when Core's page has a switch, that is when
 * there are some. Tinted while on; Core reloads the page when it turns. */
@Composable
private fun StylesButton(site: SchoolSite) {
    val web = LocalModel.current.web
    val on = web.pages[site]?.styles ?: return
    val label = t(if (on) "web.turnOffSiteStyles" else "web.turnOnSiteStyles")
    IconButton(
        onClick = { web.setStyles(site, !on) },
        modifier = Modifier.semantics { selected = on },
    ) {
        Icon(
            Icons.Rounded.AutoFixHigh,
            label,
            tint = if (on) Theme.colors.accent else LocalContentColor.current,
        )
    }
}

/** The page menu both web screens share, as on iOS: reload, share, open in
 * the browser and the text size. Back and forward sit in the bars. */
@Composable
private fun PageMenu(site: SchoolSite) {
    val web = LocalModel.current.web
    val context = LocalContext.current
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(Icons.Rounded.MoreVert, t("web.more")) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            val item = @Composable { label: String, icon: ImageVector, action: () -> Unit ->
                DropdownMenuItem(text = { Text(label) }, leadingIcon = { Icon(icon, null) }, onClick = {
                    open = false
                    action()
                })
            }
            item(t("common.reload"), Icons.Rounded.Refresh) { web.reload(site) }
            web.pages[site]?.url?.let { url ->
                item(t("common.share"), Icons.Rounded.Share) { share(context, url) }
                item(t("common.openInBrowser"), Icons.AutoMirrored.Rounded.OpenInNew) { openInBrowser(context, url) }
                item(t("web.print"), Icons.Rounded.Print) { web.browser.print(site, context) }
            }
            HorizontalDivider()
            for (percent in SchoolBrowserHost.textScales) {
                DropdownMenuItem(
                    text = { Text(t("web.pageZoomPercent", "percent" to percent)) },
                    leadingIcon = { Icon(Icons.Rounded.FormatSize, null) },
                    trailingIcon = { if (percent == web.browser.textScale) Icon(Icons.Rounded.Check, null) },
                    onClick = {
                        open = false
                        web.browser.chooseTextScale(percent)
                    },
                )
            }
        }
    }
}

private fun share(context: Context, url: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
    context.startActivity(Intent.createChooser(send, null))
}

private fun openInBrowser(context: Context, url: String) {
    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
}

/** Core's Back and Forward, enabled as its page says. */
@Composable
private fun HistoryButtons(site: SchoolSite) {
    val web = LocalModel.current.web
    val page = web.pages[site]
    IconButton(onClick = { web.back(site) }, enabled = page?.back == true) {
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowLeft, t("common.previousPage"))
    }
    IconButton(onClick = { web.forward(site) }, enabled = page?.forward == true) {
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, t("common.nextPage"))
    }
}

/** System back is Core's Back while it does something, as in a browser: a
 * step back through the page's history, or closing a popup at the start of
 * its own. Then the screen's own back. */
@Composable
private fun HistoryBack(site: SchoolSite, onExhausted: (() -> Unit)?) {
    val web = LocalModel.current.web
    val back = web.pages[site]?.back == true
    BackHandler(enabled = back || onExhausted != null) {
        if (back) web.back(site) else onExhausted?.invoke()
    }
}

/** The page area both web screens share: the account being signed in by hand
 * with its Cancel, a close bar while a popup is in front, Core's notice about
 * the page, the page itself, and the dialogs it asks for. A page that did not
 * load is covered by the notice, so WebView's own error page never shows. */
@Composable
private fun SchoolPage(site: SchoolSite, surface: String, modifier: Modifier = Modifier) {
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

/** Who acts on a stopped or running sign-in, as every shell's panel shows
 * it: the app (accent), nobody until a time (warn), or the person (danger). */
private class CoverLook(
    val tone: Color,
    val soft: Color,
    val icon: ImageVector,
    val title: String,
    val busy: Boolean = false,
    val time: String? = null,
)

@Composable
private fun coverLook(access: SchoolWebAccess): CoverLook {
    val colors = Theme.colors
    return when (access) {
        is SchoolWebAccess.SigningIn ->
            CoverLook(colors.accent, colors.accentSoft, Icons.Rounded.Person, t("web.signIn.signingIn"), busy = true)
        is SchoolWebAccess.Problem -> {
            val waits = access.problem == SchoolWebProblem.UNREACHABLE
            val icon = when (access.problem) {
                SchoolWebProblem.UNREACHABLE -> Icons.Rounded.Schedule
                SchoolWebProblem.REJECTED -> Icons.Rounded.Key
                SchoolWebProblem.STORAGE -> Icons.Rounded.ErrorOutline
                SchoolWebProblem.STILL_SIGN_IN -> Icons.Rounded.Person
            }
            CoverLook(
                if (waits) colors.warn else colors.danger,
                if (waits) colors.warnSoft else colors.dangerSoft,
                icon,
                t(access.title),
                time = access.time?.let { Format.waits("schoolSession.retryWhen", it) },
            )
        }
    }
}

@Composable
private fun accountName(account: SchoolAuthProfile): String =
    t(if (account == SchoolAuthProfile.SCIENCE) "settings.registry.scienceTokyoAccount" else "settings.registry.tokyoTechAccount")

/** What Core puts over a site's view (slotledger hhdakh): the sign-in panel in
  * the page's place, or the saved account's card at the bottom edge, above the
  * keyboard. */
@Composable
private fun SignInCover(site: SchoolSite) {
    val web = LocalModel.current.web
    val navigator = LocalNavigator.current
    val page = web.pages[site] ?: return
    val access = page.access
    val account = page.account
    if (access != null) {
        val look = coverLook(access)
        Box(Modifier.fillMaxSize().background(Theme.colors.surface2).padding(Theme.gutter), Alignment.Center) {
            Column(
                Modifier.widthIn(max = 340.dp)
                    .clip(RoundedCornerShape(Theme.radiusPanel))
                    .background(Theme.colors.surface)
                    .border(1.dp, Theme.colors.line, RoundedCornerShape(Theme.radiusPanel))
                    .padding(Theme.space8),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                Box(Modifier.size(44.dp).clip(CircleShape).background(look.soft), Alignment.Center) {
                    if (look.busy) {
                        CircularProgressIndicator(Modifier.size(20.dp), color = look.tone, strokeWidth = 2.dp)
                    } else {
                        Icon(look.icon, null, tint = look.tone)
                    }
                }
                Text(look.title, style = MaterialTheme.typography.titleSmall, color = Theme.colors.ink, textAlign = TextAlign.Center)
                look.time?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.labelMedium,
                        color = look.tone,
                        modifier = Modifier.clip(RoundedCornerShape(Theme.radiusChip)).background(look.soft)
                            .padding(horizontal = Theme.space5, vertical = Theme.space1),
                    )
                }
                if (access is SchoolWebAccess.Problem) {
                    if (access.action == SchoolWebAction.UPDATE_PASSWORD && account != null) {
                        Button(onClick = { navigator.openSettings(account) }) { Text(t("web.signIn.updatePassword")) }
                    } else if (access.action == SchoolWebAction.RETRY) {
                        FilledTonalButton(onClick = { web.reload(site) }) { Text(t("common.retry")) }
                    }
                }
                TextButton(onClick = { web.cancelSignIn(site) }) { Text(t("web.signIn.manual")) }
            }
        }
    } else if (page.signIn && account != null) {
        // The page the card was closed on: it stays a small button there.
        var closedOn by remember(site) { mutableStateOf<String?>(null) }
        Box(Modifier.fillMaxSize().imePadding().padding(Theme.gutter), Alignment.BottomEnd) {
            if (closedOn != null && closedOn == page.url) {
                IconButton(
                    onClick = { closedOn = null },
                    modifier = Modifier.clip(CircleShape).background(Theme.colors.accentSoft),
                ) { Icon(Icons.Rounded.Person, t("web.signIn.oneTap"), tint = Theme.colors.accent) }
            } else {
                Row(
                    Modifier.fillMaxWidth()
                        .shadow(6.dp, RoundedCornerShape(Theme.radiusPanel))
                        .clip(RoundedCornerShape(Theme.radiusPanel))
                        .background(Theme.colors.surface)
                        .clickable { web.reload(site) }
                        .padding(start = Theme.space6),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Theme.space4),
                ) {
                    Icon(Icons.Rounded.Person, null, tint = Theme.colors.accent)
                    Column(Modifier.weight(1f).padding(vertical = Theme.space4)) {
                        Text(t("web.signIn.oneTap"), style = MaterialTheme.typography.titleSmall, color = Theme.colors.ink)
                        Text(
                            accountName(account),
                            style = MaterialTheme.typography.bodySmall,
                            color = Theme.colors.muted,
                        )
                    }
                    IconButton(onClick = { closedOn = page.url }) {
                        Icon(Icons.Rounded.Close, t("common.close"), tint = Theme.colors.muted)
                    }
                }
            }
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

/** The user name and password a server of the page on screen asks for, as
 * a browser asks (HTTP Basic, Digest, NTLM). */
@Composable
private fun SignInDialog(host: SchoolBrowserHost) {
    val request = host.signIn ?: return
    key(request) {
        var user by remember { mutableStateOf("") }
        var password by remember { mutableStateOf("") }
        val reveal = rememberSecretReveal()
        DisposableEffect(Unit) { onDispose { request.answer(null, null) } }
        AlertDialog(
            onDismissRequest = { request.answer(null, null) },
            modifier = Modifier.tapClearsFocus(),
            title = { Text(t("schoolWeb.signIn.title", "site" to (schoolSiteName("https://${request.host}/")?.let { t(it) } ?: request.host))) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(Theme.space6)) {
                    if (request.retry) Text(t("schoolWeb.signIn.retry"), color = Theme.colors.danger)
                    OutlinedTextField(
                        user, { user = it },
                        singleLine = true,
                        label = { Text(t("schoolWeb.signIn.user")) },
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        password, { password = it },
                        singleLine = true,
                        label = { Text(t("schoolWeb.signIn.password")) },
                        visualTransformation = reveal.transformation,
                        trailingIcon = { reveal.Toggle() },
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = { request.answer(user, password) }) { Text(t("schoolWeb.signIn.button")) }
            },
            dismissButton = {
                TextButton(onClick = { request.answer(null, null) }) { Text(t("common.cancel")) }
            },
        )
    }
}

/** ウェブ tab, as on iOS: the page fills the screen under one bar. The title
 * names the selected site and opens the site list; back and forward lead,
 * the page menu trails. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WebTabScreen() {
    val web = LocalModel.current.web
    // This instance's surface: a new tab screen may start before the old one
    // is disposed.
    val surface = remember { "web-tab-${UUID.randomUUID()}" }
    DisposableEffect(Unit) {
        web.tabSurface = surface
        web.showTab(web.tabSite)
        onDispose { web.leave(surface) }
    }
    HistoryBack(web.tabSite, onExhausted = null)
    Column(Modifier.fillMaxSize().background(Theme.colors.bg).statusBarsPadding()) {
        CenterAlignedTopAppBar(
            navigationIcon = { Row { HistoryButtons(web.tabSite) } },
            title = { SiteTitle() },
            actions = {
                StylesButton(web.tabSite)
                PageMenu(web.tabSite)
            },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = Theme.colors.bg),
            windowInsets = WindowInsets(0, 0, 0, 0),
        )
        Box(Modifier.fillMaxSize()) {
            SchoolPage(web.tabSite, surface, Modifier.fillMaxSize())
            if (web.browser.webView(web.tabSite) == null && web.error == null) {
                CircularProgressIndicator(Modifier.align(Alignment.Center))
            }
            web.error?.let { ProblemNote(it, Modifier.align(Alignment.TopCenter)) }
        }
    }
}

/** The shown site's name with a drop-down mark; the list checks the shown site. */
@Composable
private fun SiteTitle() {
    val web = LocalModel.current.web
    var open by remember { mutableStateOf(false) }
    Box {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.clip(RoundedCornerShape(Theme.radiusChip)).clickable { open = true }
                .padding(horizontal = Theme.space4, vertical = Theme.space2),
        ) {
            Text(WebRouter.name(web.tabSite), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
            Icon(Icons.Rounded.ArrowDropDown, t("common.switchSites"))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            for (site in WebRouter.tabSites) {
                DropdownMenuItem(
                    text = { Text(WebRouter.name(site)) },
                    trailingIcon = { if (site == web.tabSite) Icon(Icons.Rounded.Check, null) },
                    onClick = {
                        open = false
                        web.choose(site)
                    },
                )
            }
        }
    }
}

/** A school page pushed from a course or assignment, as on iOS: back to the
 * opener and the page title on top; back, forward, share and the browser in
 * the bottom bar. System back walks the page history first. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WebPageScreen(page: WebRouter.PushedPage) {
    val web = LocalModel.current.web
    val navigator = LocalNavigator.current
    // This screen's own surface for as long as its back-stack entry lives.
    val surface = rememberSaveable { "web-page-${UUID.randomUUID()}" }
    DisposableEffect(page) {
        web.open(page.site, surface, page.target?.let { SchoolWebEntry.Return(it) } ?: SchoolWebEntry.Resume)
        onDispose {
            page.uploadId?.let { id ->
                web.cancelHandIn(id)
                SharedInbox.closeUpload(id)
            }
            web.leave(surface)
        }
    }
    LaunchedEffect(page.uploadId) {
        page.uploadId?.let { SharedInbox.waitForUpload(it, web) }
    }
    HistoryBack(page.site) { navigator.back() }
    Column(Modifier.fillMaxSize().background(Theme.colors.surface).statusBarsPadding()) {
        TopAppBar(
            navigationIcon = {
                BackButton { navigator.back() }
            },
            title = { Text(page.title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            actions = {
                StylesButton(page.site)
                PageMenu(page.site)
            },
            colors = TopAppBarDefaults.topAppBarColors(containerColor = Theme.colors.surface),
            windowInsets = WindowInsets(0, 0, 0, 0),
        )
        Box(Modifier.weight(1f).fillMaxWidth()) {
            SchoolPage(page.site, surface, Modifier.fillMaxSize())
            val id = page.uploadId
            if (id != null && SharedInbox.failedUpload == id) {
                Column(
                    Modifier.align(Alignment.Center).background(Theme.colors.surface).padding(Theme.space6),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    ProblemNote(t("failure.theDraftUploadFailed"), Modifier)
                    TextButton(onClick = { SharedInbox.retryUpload(id) }) { Text(t("common.retry")) }
                }
            } else {
                web.error?.let { ProblemNote(it, Modifier.align(Alignment.Center)) }
            }
        }
        BottomBar(page.site)
    }
}

/** A pushed page's history, share and browser buttons, as in Safari's bottom
 * bar. */
@Composable
private fun BottomBar(site: SchoolSite) {
    val web = LocalModel.current.web
    val context = LocalContext.current
    BottomAppBar(containerColor = Theme.colors.surface) {
        val url = web.pages[site]?.url
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
            HistoryButtons(site)
            IconButton(onClick = { url?.let { share(context, it) } }, enabled = url != null) {
                Icon(Icons.Rounded.Share, t("common.share"))
            }
            IconButton(onClick = { url?.let { openInBrowser(context, it) } }, enabled = url != null) {
                Icon(Icons.AutoMirrored.Rounded.OpenInNew, t("common.openInBrowser"))
            }
        }
    }
}

@Composable
private fun ProblemNote(text: String, modifier: Modifier) {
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
