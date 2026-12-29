package app.isctcompanion.features.pastexams

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.core.ExamChoices
import app.isctcompanion.core.ExamOccasion
import app.isctcompanion.core.ExamReportReason
import app.isctcompanion.core.ExamRequestDraft
import app.isctcompanion.core.ExamRole
import app.isctcompanion.core.ExamSubjectPage
import app.isctcompanion.design.FormSheet
import app.isctcompanion.design.MenuField
import app.isctcompanion.design.RadioRow
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus

/** The years the service takes, latest first; none when it names no range. */
internal fun years(choices: ExamChoices): List<UInt> {
    val earliest = choices.limits.earliestYear
    val latest = choices.limits.latestYear
    return if (earliest == null || latest == null) emptyList() else (earliest..latest).reversed().toList()
}

/** A field's text cut to the service's length hint, when it gives one
 * (lengths count UTF-16 units, as Kotlin strings do). */
internal fun String.limit(max: UInt?): String = if (max == null) this else take(max.toInt())

@Composable
internal fun ChoiceLabel(label: String) {
    Text(label, style = MaterialTheme.typography.labelLarge, color = Theme.colors.muted)
}

/** Asks for documents of one subject; every field but the subject is optional. */
@Composable
internal fun RequestSheet(
    subject: ExamSubjectPage,
    choices: ExamChoices,
    busy: Boolean,
    error: String?,
    dismiss: () -> Unit,
    submit: (ExamRequestDraft) -> Unit,
) {
    var classId by remember { mutableStateOf<UInt?>(null) }
    var year by remember { mutableStateOf<UInt?>(null) }
    var occasion by remember { mutableStateOf<ExamOccasion?>(null) }
    var role by remember { mutableStateOf<ExamRole?>(null) }
    var description by remember { mutableStateOf("") }
    FormSheet(
        t("examShare.newRequest"), dismiss, busy,
        actions = {
            TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) }
            Button(enabled = !busy, onClick = {
                submit(ExamRequestDraft(subject.subject.code, classId, year, occasion, role, description.trim()))
            }) { Text(t("examShare.sendRequest")) }
        },
    ) {
        Text(subject.subject.name, fontWeight = FontWeight.SemiBold)
        if (subject.rows.size > 1) MenuField(
            t("examShare.class"),
            listOf<Pair<UInt?, String>>(null to t("examShare.allClasses")) + subject.rows.mapNotNull { row ->
                row.classIds.firstOrNull()?.let { id ->
                    id to (row.labels + row.teachers.map { it.name } + row.taughtIn).filter { it.isNotBlank() }.joinToString(" · ")
                }
            },
            classId,
        ) { classId = it }
        MenuField(
            t("examShare.year"),
            listOf<Pair<UInt?, String>>(null to t("examShare.allYears")) + years(choices).map { it to "$it" },
            year,
        ) { year = it }
        MenuField(
            t("examShare.occasion"),
            listOf<Pair<ExamOccasion?, String>>(null to t("examShare.allOccasions")) + choices.requestOccasions.map { it to t("examShare.occasion.${it.wire}") },
            occasion,
        ) { occasion = it }
        MenuField(
            t("examShare.upload.role"),
            listOf<Pair<ExamRole?, String>>(null to t("examShare.wantedRole")) + choices.requestRoles.map { it to t("examShare.role.${it.wire}") },
            role,
        ) { role = it }
        OutlinedTextField(
            description, { description = it.limit(choices.limits.requestDescription) },
            label = { Text(t("examShare.description")) }, minLines = 3, modifier = Modifier.fillMaxWidth(),
        )
        error?.let { Text(it, color = Theme.colors.danger) }
    }
}

@Composable
internal fun ReportDialog(
    reasons: List<ExamReportReason>,
    detailLimit: UInt?,
    busy: Boolean,
    error: String?,
    dismiss: () -> Unit,
    submit: (ExamReportReason, String) -> Unit,
) {
    var reason by remember { mutableStateOf(reasons.firstOrNull()) }
    var detail by remember { mutableStateOf("") }
    AlertDialog(
        // Not while sending: the answer would land on a closed form.
        onDismissRequest = { if (!busy) dismiss() },
        modifier = Modifier.tapClearsFocus(),
        title = { Text(t("examShare.report")) },
        text = {
            // Scrolls: the reasons and a three-line field outgrow a short screen with the keyboard up.
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
                Column(Modifier.selectableGroup()) {
                    reasons.forEach { RadioRow(t("examShare.reason.${it.wire}"), null, it == reason, !busy) { reason = it } }
                }
                OutlinedTextField(
                    detail, { detail = it.limit(detailLimit) },
                    label = { Text(t("examShare.description")) }, minLines = 3, modifier = Modifier.fillMaxWidth(),
                )
                error?.let { Text(it, color = Theme.colors.danger) }
            }
        },
        confirmButton = {
            TextButton(enabled = !busy && reason != null, onClick = { reason?.let { submit(it, detail.trim()) } }) {
                Text(t("examShare.report"), color = Theme.colors.danger)
            }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = dismiss) { Text(t("common.cancel")) } },
    )
}
