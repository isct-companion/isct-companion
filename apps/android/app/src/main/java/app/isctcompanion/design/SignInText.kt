package app.isctcompanion.design

import app.isctcompanion.core.SchoolAuthProfile
import app.isctcompanion.core.SchoolMaintenance
import app.isctcompanion.core.SignInPresentation

/* Words for Core's sign-in state (`SignInPresentation`). */

fun signInText(presentation: SignInPresentation): String =
    listOfNotNull(signInStateText(presentation), signInReasonText(presentation)).joinToString(" · ")

fun signInStateText(presentation: SignInPresentation): String = Format.waits(presentation.stateKey, presentation.time)

fun signInReasonText(presentation: SignInPresentation): String? =
    presentation.reasonKey?.let { Format.waits(it, presentation.time) }

/** Retry while nobody may sign in: greyed out, saying when it works. */
fun retryWaitText(presentation: SignInPresentation): String? =
    if (presentation.retryWaits) Format.waits("schoolSession.retryWhen", presentation.time) else null

/** An account's site under maintenance (LMS for Science Tokyo, 教務Web for
 * Tokyo Tech), with the school's notice. */
fun maintenanceText(profile: SchoolAuthProfile, maintenance: SchoolMaintenance): String {
    val site = t(if (profile == SchoolAuthProfile.SCIENCE) "syncStatus.source.lms" else "syncStatus.source.kyomu")
    return listOfNotNull(t("schoolSession.maintenance", "site" to site), maintenance.notice?.ifBlank { null }).joinToString("\n")
}
