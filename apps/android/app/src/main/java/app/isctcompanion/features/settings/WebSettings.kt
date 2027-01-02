package app.isctcompanion.features.settings

import app.isctcompanion.design.Choices
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.FormatSize
import app.isctcompanion.design.t
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SchoolBrowserHost
import app.isctcompanion.core.WebRouter
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme

/** The ウェブ tab: how large its pages read, the site it opens on and how the
 * school's pages are restyled. */
@Composable
internal fun WebSettingsPage(openStyles: () -> Unit) {
    val web = LocalModel.current.web
    Page {
        Card {
            Column(Modifier.padding(horizontal = Theme.rowX, vertical = Theme.space6), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                IconHeading(t("web.pageZoom"), Icons.Rounded.FormatSize)
                Choices(SchoolBrowserHost.textScales.map { "$it" to "$it%" }, "${web.browser.textScale}") {
                    web.browser.chooseTextScale(it.toInt())
                }
            }
            RowDivider(inset = ICON_ROW_INSET)
            PickerRow(
                t("settings.main.firstSite"), web.firstSite, WebRouter.tabSites.map { it to WebRouter.name(it) },
                Icons.Rounded.Language,
            ) { web.chooseFirstSite(it) }
            RowDivider(inset = ICON_ROW_INSET)
            NavRow(t("settings.siteStyles.title"), icon = Icons.Rounded.AutoFixHigh, onClick = openStyles)
        }
    }
}
