package app.isctcompanion.features.print

import androidx.compose.material3.MaterialTheme
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.Card
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.TabPage
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.CampusPrintActivity
import app.isctcompanion.LocalNavigator
import app.isctcompanion.design.BackButton
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** What the campus printer takes and the two ways in, opened from 今日's
 * print button, as on iOS: share a file to "Print via campus printer"
 * from another app, or pick one here and go straight to the print screen.
 * The picker offers only what the print screen prints, PDFs and pictures. */
@Composable
fun PrintGuideScreen() {
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) {
            // The picker's read grant is this app's, so the print screen,
            // in the same app, reads the file as it opens.
            context.startActivity(Intent(context, CampusPrintActivity::class.java).setData(uri))
        }
    }
    TabPage(t("campusPrint.guide.title"), navigationIcon = { BackButton { navigator.back() } }) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            Text(t("campusPrint.guide.intro"), style = MaterialTheme.typography.bodyLarge, color = Theme.colors.muted)
            Way(Icons.Rounded.Share, t("campusPrint.guide.shareTitle")) {
                Text(t("campusPrint.guide.shareAndroid"), style = MaterialTheme.typography.bodyLarge, color = Theme.colors.ink)
            }
            Way(Icons.Rounded.FolderOpen, t("campusPrint.guide.pickTitle")) {
                Text(t("campusPrint.guide.pickBody"), style = MaterialTheme.typography.bodyLarge, color = Theme.colors.ink)
                ActionButton(
                    t("campusPrint.guide.pickButton"), { pick.launch(arrayOf("application/pdf", "image/*")) },
                    Modifier.fillMaxWidth(), icon = Icons.Rounded.FolderOpen,
                )
            }
            NoticeBanner(t("campusPrint.guide.formats"), Theme.colors.warnSoft)
        }
    }
}

/** One way to print: an icon, its name and how. */
@Composable
private fun Way(icon: ImageVector, title: String, content: @Composable ColumnScope.() -> Unit) {
    Card {
        Column(Modifier.padding(Theme.cardPadding), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                Box(
                    Modifier
                        .size(40.dp)
                        .clip(RoundedCornerShape(Theme.radiusBlock))
                        .background(Theme.colors.accentSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icon, null, tint = Theme.colors.accent, modifier = Modifier.size(22.dp))
                }
                Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
            }
            content()
        }
    }
}
