package app.isctcompanion.features.settings

import app.isctcompanion.core.AppSettings
import app.isctcompanion.design.ReadFailure
import app.isctcompanion.core.rememberCoreRead
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.core.StudyEnrollment
import app.isctcompanion.core.StudyEntryKind
import app.isctcompanion.core.StudyStage
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t

/** 学習プロフィール: department, admission year and degree programme, the
 * desktop's Study settings. The department is `settings.departmentId`; the
 * year and programme go through Core's `setStudyProfile`, as on desktop. Each
 * choice saves at once; a programme picked before the year waits for it. */
@Composable
internal fun StudyProfilePage() {
    val model = LocalModel.current
    val departments = rememberCoreRead { it.settings.departments() }
    val currentYear = rememberCoreRead { it.settings.academicYear(Format.today()) }
    val pending = model.settings.pendingProfile
    val reading = rememberCoreRead(pending, enabled = pending == null) { it.settings.studyProfile() }
    val stored = pending ?: reading.value
    val editable = pending == null && stored != null && reading.failure == null
    // A programme chosen before a year has no admission term yet.
    var pendingStage by rememberSaveable { mutableStateOf<StudyStage?>(null) }
    val year = stored?.admissionYear
    val stage = pendingStage ?: stored?.enrollments?.lastOrNull()?.stage ?: StudyStage.UNKNOWN

    // Core stores only ids of its department table, so the stored id is a
    // picker value as it is.
    val departmentId = model.records.preferences?.departmentId.orEmpty()
    val departmentOptions = listOf("" to t("settings.studyProfile.notSet")) +
        departments.value.orEmpty().map { it.id to it.name }
    // The desktop's choices: the ten years up to next year, plus a stored one.
    val now = currentYear.value ?: Format.today().year
    val years = ((0 until 10).map { now + 1 - it } + listOfNotNull(year)).distinct().sortedDescending()
    val stages = listOf(
        StudyStage.UNKNOWN to t("settings.studyProfile.notSet"), StudyStage.UNDERGRADUATE to t("settings.studyProfile.undergraduate"), StudyStage.MASTER to t("settings.studyProfile.master"),
        StudyStage.PROFESSIONAL to t("settings.studyProfile.professionalDegree"), StudyStage.DOCTORAL to t("settings.studyProfile.doctoral"),
    )

    /** Builds the profile the desktop's save would: the programme replaces the
     * latest enrollment's stage, and enrollments without a term start in the
     * admission year's 1Q. */
    fun choose(chosenYear: Int?, chosenStage: StudyStage) {
        // A failed or pending read is never an empty profile.
        val profile = reading.value ?: return
        if (reading.failure != null || model.settings.pendingProfile != null) return
        val enrollments = profile.enrollments.toMutableList()
        if (enrollments.isEmpty()) {
            if (chosenStage != StudyStage.UNKNOWN) enrollments.add(StudyEnrollment(chosenStage, StudyEntryKind.UNKNOWN, null, ""))
        } else {
            enrollments[enrollments.lastIndex] = enrollments.last().copy(stage = chosenStage)
        }
        if (enrollments.any { it.admittedTerm.isEmpty() }) {
            if (chosenYear == null) {
                pendingStage = chosenStage
                return
            }
            enrollments.replaceAll { if (it.admittedTerm.isEmpty()) it.copy(admittedTerm = "$chosenYear-1Q") else it }
        }
        enrollments.sortBy { it.admittedTerm }
        pendingStage = null
        model.settings.setStudyProfile(AppSettings.StudyProfile(chosenYear, enrollments))
    }

    Page {
        ReadFailure(reading, departments, currentYear)
        Card {
            PickerRow(
                t("settings.main.department"), departmentId, departmentOptions,
                enabled = departments.answered && departments.failure == null,
            ) { id ->
                model.settings.setDepartment(id.ifEmpty { null })
            }
            RowDivider(inset = Theme.rowX)
            PickerRow(
                t("settings.main.admissionYear"), year,
                listOf<Pair<Int?, String>>(null to t("settings.studyProfile.notSet")) + years.map { it to t("settings.main.enteredYear", "year" to it) },
                enabled = editable,
            ) { choose(it, stage) }
            RowDivider(inset = Theme.rowX)
            PickerRow(t("settings.main.degreeStage"), stage, stages, enabled = editable) { choose(year, it) }
        }
        if (pendingStage != null) Footer(t("settings.studyProfile.chooseAnAdmissionYear"), Theme.colors.danger)
        else Footer(t("settings.main.usedForCourseSuggestionsAnd"))
        // What counts as an exam is about one's studies, not reminders: it
        // decides Today's upcoming exams too (as on desktop and iOS).
        Card(Modifier.padding(top = Theme.space4)) {
            SwitchRow(
                t("settings.main.countQuizzesAsExams"), model.records.preferences?.notifications?.quizzes == true,
                detail = t("settings.main.quizzesAppearInUpcomingExams"),
            ) { on -> model.settings.countQuizzesAsExams(on) }
        }
    }
}
