package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.Preference
import app.isctcompanion.core.SchoolSite
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** The school sites the app restyles, each off until the person turns it on.
 * One row a site, whose page holds the rest; the desktop edits the source. */
@Composable
internal fun SiteStylesPage(open: (SchoolSite) -> Unit) {
    val model = LocalModel.current
    val styles = model.preferences?.siteStyles.orEmpty()
    val scope = rememberCoroutineScope()
    Page {
        Card {
            SwitchRow(t("settings.siteStyles.all"), styles.isNotEmpty() && styles.all { it.on }) { on ->
                scope.launch { model.setPreference(Preference.AllSiteStylesOn(on)) }
            }
        }
        Card(Modifier.padding(top = Theme.space8)) {
            styles.forEachIndexed { index, style ->
                if (index > 0) RowDivider(inset = Theme.rowX)
                NavRow(WebRouter.name(style.site), t(if (style.on) "settings.extensions.on" else "settings.main.off")) {
                    open(style.site)
                }
            }
        }
        Footer(t("settings.siteStyles.help"))
    }
}

/** One site: its switch, and Reset, which drops what the person saved for it
 * on the desktop and brings the app's look back. */
@Composable
internal fun SiteStylePage(site: SchoolSite) {
    val model = LocalModel.current
    val style = model.preferences?.siteStyles?.firstOrNull { it.site == site } ?: return
    val scope = rememberCoroutineScope()
    Page {
        Card {
            SwitchRow(t("settings.siteStyles.title"), style.on) { on ->
                scope.launch { model.setPreference(Preference.SiteStylesOn(site, on)) }
            }
        }
        Card(Modifier.padding(top = Theme.space8)) {
            TextButton(
                enabled = style.edited,
                onClick = {
                    model.notices.confirm(
                        t("settings.siteStyles.resetAsk", "name" to WebRouter.name(site)),
                        t("settings.siteStyles.reset"),
                        destructive = true,
                    ) { scope.launch { model.setPreference(Preference.SiteStyles(site, "", "")) } }
                },
            ) { Text(t("settings.siteStyles.reset")) }
        }
        Footer(t("settings.siteStyles.own"))
    }
}
