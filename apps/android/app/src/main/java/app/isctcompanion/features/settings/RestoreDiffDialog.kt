package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import app.isctcompanion.core.RestoreField
import app.isctcompanion.core.RestoreEffect
import app.isctcompanion.core.RestoreSection
import app.isctcompanion.core.RestorePreview
import app.isctcompanion.core.RestoreText
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.parseCourseColor
import app.isctcompanion.design.t

/** What restoring a version changes, as a diff: what comes back, what reads
 * differently and what goes. Core names every item and value. */
@Composable
internal fun RestoreDiffDialog(title: String, preview: RestorePreview, dismiss: () -> Unit, restore: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
                preview.changes.sections.forEach { Items(it) }
                Text(t("restorePreview.everyDevice"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                if (preview.unsaved) {
                    Text(
                        t("settings.backup.restoreIsFinal"),
                        style = MaterialTheme.typography.bodySmall,
                        color = Theme.colors.danger,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = restore,
                colors = ButtonDefaults.buttonColors(containerColor = Theme.colors.danger, contentColor = Theme.colors.surface),
            ) { Text(t("common.restore")) }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(t("common.cancel")) } },
    )
}

@Composable
private fun Items(section: RestoreSection) {
    // The sign before an item, as a diff marks its lines.
    val (sign, tint) = when (section.effect) {
        RestoreEffect.RETURNED -> "+" to Theme.colors.ok
        RestoreEffect.CHANGED -> "~" to Theme.colors.accent
        RestoreEffect.REMOVED -> "−" to Theme.colors.danger
    }
    Text(show(section.title), style = MaterialTheme.typography.titleSmall, color = Theme.colors.muted)
    section.items.forEach { item ->
        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Text(sign, color = tint, fontWeight = FontWeight.SemiBold)
            Column {
                Text(show(item.name), color = Theme.colors.ink)
                Text(
                    buildAnnotatedString {
                        append(show(item.category))
                        item.detail?.let { append(" · "); append(show(it)) }
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = Theme.colors.muted,
                )
                item.fields.forEach { Change(it) }
            }
        }
    }
}

/** `Room  W9-101 → W9-324`. Without values (a style sheet) the part alone. */
@Composable
private fun Change(field: RestoreField) {
    val values = field.before.isNotEmpty() || field.after.isNotEmpty()
    if (field.name == null && !values) return
    val muted = Theme.colors.muted
    val text = buildAnnotatedString {
        field.name?.let { append(show(it)) }
        if (values) {
            if (field.name != null) append("  ")
            withStyle(SpanStyle(color = muted, textDecoration = TextDecoration.LineThrough)) { append(side(field.before)) }
            append(" → ")
            append(side(field.after))
        }
    }
    Text(text, style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink)
}

private fun side(words: List<RestoreText>): AnnotatedString = buildAnnotatedString {
    if (words.isEmpty()) append(t("restorePreview.default"))
    words.forEachIndexed { index, word ->
        if (index > 0) append(" ")
        append(show(word))
    }
}

private fun show(value: RestoreText): AnnotatedString = when (value) {
    is RestoreText.Text -> AnnotatedString(value.text)
    is RestoreText.Label -> AnnotatedString(t(value.key))
    is RestoreText.Date -> AnnotatedString(Format.dayTitle(value.date))
    is RestoreText.Color -> AnnotatedString("●", SpanStyle(color = parseCourseColor(value.color) ?: Color.Unspecified))
}
