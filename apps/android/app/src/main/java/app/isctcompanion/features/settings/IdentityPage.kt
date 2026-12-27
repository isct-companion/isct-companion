package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.RateReview
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
import app.isctcompanion.core.identity
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch

/** Settings → Anonymous identity: Core says where this device stands, and
 * each button forwards one `IdentityAction`. */
@Composable
internal fun IdentityPage() {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<IdentityStatus?>(null) }
    var deletedFrom by rememberSaveable { mutableStateOf<String?>(null) }
    var copyLeft by rememberSaveable { mutableStateOf(false) }
    var error by rememberSaveable { mutableStateOf<String?>(null) }
    // The running action; cancelling it ends a sign-in in Core too.
    var running by remember { mutableStateOf<Job?>(null) }
    var signingIn by remember { mutableStateOf(false) }
    var keepReviews by rememberSaveable { mutableStateOf(false) }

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
                        if (action is IdentityAction.Enrol && answer.status == IdentityStatus.READY) offerPastExams()
                    }
                    is IdentityAnswer.Deleted -> {
                        deletedFrom = answer.from
                        copyLeft = answer.copyLeft
                        status = (model.identity(IdentityAction.Status) as? IdentityAnswer.Status)?.status
                    }
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                if (failure.sdkCode != ErrorCode.CANCELLED) error = AppModel.describe(failure)
                // A refused sign-in may have changed what this device has.
                runCatching { model.identity(IdentityAction.Status) }.onSuccess { status = (it as? IdentityAnswer.Status)?.status }
            } finally {
                signingIn = false
                running = null
            }
        }
    }

    /** A closed sign-in, too, may have changed what this device has. */
    fun cancelSignIn() {
        scope.launch {
            running?.cancelAndJoin()
            perform(IdentityAction.Status)
        }
    }

    LaunchedEffect(Unit) { perform(IdentityAction.Status) }
    val idle = running == null
    val delete: @Composable () -> Unit = {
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

    Page {
        // Empty when the account had no record to go.
        deletedFrom?.let {
            Footer(if (it.isEmpty()) t("identity.deletedAll") else t("identity.deleted", "from" to it), Theme.colors.ok)
        }
        if (copyLeft) Footer(t("identity.copyLeft"))
        error?.let { Footer(it, Theme.colors.danger) }
        when (status) {
            null -> Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() }
            IdentityStatus.UNAVAILABLE -> Footer(t("identity.unavailable"))
            IdentityStatus.NONE -> {
                Footer(t("identity.intro"))
                SignIn(signingIn, idle, ::cancelSignIn) { perform(IdentityAction.Enrol) }
                Footer(t("identity.enrolNote"))
                Card(Modifier.padding(top = Theme.space8)) {
                    ActionRow(t("identity.lost"), enabled = idle) {
                        model.notices.confirm(t("identity.lost"), t("identity.lost"), t("identity.lostNote"), destructive = true) {
                            perform(IdentityAction.Replace)
                        }
                    }
                }
                Footer(t("identity.lostNote"))
            }
            IdentityStatus.ENROLLING -> {
                Footer(t("identity.enrolling"))
                SignIn(signingIn, idle, ::cancelSignIn) { perform(IdentityAction.Enrol) }
                delete()
                Footer(t("identity.deleteNote"))
            }
            IdentityStatus.READY -> {
                Footer(t("identity.ready"), Theme.colors.ok)
                Card {
                    NavRow(t("courseReviews.mine"), null, Icons.Rounded.RateReview) { navigator.openMyReviews() }
                }
                Footer(t("identity.readyNote"))
                Card(Modifier.padding(top = Theme.space8)) {
                    SwitchRow(t("identity.deleteKeepReviews"), keepReviews, enabled = idle) { keepReviews = it }
                    RowDivider(inset = Theme.rowX)
                    Box(Modifier.padding(horizontal = Theme.space8, vertical = Theme.space5)) {
                        delete()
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
