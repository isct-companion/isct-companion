package app.isctcompanion.features.web

import app.isctcompanion.SchoolPageRoute
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.t
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.ui.semantics.selected
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.TextButton
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.SharedInbox
import app.isctcompanion.core.SchoolWebEntry
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Theme
import java.util.UUID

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
fun WebPageScreen(page: SchoolPageRoute) {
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
            val failed = SharedInbox.failedUpload?.takeIf { it.id == id }
            if (id != null && failed != null) {
                Column(
                    Modifier.align(Alignment.Center).background(Theme.colors.surface).padding(Theme.space6),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    ProblemNote(failed.text, Modifier)
                    TextButton(onClick = { SharedInbox.retryUpload(id) }) { Text(t("common.retry")) }
                }
            } else {
                web.error?.let { ProblemNote(it, Modifier.align(Alignment.Center)) }
            }
        }
        BottomBar(page.site)
    }
}
