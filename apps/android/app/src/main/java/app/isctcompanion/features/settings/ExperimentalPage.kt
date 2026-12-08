package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.LocalModel
import app.isctcompanion.core.Preference
import app.isctcompanion.core.SiteStyle
import app.isctcompanion.core.StyledSite
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** 設定's experimental features (slotledger `hwaekz`), each off until the
 * person turns it on: for now the person's CSS and script for the school
 * sites, which Core applies when a site of that kind opens. */
@Composable
internal fun ExperimentalPage() {
    val styles = LocalModel.current.preferences?.siteStyles.orEmpty()
    Page {
        Footer(t("settings.experimental.description"))
        SectionLabel(t("settings.extensions.siteStylesScripts"))
        Footer(t("settings.extensions.yourOwnCSSAndJavaScript"))
        for (style in styles) SiteStyleCard(style)
    }
}

private fun siteName(site: StyledSite): String = when (site) {
    StyledSite.PORTAL -> t("app.schoolPortals")
    StyledSite.LMS -> t("web.site.scienceLms")
    StyledSite.SYLLABUS -> t("common.syllabus")
}

/** One kind of page: its switch applies at once; the text is saved with Save. */
@Composable
private fun SiteStyleCard(style: SiteStyle) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var css by remember(style.css) { mutableStateOf(style.css) }
    var js by remember(style.js) { mutableStateOf(style.js) }
    val code = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace)
    Card {
        Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(siteName(style.site), fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                Switch(
                    checked = style.on,
                    onCheckedChange = { on -> scope.launch { model.setPreference(Preference.SiteStylesOn(style.site, on)) } },
                )
            }
            OutlinedTextField(css, { css = it }, label = { Text("CSS") }, textStyle = code, minLines = 3, modifier = Modifier.fillMaxWidth())
            OutlinedTextField(js, { js = it }, label = { Text("JavaScript") }, textStyle = code, minLines = 3, modifier = Modifier.fillMaxWidth())
            TextButton(
                enabled = css != style.css || js != style.js,
                onClick = { scope.launch { model.setPreference(Preference.SiteStyles(style.site, css, js)) } },
                modifier = Modifier.align(Alignment.End),
            ) { Text(t("common.save")) }
        }
    }
}
