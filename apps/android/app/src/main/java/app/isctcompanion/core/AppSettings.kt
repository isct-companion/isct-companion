package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.isctcompanion.design.Format
import java.time.LocalDate

/** What the person changes in Settings, and what its pages read. */
class AppSettings internal constructor(private val core: CoreClient) {
    fun setLocale(language: String) = set(Preference.Locale(language))
    fun setContentLanguage(language: String) = set(Preference.ContentLanguage(language))
    fun setTheme(id: String) = set(Preference.Theme(id))
    fun setLmsBilingualFilter(on: Boolean) = set(Preference.LmsBilingualFilter(on))

    fun turnAllSiteStyles(on: Boolean) = set(Preference.AllSiteStylesOn(on))
    fun turnSiteStyles(site: SchoolSite, on: Boolean) = set(Preference.SiteStylesOn(site, on))
    /** A blank source is the app's own again. */
    fun resetSiteStyles(site: SchoolSite) = set(Preference.SiteStyles(site, "", ""))

    fun setAllowCellular(on: Boolean) = set(Preference.AllowCellular(on))
    fun setMapRoomView(view: String) = set(Preference.CampusMapRoomView(view))

    fun setUpdateChecks(on: Boolean) = set(Preference.AppUpdateChecks(on))
    fun skipUpdate(version: String) = set(Preference.SkippedAppVersion(version))

    fun setReminder(kind: ReminderKind, on: Boolean) = set(kind.preference(on))
    /** Turning one on goes with the permission the system just gave. */
    fun allowReminder(kind: ReminderKind) =
        set(kind.preference(true), Preference.NotificationPermission("granted"))
    fun setClassLead(minutes: UInt) = set(Preference.ClassLeadMinutes(minutes))
    fun setExamLead(minutes: UInt) = set(Preference.ExamLeadMinutes(minutes))
    fun setAssignmentLeads(minutes: List<UInt>) = set(Preference.AssignmentLeadMinutes(minutes))

    fun countQuizzesAsExams(on: Boolean) = set(Preference.Quizzes(on))
    fun setDepartment(id: String?) = set(Preference.DepartmentId(id))

    private fun set(vararg changes: Preference) = core.change(WorkspaceIntent.SetPreferences(changes.toList()))

    /** Closes a closable alert on this device; Core keeps it closed. */
    fun dismissAnnouncement(id: String) = core.change(WorkspaceIntent.DismissAnnouncement(id))

    suspend fun departments(): List<DepartmentView> =
        core.held<WorkspaceQueryResult.Departments>("departments", WorkspaceQuery.Departments).v1

    /** The academic year (April–March) a date belongs to. */
    suspend fun academicYear(date: LocalDate): Int =
        core.ask<WorkspaceQueryResult.AcademicYears>(WorkspaceQuery.AcademicYears(Format.civil(date), 0)).v1.currentYear

    /** The study profile as the workspace stores it (`academicProfile`). */
    data class StudyProfile(val admissionYear: Int?, val enrollments: List<StudyEnrollment>)

    suspend fun studyProfile(): StudyProfile {
        val view = core.held<WorkspaceQueryResult.StudyProfile>("studyProfile", WorkspaceQuery.StudyProfile).v1
        return StudyProfile(view.admissionYear, view.studyEnrollments)
    }

    var pendingProfile by mutableStateOf<StudyProfile?>(null)
        private set

    /** The intent replaces the whole history. Keep the pickers locked across
     * a page recreation until the write and the shared refresh have ended. */
    fun setStudyProfile(profile: StudyProfile) {
        if (pendingProfile != null) return
        pendingProfile = profile
        val write = core.change(WorkspaceIntent.SetStudyProfile(profile.admissionYear, profile.enrollments))
        write.invokeOnCompletion { pendingProfile = null }
    }
}

/** What the app reminds of. */
enum class ReminderKind(internal val preference: (Boolean) -> Preference) {
    CLASSES({ Preference.Classes(it) }),
    EXAMS({ Preference.Exams(it) }),
    ASSIGNMENTS({ Preference.Assignments(it) }),
}
