package app.isctcompanion.features.settings

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.QrCode
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.RateReview
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.ExamAccountStatus
import app.isctcompanion.core.ExamAction
import app.isctcompanion.core.ExamAnswer
import app.isctcompanion.core.IdentityAction
import app.isctcompanion.core.IdentityAnswer
import app.isctcompanion.core.IdentityStatus
import app.isctcompanion.core.SavedSecret
import app.isctcompanion.core.identity
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.SavedSecretAccess
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberSavedSecret
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Settings → Anonymous identity: Core says where this device stands, and
 * each button forwards one `IdentityAction`. */
@Composable
internal fun IdentityPage() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<IdentityStatus?>(null) }
    var deletedFrom by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    // The running action; cancelling it ends a sign-in in Core too.
    var running by remember { mutableStateOf<Job?>(null) }
    var signingIn by remember { mutableStateOf(false) }
    // Kept out of saved state: the words are the identity itself.
    var phrase by remember { mutableStateOf("") }
    var keepReviews by remember { mutableStateOf(false) }

    /** Once after an enrol: Past exams signs in with the same Google account. */
    suspend fun offerPastExams() {
        val account = try {
            (model.examShare(ExamAction.Account) as? ExamAnswer.Account)?.v1
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            null
        }
        if (account?.status != ExamAccountStatus.DISCONNECTED) return
        model.notices.confirm(t("identity.pastExamsOffer"), t("examShare.connect")) {
            scope.launch { model.notices.attempt { model.examShare(ExamAction.Connect) } }
        }
    }

    fun perform(action: IdentityAction) {
        if (running != null) return
        error = null
        signingIn = action is IdentityAction.Enrol || action is IdentityAction.Replace
        running = scope.launch {
            try {
                when (val answer = model.identity(action)) {
                    is IdentityAnswer.Status -> {
                        status = answer.status
                        if (action is IdentityAction.Restore) phrase = ""
                        if (action is IdentityAction.Enrol && answer.status is IdentityStatus.Ready) offerPastExams()
                    }
                    is IdentityAnswer.Deleted -> {
                        // Empty when the account had no record to go.
                        deletedFrom = answer.from.ifEmpty { null }
                        status = (model.identity(IdentityAction.Status) as? IdentityAnswer.Status)?.status
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure.sdkCode != ErrorCode.CANCELLED) error = AppModel.describe(failure)
            } finally {
                signingIn = false
                running = null
            }
        }
    }

    LaunchedEffect(Unit) { perform(IdentityAction.Status) }
    val idle = running == null

    Page {
        deletedFrom?.let { Footer(t("identity.deleted", "from" to it), Theme.colors.ok) }
        error?.let { Footer(it, Theme.colors.danger) }
        when (val current = status) {
            null -> Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() }
            IdentityStatus.Unavailable -> Footer(t("identity.unavailable"))
            is IdentityStatus.None -> {
                Footer(t("identity.intro"))
                SignIn(signingIn, idle, cancel = { running?.cancel() }) { perform(IdentityAction.Enrol) }
                Footer(t("identity.enrolNote"))
                if (current.synced) {
                    Card(Modifier.padding(top = Theme.space4)) {
                        ActionRow(t("identity.useSynced"), enabled = idle) { perform(IdentityAction.UseSynced) }
                    }
                    Footer(t("identity.syncedNote"))
                }
                SectionLabel(t("identity.restore"))
                Card {
                    Column(Modifier.padding(Theme.space8), verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                        OutlinedTextField(
                            phrase, { phrase = it },
                            placeholder = { Text(t("identity.restorePlaceholder")) },
                            enabled = idle,
                            shape = RoundedCornerShape(Theme.radiusControl),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                            ActionButton(
                                t("identity.restore"), { perform(IdentityAction.Restore(phrase.trim())) },
                                level = ButtonLevel.Secondary, enabled = idle && phrase.isNotBlank(),
                            )
                        }
                    }
                    RowDivider(inset = Theme.rowX)
                    // The other device's QR code holds the same words.
                    ActionRow(t("identity.scan"), Icons.Rounded.QrCodeScanner, enabled = idle) {
                        scope.launch {
                            scanQr(context)?.fold(
                                { words -> perform(IdentityAction.Restore(words.trim())) },
                                { error = t("settings.credentialImport.couldNotOpenTheScanner") },
                            )
                        }
                    }
                }
                Card(Modifier.padding(top = Theme.space8)) {
                    ActionRow(t("identity.lost"), enabled = idle) {
                        model.notices.confirm(t("identity.lost"), t("identity.lost"), t("identity.lostNote"), destructive = true) {
                            perform(IdentityAction.Replace)
                        }
                    }
                }
                Footer(t("identity.lostNote"))
            }
            IdentityStatus.Enrolling -> {
                Footer(t("identity.enrolling"))
                SignIn(signingIn, idle, cancel = { running?.cancel() }) { perform(IdentityAction.Enrol) }
            }
            is IdentityStatus.Waiting -> Footer(t("identity.waiting", "from" to current.from))
            is IdentityStatus.Ready -> {
                Footer(t("identity.ready"), Theme.colors.ok)
                Card {
                    NavRow(t("courseReviews.mine"), null, Icons.Rounded.RateReview) { navigator.openMyReviews() }
                }
                SectionLabel(t("identity.transfer"))
                if (current.registered) {
                    val qr = rememberSavedSecret(SavedSecret.IDENTITY_QR)
                    val words = rememberSavedSecret(SavedSecret.IDENTITY_PHRASE)
                    Card {
                        SecretRow(t("identity.showQr"), Icons.Rounded.QrCode, qr)
                        qr.value?.let { svg ->
                            Box(Modifier.fillMaxWidth().padding(Theme.space8), Alignment.Center) { SvgQrCode(svg) }
                        }
                        RowDivider(inset = ICON_ROW_INSET)
                        SecretRow(t("identity.showPhrase"), Icons.Rounded.Key, words)
                        words.value?.let { shown ->
                            Text(
                                shown, fontFamily = FontFamily.Monospace, color = Theme.colors.ink,
                                modifier = Modifier.padding(horizontal = Theme.rowX, vertical = Theme.rowY),
                            )
                        }
                    }
                    Footer(t("identity.secretWarning"), Theme.colors.danger)
                } else {
                    Footer(t("identity.phraseNotYet"))
                }
                Card(Modifier.padding(top = Theme.space8)) {
                    SwitchRow(t("identity.deleteKeepReviews"), keepReviews, enabled = idle) { keepReviews = it }
                    RowDivider(inset = Theme.rowX)
                    Box(Modifier.padding(horizontal = Theme.space8, vertical = Theme.space5)) {
                        ActionButton(
                            t("identity.delete"),
                            {
                                val keep = keepReviews
                                model.notices.confirm(t("identity.delete"), t("common.delete"), t("identity.deleteNote"), destructive = true) {
                                    perform(IdentityAction.Delete(keep))
                                }
                            },
                            level = ButtonLevel.Secondary, danger = true, enabled = idle,
                        )
                    }
                }
                Footer(t("identity.deleteNote"))
            }
        }
    }
}

/** The school Google sign-in, and a way out while the browser is open. */
@Composable
private fun SignIn(signingIn: Boolean, idle: Boolean, cancel: () -> Unit, enrol: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        ActionButton(t(if (signingIn) "common.signingIn" else "identity.enrol"), enrol, enabled = idle)
        if (signingIn) ActionButton(t("common.cancel"), cancel, level = ButtonLevel.Text)
    }
}

/** Shows or hides one saved secret; Core asks for the phone's owner first. */
@Composable
private fun SecretRow(title: String, icon: androidx.compose.ui.graphics.vector.ImageVector, secret: SavedSecretAccess) {
    ActionRow(
        if (secret.value != null) t("common.hide") else title, icon, enabled = !secret.busy,
    ) { secret.toggle() }
}

/** Core's SVG QR code (the `qrcode` crate's: one background rect and one
 * path of dark modules), drawn without an SVG library, which the app has
 * none of and needs for nothing else. Black on white whatever the theme:
 * a camera reads it. */
@Composable
private fun SvgQrCode(svg: String) {
    val drawing = remember(svg) {
        val box = Regex("""viewBox="0 0 (\d+) (\d+)"""").find(svg)?.destructured
        val path = Regex("""<path[^>]* d="([^"]+)"""").find(svg)?.groupValues?.get(1)
        if (box == null || path == null) null
        else Triple(box.component1().toFloat(), box.component2().toFloat(), PathParser().parsePathString(path).toPath())
    } ?: return
    val (width, height, modules) = drawing
    // A fixed size the camera reads easily; geometry, not a style value.
    Canvas(Modifier.size(240.dp)) {
        val factor = minOf(size.width / width, size.height / height)
        scale(factor, pivot = Offset.Zero) {
            drawRect(Color.White, size = Size(width, height))
            drawPath(modules, Color.Black)
        }
    }
}
