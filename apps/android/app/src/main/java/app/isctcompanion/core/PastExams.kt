package app.isctcompanion.core

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** What a past-exam subject's page shows: the subject, or the ones a course
 * may stand for. */
sealed interface ExamSubjectAnswer {
    data class Page(val page: ExamSubjectPage) : ExamSubjectAnswer
    data class Candidates(val subjects: List<ExamSubject>) : ExamSubjectAnswer
}

/** ScienceTokyoExam: the account, its documents, requests and uploads. */
class PastExams internal constructor(private val core: CoreClient, private val context: Context) {
    /** The account and its upload, as Core's `exam-account` events and answers
     * report it; null until the page reads it. */
    var account: ExamAccount? by mutableStateOf(null)
        private set
    /** A sign-in waits on the browser. */
    var connecting: Boolean by mutableStateOf(false)
        private set

    internal fun show(account: ExamAccount) {
        this.account = account
    }

    /** This quarter's enrolled courses, read from the device. */
    suspend fun courses(): ExamCourseList =
        core.held<WorkspaceQueryResult.ExamCourses>("examCourses", WorkspaceQuery.ExamCourses).v1

    suspend fun readAccount(): ExamAccount = changeAccount(ExamAction.Account)

    suspend fun connect(): ExamAccount {
        connecting = true
        try {
            return changeAccount(ExamAction.Connect)
        } finally {
            connecting = false
            // The browser sign-in is over, whichever way it ended.
            SignInService.stop(context)
        }
    }

    suspend fun cancelConnect() { ask<ExamAnswer>(ExamAction.CancelConnect) }
    suspend fun acceptTerms(): ExamAccount = carryOut<ExamAnswer.Account>(ExamAction.AcceptTerms).v1
    suspend fun declineTerms(): ExamAccount = carryOut<ExamAnswer.Account>(ExamAction.Decline).v1
    suspend fun disconnect(): ExamAccount = carryOut<ExamAnswer.Account>(ExamAction.Disconnect).v1
    suspend fun deleteAccount(): ExamAccount = carryOut<ExamAnswer.Account>(ExamAction.DeleteAccount).v1

    /** The website's pages, read without the network. */
    suspend fun site(): ExamSitePages = ask<ExamAnswer.Site>(ExamAction.Site).v1
    /** The forms' choices and limits, asked for each time one opens; Core
     * keeps them for a few minutes. */
    suspend fun choices(): ExamChoices = ask<ExamAnswer.Choices>(ExamAction.Choices).v1
    suspend fun search(query: String): List<ExamSubject> = ask<ExamAnswer.Subjects>(ExamAction.Search(query)).v1

    suspend fun subject(code: String, classId: UInt?, freshness: ExamFreshness): ExamSubjectAnswer =
        readSubject(ExamAction.Subject(code, classId, freshness))
    /** Core finds the course's subject and class. */
    suspend fun subjectOfCourse(courseId: String, freshness: ExamFreshness): ExamSubjectAnswer =
        readSubject(ExamAction.CourseSubject(courseId, freshness))

    suspend fun open(id: String, download: Boolean = false): ExamLocalDocument =
        ask<ExamAnswer.Document>(ExamAction.Open(id, download)).v1
    /** Whether the document is saved now. */
    suspend fun setSaved(id: String, saved: Boolean): Boolean = carryOut<ExamAnswer.Saved>(ExamAction.Save(id, saved)).v1
    suspend fun report(id: String, reason: ExamReportReason, detail: String) {
        carryOut<ExamAnswer>(ExamAction.Report(id, reason, detail))
    }

    suspend fun library(): ExamLibrary = ask<ExamAnswer.Library>(ExamAction.Library).v1
    // Both answer the library as it is now.
    suspend fun removeDownload(id: String): ExamLibrary = carryOut<ExamAnswer.Library>(ExamAction.RemoveDownload(id)).v1
    suspend fun deleteSubmission(id: String): ExamLibrary = carryOut<ExamAnswer.Library>(ExamAction.DeleteSubmission(id)).v1

    suspend fun requests(mine: Boolean, cursor: ExamRequestCursor? = null): ExamRequestPage =
        ask<ExamAnswer.Requests>(ExamAction.Requests(mine, cursor)).v1
    suspend fun createRequest(draft: ExamRequestDraft) { carryOut<ExamAnswer>(ExamAction.CreateRequest(draft)) }
    // Both answer the first page of the board on screen (`mine`).
    suspend fun setRequestOpen(id: String, open: Boolean, mine: Boolean): ExamRequestPage =
        carryOut<ExamAnswer.Requests>(ExamAction.SetRequestOpen(id, open, mine)).v1
    suspend fun deleteRequest(id: String, mine: Boolean): ExamRequestPage =
        carryOut<ExamAnswer.Requests>(ExamAction.DeleteRequest(id, mine)).v1

    suspend fun startUpload(start: ExamUploadStart): ExamUploadForm = ask<ExamAnswer.UploadForm>(ExamAction.UploadForm(start)).v1
    /** Core applies an edit that follows a rule and answers the whole form. */
    suspend fun editUpload(form: ExamUploadForm, edit: ExamUploadEdit): ExamUploadForm =
        ask<ExamAnswer.UploadForm>(ExamAction.EditUpload(form, edit)).v1
    /** Whether the staged files can go; the service checks the rest of the form. */
    suspend fun checkFiles(files: List<ExamUploadFile>): ExamUploadReadiness =
        ask<ExamAnswer.UploadReadiness>(ExamAction.UploadReadiness(files)).v1
    // Both answer the new document, when the site named it.
    suspend fun upload(files: List<ExamUploadFile>, draft: ExamUploadDraft): String? =
        ask<ExamAnswer.Uploaded>(ExamAction.Upload(files, draft)).v1
    suspend fun recoverUpload(): String? = ask<ExamAnswer.Uploaded>(ExamAction.RecoverUpload).v1
    suspend fun cancelUpload() { ask<ExamAnswer>(ExamAction.CancelUpload) }

    private suspend fun changeAccount(action: ExamAction): ExamAccount = ask<ExamAnswer.Account>(action).v1

    private suspend fun readSubject(action: ExamAction): ExamSubjectAnswer = when (val answer = ask<ExamAnswer>(action)) {
        is ExamAnswer.Subject -> ExamSubjectAnswer.Page(answer.v1)
        is ExamAnswer.Subjects -> ExamSubjectAnswer.Candidates(answer.v1)
        else -> throw unexpected()
    }

    /** Asks for what only reads, or what the page stops itself. */
    private suspend inline fun <reified A : ExamAnswer> ask(action: ExamAction): A =
        answer(core.call { it.examShare(action) })

    /** Asks for a change, which goes on when the page is left. */
    private suspend inline fun <reified A : ExamAnswer> carryOut(action: ExamAction): A =
        answer(core.carryOut { it.examShare(action) })

    private inline fun <reified A : ExamAnswer> answer(answer: ExamAnswer): A {
        if (answer is ExamAnswer.Account) account = answer.v1
        return answer as? A ?: throw unexpected()
    }

    private fun unexpected() = sdkFailure(ErrorCode.INTERNAL, "Core answered another action.")
}
