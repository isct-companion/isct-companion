package app.isctcompanion.features.pastexams

import app.isctcompanion.core.ExamAccount
import app.isctcompanion.core.PastExams
import app.isctcompanion.design.errorText
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.R
import app.isctcompanion.core.ExamAccountStatus
import app.isctcompanion.core.ExamSitePages
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/** Before a usable session: sign in, the terms, or why not. */
@Composable
internal fun AccountGate(calls: ExamCalls, site: ExamSitePages?, connected: suspend () -> Unit = {}) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val links = rememberExamLinks()
    val status = model.exams.account?.status
    // The consent button running: it alone spins, and neither takes a tap.
    var consenting by remember { mutableStateOf<Consent?>(null) }
    fun change(work: suspend PastExams.() -> ExamAccount) = scope.launch {
        if (calls.run(work)?.status == ExamAccountStatus.CONNECTED) connected()
    }
    fun consent(choice: Consent) {
        consenting = choice
        change { if (choice == Consent.Accept) acceptTerms() else declineTerms() }.invokeOnCompletion { consenting = null }
    }
    val idle = consenting == null && !calls.busy
    Column(
        Modifier.fillMaxSize().padding(Theme.space11),
        verticalArrangement = Arrangement.spacedBy(Theme.space6, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(t("examShare.title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
        when (status) {
            ExamAccountStatus.NEEDS_CONSENT -> {
                Text(t("error.exam-share-consent"), color = Theme.colors.muted)
                Button(enabled = idle, onClick = { consent(Consent.Accept) }) {
                    ConsentLabel(consenting == Consent.Accept, t("examShare.accept"))
                }
                TextButton(enabled = idle, onClick = { consent(Consent.Decline) }) {
                    ConsentLabel(consenting == Consent.Decline, t("examShare.decline"))
                }
                if (site != null) Row {
                    TextButton(onClick = { links.open(site.terms) }) { Text(t("examShare.terms")) }
                    TextButton(onClick = { links.open(site.privacy) }) { Text(t("examShare.privacy")) }
                }
            }
            ExamAccountStatus.UNSUPPORTED -> Text(t("error.exam-share-unsupported"), color = Theme.colors.muted)
            else -> {
                Text(t(if (model.exams.connecting) "common.signingIn" else "examShare.connectHint"), color = Theme.colors.muted)
                Button(enabled = !calls.busy, onClick = { change { connect() } }) {
                    Text(t("examShare.connect"))
                }
                // A sign-in waits on the browser; this gives up on it.
                if (model.exams.connecting) TextButton(onClick = {
                    scope.launch {
                        try {
                            model.exams.cancelConnect()
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            calls.error = errorText(failure)
                        }
                    }
                }) { Text(t("common.cancel")) }
            }
        }
        ExamCredit()
    }
}

private enum class Consent { Accept, Decline }

@Composable
private fun ConsentLabel(running: Boolean, label: String) {
    if (running) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp) else Text(label)
}

/** English only by design: it names the service and its operator. */
@Composable
internal fun ExamCredit() {
    Image(
        painterResource(R.drawable.past_exams_credit),
        "Supported by ScienceTokyoExam · teduryu",
        Modifier.fillMaxWidth().padding(top = Theme.space6).height(11.dp),
        alignment = Alignment.CenterEnd,
        contentScale = ContentScale.Fit,
        colorFilter = ColorFilter.tint(Theme.colors.muted),
    )
}
