package app.isctcompanion.design

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import app.isctcompanion.core.CoreRead

/** Why part of a page could not be read, with Retry (slotledger
 * `approach/loading-skeleton`). Nothing while every one of [reads] went well;
 * Retry asks again for each that did not. */
@Composable
fun ReadFailure(vararg reads: CoreRead<*>, modifier: Modifier = Modifier) {
    val failed = reads.filter { it.failure != null }
    val reason = failed.firstNotNullOfOrNull { it.failure } ?: return
    FailureBanner(reason, modifier) { failed.forEach { it.readAgain() } }
}

@Composable
fun FailureBanner(reason: String, modifier: Modifier = Modifier, retry: () -> Unit) {
    NoticeBanner(reason, Theme.colors.dangerSoft, modifier) {
        TextButton(onClick = retry) { Text(t("common.retry")) }
    }
}

/** In a dialog's place while what it opens on could not be read. */
@Composable
fun UnreadDialog(title: String, read: CoreRead<*>, dismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(title) },
        text = { Text(read.failure.orEmpty(), color = Theme.colors.danger) },
        confirmButton = { TextButton(onClick = read::readAgain) { Text(t("common.retry")) } },
        dismissButton = { TextButton(onClick = dismiss) { Text(t("common.cancel")) } },
    )
}
