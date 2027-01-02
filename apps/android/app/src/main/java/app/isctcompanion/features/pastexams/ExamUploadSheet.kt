package app.isctcompanion.features.pastexams

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.ExamChoices
import app.isctcompanion.core.ExamUploadForm
import app.isctcompanion.core.ExamUploadPhase
import app.isctcompanion.core.ExamUploadStatus
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tapClearsFocus

/** The upload's phase as one muted line, with its progress while it runs. */
@Composable
internal fun ExamUploadProgress(status: ExamUploadStatus?, sending: Boolean) {
    val phase = status?.phase
    val label = when (phase) {
        ExamUploadPhase.PREPARING -> t("examShare.upload.preparing")
        ExamUploadPhase.TRANSFERRING -> t("examShare.upload.transferring")
        ExamUploadPhase.REGISTERING -> t("examShare.upload.registering")
        ExamUploadPhase.CLEANING -> t("examShare.upload.cleaning")
        ExamUploadPhase.PENDING -> t("examShare.upload.pending")
        else -> if (sending) t("examShare.upload.preparing") else return
    }
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Text(label, color = Theme.colors.muted, style = MaterialTheme.typography.bodySmall)
        if (sending) {
            if (phase == ExamUploadPhase.TRANSFERRING && status.total > 0u) {
                val progress = (status.sent.toFloat() / status.total.toFloat()).coerceIn(0f, 1f)
                LinearProgressIndicator(progress = { progress }, modifier = Modifier.fillMaxWidth())
            } else {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/**
 * Shares a past exam. Pages come from ML Kit's document scanner, the photo
 * picker or Files; Core's form decides the subjects, teachers and kinds, and
 * Core checks the site's rules again and turns photos into one PDF.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun UploadSheet(
    form: ExamUploadForm,
    choices: ExamChoices,
    dismiss: () -> Unit,
    /** The upload finished, with the new document's id when the site named it. */
    uploaded: (String?) -> Unit,
) {
    val state = rememberExamUpload(form, choices)
    val busy by rememberUpdatedState(state.busy)
    ModalBottomSheet(
        onDismissRequest = { if (!busy) dismiss() },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { it != SheetValue.Hidden || !busy }),
        containerColor = Theme.colors.bg,
    ) {
        Column(
            Modifier.fillMaxWidth().tapClearsFocus().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = Theme.gutter).padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space6),
        ) {
            Text(
                t(if (state.form.request == null) "examShare.upload.title" else "examShare.upload.answerRequest"),
                style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold,
            )
            UploadFiles(state)
            UploadSubjects(state)
            UploadTeachers(state)
            UploadDetails(state)
            UploadStatus(state)
            UploadActions(state, dismiss, uploaded)
        }
    }
}

/** What keeps the form from going, what failed, and how far it is. */
@Composable
private fun UploadStatus(state: ExamUploadState) {
    // An empty selection is where the sheet starts, not a mistake;
    // the disabled send button says enough.
    if (!state.pending && !state.sending) {
        state.readiness?.reasonKey
            ?.takeUnless { state.files.isEmpty() && it == "error.exam-share-upload-no-files" }
            ?.let { Text(t(it), color = Theme.colors.danger) }
    }
    state.error?.let { Text(it, color = Theme.colors.danger) }
    when {
        state.sending -> ExamUploadProgress(state.progress, true)
        state.picking -> ExamUploadProgress(null, true)
        state.pending -> ExamUploadProgress(state.progress, false)
    }
}

@Composable
private fun UploadActions(state: ExamUploadState, dismiss: () -> Unit, uploaded: (String?) -> Unit) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(Theme.space4, Alignment.End)) {
        if (state.sending && state.progress?.cancellable == true) {
            TextButton(onClick = state::cancelUpload) { Text(t("common.cancel")) }
        } else {
            TextButton(onClick = dismiss, enabled = !state.busy) { Text(t("common.cancel")) }
        }
        if (state.pending && !state.sending) {
            Button(enabled = !state.busy, onClick = { state.recover(uploaded) }) { Text(t("examShare.upload.recover")) }
        } else {
            Button(enabled = state.isReady, onClick = { state.upload(uploaded) }) {
                if (state.sending) CircularProgressIndicator(Modifier.padding(end = Theme.space4).size(16.dp), strokeWidth = 2.dp, color = Theme.colors.accentInk)
                Text(t("examShare.upload.title"))
            }
        }
    }
}
