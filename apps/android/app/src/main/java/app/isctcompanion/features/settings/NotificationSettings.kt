package app.isctcompanion.features.settings

import androidx.compose.material3.TextButton
import android.provider.Settings
import android.content.Intent
import android.Manifest
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.LocalModel
import app.isctcompanion.core.NotificationScheduler
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch
import app.isctcompanion.core.NotificationChoices
import app.isctcompanion.core.Preference

internal object ReminderLeads {
    fun label(minutes: Int): String = when {
        minutes == 1440 -> t("settings.notification.oneDayBefore")
        minutes % 1440 == 0 -> t("settings.notification.daysBefore", "days" to minutes / 1440)
        minutes == 60 -> t("settings.notification.oneHourBefore")
        minutes % 60 == 0 -> t("settings.notification.hoursBefore", "hours" to minutes / 60)
        else -> t("settings.notification.minutesBefore", "minutes" to minutes)
    }

    /** Core resolves every choice's default (`notification_preferences`). */
    fun summary(choices: NotificationChoices?): String {
        val parts = mutableListOf<String>()
        if (choices?.classes == true) parts.add(t("settings.main.classesLead", "lead" to label(choices.classLeadMinutes.toInt())))
        if (choices?.exams == true) parts.add(t("settings.main.examsLead", "lead" to label(choices.examLeadMinutes.toInt())))
        if (choices?.assignments == true) {
            parts.add(t("settings.main.assignmentsCount", "count" to choices.assignmentLeadMinutes.size))
        }
        return if (parts.isEmpty()) t("settings.main.off") else parts.joinToString(" · ")
    }
}

/** Reminder switches and their timings; the system permission is asked on
 * the first switch-on. The switches sync between devices but the permission
 * is this phone's, so the page offers the desktop's test notification. */
@Composable
internal fun NotificationsPage(openLeads: () -> Unit) {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var denied by remember { mutableStateOf(NotificationScheduler.denied(context)) }
    var tested by remember { mutableStateOf(false) }
    // The answer can change in the system settings while this page is away,
    // as iOS re-reads it when the scene becomes active.
    LifecycleResumeEffect(Unit) {
        denied = NotificationScheduler.denied(context)
        if (NotificationScheduler.allowed(context) && model.notificationsBlocked) model.resyncNotifications()
        onPauseOrDispose {}
    }
    var pending by remember { mutableStateOf<((Boolean) -> Preference)?>(null) }
    var testPending by remember { mutableStateOf(false) }
    val choices = model.preferences?.notifications
    val leadOptions = model.preferences?.reminderLeadOptions
    val turnOn = { change: (Boolean) -> Preference ->
        scope.launch { model.setPreferences(listOf(change(true), Preference.NotificationPermission("granted"))) }
    }
    val sendTest = {
        tested = NotificationScheduler.sendTest(context)
        denied = !tested
        model.resyncNotifications()
    }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        denied = !granted
        val change = pending
        val test = testPending
        pending = null
        testPending = false
        when {
            !granted -> Unit
            test -> sendTest()
            change != null -> turnOn(change)
        }
    }
    val toggle = { change: (Boolean) -> Preference, on: Boolean ->
        if (!on) {
            scope.launch { model.setPreference(change(false)) }
        } else if (NotificationScheduler.allowed(context)) {
            turnOn(change)
        } else {
            pending = change
            NotificationScheduler.asking(context)
            launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
    fun lead(change: Preference) = scope.launch { model.setPreference(change) }
    Page {
        Card {
            SwitchRow(t("settings.main.remindMeBeforeClasses"), choices?.classes == true) { toggle({ on -> Preference.Classes(on) }, it) }
            if (choices?.classes == true && leadOptions != null) {
                RowDivider(inset = Theme.rowX)
                PickerRow(t("settings.main.remindMe"), choices.classLeadMinutes.toInt(), leadOptions.classes.map(UInt::toInt)) { lead(Preference.ClassLeadMinutes(it.toUInt())) }
            }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            SwitchRow(t("settings.main.remindMeBeforeExams"), choices?.exams == true) { toggle({ on -> Preference.Exams(on) }, it) }
            if (choices?.exams == true && leadOptions != null) {
                RowDivider(inset = Theme.rowX)
                PickerRow(t("settings.main.remindMe"), choices.examLeadMinutes.toInt(), leadOptions.exams.map(UInt::toInt)) { lead(Preference.ExamLeadMinutes(it.toUInt())) }
            }
            // Also decides Today's upcoming exams, so it stays while reminders
            // are off and asks for no permission.
            RowDivider(inset = Theme.rowX)
            SwitchRow(
                t("settings.main.countQuizzesAsExams"), choices?.quizzes == true,
                detail = t("settings.main.quizzesAppearInUpcomingExams"),
            ) { on -> scope.launch { model.setPreference(Preference.Quizzes(on)) } }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            SwitchRow(t("settings.main.remindMeBeforeAssignmentDeadlines"), choices?.assignments == true) { toggle({ on -> Preference.Assignments(on) }, it) }
            if (choices?.assignments == true) {
                RowDivider(inset = Theme.rowX)
                NavRow(
                    t("settings.main.remindMe"),
                    choices.assignmentLeadMinutes.map(UInt::toInt).sortedDescending().joinToString("、", transform = ReminderLeads::label),
                    onClick = openLeads,
                )
            }
        }
        Card(Modifier.padding(top = Theme.space4)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth().padding(start = Theme.rowX, end = Theme.space4, top = Theme.space2, bottom = Theme.space2),
            ) {
                Text(t("settings.main.testNotification"), color = Theme.colors.ink, modifier = Modifier.weight(1f))
                TextButton(onClick = {
                    if (NotificationScheduler.allowed(context)) {
                        sendTest()
                    } else {
                        testPending = true
                        NotificationScheduler.asking(context)
                        launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                }) { Text(t("settings.notification.send")) }
            }
            if (denied) {
                RowDivider(inset = Theme.rowX)
                NavRow(t("settings.main.openSettings"), null) {
                    context.startActivity(
                        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                            .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
                    )
                }
            }
        }
        if (denied) {
            Footer(t("settings.main.notificationsAreNotAllowedAllow"), Theme.colors.danger)
        } else if (tested) {
            Footer(t("settings.notification.theSystemAcceptedTheTest"))
        }
    }
}


@JvmName("minutePickerRow")
@Composable
private fun PickerRow(title: String, selected: Int, minutes: List<Int>, choose: (Int) -> Unit) =
    PickerRow(title, selected, minutes.map { it to ReminderLeads.label(it) }, choose)
