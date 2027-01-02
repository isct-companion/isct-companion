package app.isctcompanion.features.pastexams

import androidx.compose.runtime.Stable
import kotlinx.coroutines.CoroutineScope
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.resultOf
import app.isctcompanion.core.PastExams
import app.isctcompanion.design.errorText
import android.net.Uri
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import app.isctcompanion.IsctApplication
import app.isctcompanion.LocalModel
import app.isctcompanion.core.ExamChoices
import app.isctcompanion.core.ExamNewTeacher
import app.isctcompanion.core.ExamSubject
import app.isctcompanion.core.ExamUploadDraft
import app.isctcompanion.core.ExamUploadEdit
import app.isctcompanion.core.ExamUploadFile
import app.isctcompanion.core.ExamUploadForm
import app.isctcompanion.core.ExamUploadPhase
import app.isctcompanion.core.ExamUploadReadiness
import app.isctcompanion.core.ExamUploadStatus
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.t
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A past exam being shared: Core's form, the files staged for it and what
 * runs. The upload runs in the process's scope, so it outlives the sheet. */
@Stable
internal class ExamUploadState(
    private val model: AppModel,
    private val app: IsctApplication,
    private val scope: CoroutineScope,
    form: ExamUploadForm,
    val choices: ExamChoices,
) {
    private val staging = File(app.cacheDir, "exam-upload/${UUID.randomUUID()}")
    private var left = false

    var form by mutableStateOf(form)
        private set
    var files by mutableStateOf(emptyList<ExamUploadFile>())
        private set
    /** A teacher the site does not list, while the name is typed. */
    var newTeacher by mutableStateOf<ExamNewTeacher?>(null)
    /** Subjects to add, as the browse search finds them. */
    var query by mutableStateOf("")
    var hits by mutableStateOf<List<ExamSubject>?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    private var loading by mutableStateOf(false)
    var picking by mutableStateOf(false)
        private set
    var sending by mutableStateOf(false)
        private set
    /** Whether the staged files can go; the service checks the rest of the form. */
    private var checked by mutableStateOf<Pair<List<ExamUploadFile>, ExamUploadReadiness>?>(null)

    /** Core's `exam-account` events carry the upload's progress. */
    val progress: ExamUploadStatus? get() = model.exams.account?.upload
    val busy get() = loading || picking || sending
    val pending get() = progress?.phase == ExamUploadPhase.PENDING
    val canEdit get() = !busy && !pending
    val readiness get() = checked?.takeIf { it.first == files }?.second
    val isReady: Boolean
        get() {
            val unfinishedName = newTeacher?.let { it.familyName.isNotBlank() || it.givenName.isNotBlank() } == true
            return canEdit && readiness?.let { it.reasonKey == null } == true && !unfinishedName
        }

    /** A plain field: the draft changes here. */
    fun edit(update: (ExamUploadDraft) -> ExamUploadDraft) {
        form = form.copy(draft = update(form.draft))
    }

    /** An edit with rules: Core answers the form it leads to. */
    fun change(step: ExamUploadEdit, then: () -> Unit = {}) {
        scope.launch {
            loading = true
            error = null
            try {
                form = model.exams.editUpload(form, step)
                then()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                error = errorText(failure)
            } finally {
                loading = false
            }
        }
    }

    /** Copies [uris] in; Files replaces the selection, photos and scanned
     * pages add to it. */
    fun stage(uris: List<Uri>, replace: Boolean) {
        if (uris.isEmpty()) return
        scope.launch {
            picking = true
            error = null
            val selection = File(staging, UUID.randomUUID().toString())
            try {
                val next = withContext(Dispatchers.IO) { stageFiles(app, selection, uris, choices.limits.maxUploadBytes) }
                if (replace) {
                    files.mapNotNull { File(it.path).parentFile }.distinct().forEach { it.deleteRecursively() }
                    files = next
                } else {
                    files = files + next
                }
            } catch (cancelled: CancellationException) {
                selection.deleteRecursively()
                throw cancelled
            } catch (_: TooLarge) {
                selection.deleteRecursively()
                error = t("error.exam-share-upload-size")
            } catch (_: Exception) {
                selection.deleteRecursively()
                error = t("examShare.upload.failedFiles")
            } finally {
                picking = false
            }
        }
    }
    /** Puts a file [offset] places further in the order its pages are sent. */
    fun move(index: Int, offset: Int) {
        files = files.toMutableList().apply { add(index + offset, removeAt(index)) }
    }

    fun remove(file: ExamUploadFile) {
        File(file.path).delete()
        files = files - file
    }

    fun scannerFailed(reason: Exception) {
        error = errorText(reason)
    }

    suspend fun search() {
        val trimmed = query.trim()
        hits = null
        if (trimmed.isEmpty()) return
        delay(300)
        resultOf { model.exams.search(trimmed) }
            .onSuccess { found -> hits = found.filterNot { it.code in form.draft.subjectCodes } }
            .onFailure { error = errorText(it) }
    }

    suspend fun check() {
        if (picking) return
        checked = null
        val selection = files
        resultOf { model.exams.checkFiles(selection) }
            .onSuccess { checked = selection to it }
            .onFailure { error = errorText(it) }
    }

    /** [uploaded] gets the new document's id when the site named it. */
    fun upload(uploaded: (String?) -> Unit) = send(uploaded) { upload(files, form.draft) }

    /** Finishes an upload that stopped after its files had gone. */
    fun recover(uploaded: (String?) -> Unit) = send(uploaded) { recoverUpload() }

    fun cancelUpload() {
        scope.launch { resultOf { model.exams.cancelUpload() }.onFailure { error = errorText(it) } }
    }

    /** The sheet is gone. The process-owned upload still owns the files if it
     * leaves before Core finishes reading them. */
    fun leave() {
        left = true
        if (!sending) app.scope.launch(Dispatchers.IO) { staging.deleteRecursively() }
    }

    private fun send(uploaded: (String?) -> Unit, work: suspend PastExams.() -> String?) {
        sending = true
        error = null
        app.scope.launch {
            try {
                val document = model.exams.work()
                withContext(Dispatchers.IO) { staging.deleteRecursively() }
                model.notices.show(t("examShare.upload.uploaded"))
                if (!left) uploaded(document)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                // A deliberate transfer cancellation leaves the form available.
                if (failure.sdkCode != ErrorCode.CANCELLED) {
                    val reason = errorText(failure)
                    if (left) model.notices.show(reason) else error = reason
                }
            } finally {
                sending = false
                if (left) withContext(Dispatchers.IO) { staging.deleteRecursively() }
            }
        }
    }
}

@Composable
internal fun rememberExamUpload(form: ExamUploadForm, choices: ExamChoices): ExamUploadState {
    val model = LocalModel.current
    val app = LocalContext.current.applicationContext as IsctApplication
    val scope = rememberCoroutineScope()
    val state = remember { ExamUploadState(model, app, scope, form, choices) }
    DisposableEffect(state) { onDispose { state.leave() } }
    LaunchedEffect(state.query) { state.search() }
    LaunchedEffect(state.files, state.picking) { state.check() }
    return state
}
