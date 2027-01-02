package app.isctcompanion.features.schoolstatus

import app.isctcompanion.design.signInStateText
import app.isctcompanion.design.Format
import app.isctcompanion.design.t
import app.isctcompanion.design.lookup
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import app.isctcompanion.core.AccountWait
import app.isctcompanion.core.DataState
import app.isctcompanion.core.DataStatus
import app.isctcompanion.core.Held
import app.isctcompanion.core.RunView
import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SyncFailure
import app.isctcompanion.core.SyncLabel
import app.isctcompanion.core.RetryPlan
import app.isctcompanion.core.SyncSnapshot
import app.isctcompanion.core.SyncSource
import app.isctcompanion.core.SyncAttentionProblem
import app.isctcompanion.core.SyncWork
import app.isctcompanion.core.SignInPresentation

fun sourceName(source: SyncSource): String = when (source) {
    SyncSource.LMS -> "LMS"
    SyncSource.KYOMU -> t("syncStatus.source.kyomu")
    SyncSource.REFERENCES -> t("syncStatus.dataset.referenceData")
}

/** A dataset by the id Core puts in `RunView.dataset`. */
fun dataset(dataset: String): String = when (dataset) {
    "lms.enrolment" -> t("common.courses")
    "lms.deadlines" -> t("syncStatus.dataset.deadlines")
    "lms.course" -> t("syncStatus.dataset.courseContent")
    "lms.assign" -> t("common.assignments")
    "lms.history" -> t("syncStatus.dataset.pastCourses")
    "kyomu.page" -> t("syncStatus.dataset.kyomuPages")
    "reference" -> t("syncStatus.dataset.referenceData")
    else -> dataset
}

/** A Core label: a catalog key filled with Core's arguments. */
fun label(label: SyncLabel): String {
    val values = label.args.mapNotNull { (name, value) -> value?.let { name to it } }
    return lookup(label.key, *values.toTypedArray()) ?: label.key
}

fun heldText(held: Held): String = when (held) {
    is Held.Offline -> t("syncStatus.waitingForAConnection")
    is Held.Cellular -> t("syncStatus.waitingForWifi")
    // Android's Battery Saver, not iOS's Low Power Mode.
    is Held.PowerSaver -> t("syncStatus.pausedPowerSaver")
    is Held.Background -> t("syncStatus.resumesWhenTheAppIs")
    is Held.Backoff -> Format.waits("syncStatus.retryAtTime", held.until)
    is Held.HostPaused -> Format.waits("app.hostIsNotAnsweringRetries", held.until)
    // No credential on the key's path can serve it now; not a failure.
    is Held.Account -> when (val wait = held.wait) {
        is AccountWait.Person -> t("syncStatus.held.person")
        // A pause after a sign-in without a verdict, said as the account row says it.
        is AccountWait.Paused -> Format.waits("schoolSession.state.unavailableRetry", wait.until)
    }
    is Held.Resetting -> t("syncStatus.resetting")
    is Held.Prerequisite -> t("syncStatus.waitingForTheDataIt")
}

/** "Could not update Deadlines · reason · retrying at 14:05". */
internal fun failureText(failure: SyncFailure, name: String): String =
    listOfNotNull(
        t("syncStatus.couldNotUpdateSource", "source" to name),
        label(failure.reason),
        failure.retryAt?.let { Format.waits("syncStatus.failure.retriesAt", it) },
    ).joinToString(" · ")

/** The one line of a データ更新 row: Core's state of `name`, then the check
 * time of the same records (`DataStatus`). */
fun dataStatusText(status: DataStatus, name: String): String {
    val head = when (val state = status.state) {
        // Not followed, or never read: there is no check time to add.
        is DataState.Off -> return t("settings.main.off")
        is DataState.NeedsYear -> return t("settings.dataUpdates.setTheYearYouStarted")
        is DataState.NeverChecked -> return t("settings.dataUpdates.notCheckedYet")
        is DataState.Resetting -> t("syncStatus.resetting")
        is DataState.Checking -> t("settings.academicCalendar.checking")
        is DataState.Maintenance ->
            listOfNotNull(t("syncStatus.sourceIsUnderMaintenance", "source" to name), state.note).joinToString(" · ")
        is DataState.NotConnected -> t("common.notConnected")
        is DataState.NeedsYou -> t("syncStatus.held.person")
        is DataState.Offline -> heldText(Held.Offline)
        is DataState.Failed -> failureText(state.failure, name)
        is DataState.Waiting -> heldText(state.held)
        is DataState.Current -> t("syncStatus.upToDate")
    }
    val checked = status.checkedAt?.let { t("settings.dataUpdates.lastCheckedDate", "date" to Format.due(it)) }
        ?: t("settings.dataUpdates.notCheckedYet")
    val changed = status.changedAt
        ?.takeIf { status.state is DataState.Current }
        ?.let { t("settings.dataUpdates.changedDate", "date" to Format.due(it)) }
    return listOfNotNull(head, checked, changed).joinToString(" · ")
}

/** The one thing that needs the person, for 今日's banner. [presentation]
 * and [explanation] are what it opens when tapped: the account's own
 * explanation and its buttons, or a failure's (a catalog key). */
data class SyncProblem(
    val text: String,
    val retry: RetryPlan?,
    val signIn: SchoolAuthProfile?,
    val presentation: SignInPresentation? = null,
    val explanation: String? = null,
) {
    val explains: Boolean get() = presentation?.reasonKey != null || explanation != null
}

val SyncSnapshot.problem: SyncProblem?
    get() = when (val problem = attention.problem) {
        is SyncAttentionProblem.Account -> SyncProblem(
            problem.presentation?.let { signInStateText(it) } ?: t("syncStatus.held.person"),
            null, problem.profile, presentation = problem.presentation,
        )
        is SyncAttentionProblem.RunFailed ->
            SyncProblem(failureText(problem.failure, dataset(problem.dataset)), problem.retry, null, explanation = problem.failure.explanation)
        is SyncAttentionProblem.SourceFailed ->
            SyncProblem(failureText(problem.failure, sourceName(problem.source)), problem.retry, null, explanation = problem.failure.explanation)
        null -> null
    }

val SyncSnapshot.line: String
    get() = when (val work = attention.primary) {
        is SyncWork.Resetting -> t("syncStatus.resetting")
        is SyncWork.Problem -> problem?.text
        is SyncWork.Maintenance -> t("syncStatus.sourceIsUnderMaintenance", "source" to sourceName(work.source))
        is SyncWork.Active -> runs.firstOrNull { it.run == work.run }?.let { run ->
            listOfNotNull(label(run.label), run.current?.let(::label)).joinToString(" · ")
        }
        is SyncWork.Held -> runs.firstOrNull { it.run == work.run }?.let { run ->
            run.held?.let { "${label(run.label)} · ${heldText(it)}" }
        }
        null -> null
    } ?: t("syncStatus.upToDate")
