package app.isctcompanion.features.web

import app.isctcompanion.design.t
import android.content.Intent
import android.content.Context
import androidx.compose.material3.BottomAppBar
import androidx.compose.material3.HorizontalDivider
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material3.LocalContentColor
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.material.icons.rounded.FormatSize
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.design.Theme

/** The site's styles, the app's look and the person's own, on
 * or off, as on iOS: shown only when Core's page has a switch, that is when
 * there are some. Tinted while on; Core reloads the page when it turns. */
@Composable
internal fun StylesButton(site: SchoolSite) {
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
internal fun PageMenu(site: SchoolSite) {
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

internal fun share(context: Context, url: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
    context.startActivity(Intent.createChooser(send, null))
}

internal fun openInBrowser(context: Context, url: String) {
    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
}

/** Core's Back and Forward, enabled as its page says. */
@Composable
internal fun HistoryButtons(site: SchoolSite) {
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
internal fun HistoryBack(site: SchoolSite, onExhausted: (() -> Unit)?) {
    val web = LocalModel.current.web
    val back = web.pages[site]?.back == true
    BackHandler(enabled = back || onExhausted != null) {
        if (back) web.back(site) else onExhausted?.invoke()
    }
}

/** A pushed page's history, share and browser buttons, as in Safari's bottom
 * bar. */
@Composable
internal fun BottomBar(site: SchoolSite) {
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
