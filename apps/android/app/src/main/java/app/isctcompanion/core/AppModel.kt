package app.isctcompanion.core

import app.isctcompanion.widgets.WidgetStorage
import android.content.Context
import android.provider.Settings
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.isctcompanion.design.AppNotices
import app.isctcompanion.design.errorText
import app.isctcompanion.design.t
import java.io.File
import java.lang.ref.WeakReference
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** The shell's one owner of the Core session: it opens it, reports lifecycle
 * facts to it and hands its events to the subject each is about. What a page
 * reads or asks for belongs to those subjects; every decision about what is
 * due, grouped or shown stays in Core. Lives as long as the process, so state
 * survives activity recreation. Every member is used on the main thread. */
class AppModel(private val context: Context, private val scope: CoroutineScope) {
    sealed interface Status {
        data object Opening : Status
        data object Ready : Status
        data class Failed(val message: String) : Status
    }

    var status: Status by mutableStateOf(Status.Opening)
        private set

    val notices = AppNotices()
    private val core = CoreClient(scope, notices) { force -> refresh(force)?.join() }

    val records = SharedRecords(scope) { refresh(force = false) }
    val assignments = Assignments(core)
    val courses = Courses(core, assignments)
    val timetable = Timetable(core, scope) { records.today }
    val settings = AppSettings(core)
    val exams = PastExams(core, context)
    val accounts = SchoolAccounts(core)
    val sync = SchoolSync(core)
    val backup = CloudBackup(core, scope) { notices.show(t("settings.backup.clockSkew")) }
    val map = CampusMap(core)
    val matrix = MatrixScan(core)
    val printer = CampusPrinter(core)
    /** Newer releases from GitHub, offered on 今日. */
    val updater = AppUpdater(context, core)

    val browser = SchoolBrowserHost(context)
    /** Google Drive sign-in; the activity in front attaches its consent screen. */
    val drive = DriveTokens(context)
    val web = WebRouter(browser, scope, context, notices::show)

    private val wake = CoreWake(context, scope, core)
    private val facts = DeviceFacts(context, scope, sync::hint)
    private val opening = Mutex()
    /** Whether the session was opened running rather than suspended. */
    private var openedInFront = false

    /** Core has reminders for this device but it may not post them. */
    var notificationsBlocked: Boolean by mutableStateOf(false)
        private set

    /** See [CoreClient.contentRevision]. */
    val contentRevision: Int get() = core.contentRevision
    val undo: UndoAction? get() = core.undo
    fun applyUndo(operation: UndoAction) = core.applyUndo(operation)
    fun dismissUndo(operation: UndoAction) = core.dismissUndo(operation)

    // Opening

    /** Opens the session once for the activity, background work or printing,
     * and again after a failed start (the Retry of the failure screen).
     * Other system entry points can run without loading the SDK. */
    suspend fun start() = opening.withLock {
        if (status == Status.Ready) return@withLock
        status = Status.Opening
        try {
            // A retry after a failure past this point keeps the open session.
            val session = core.session ?: openSession()
            refresh(force = true)?.join()
            accounts.refresh()
            sync.read()
            backup.refresh()
            status = Status.Ready

            facts.watch()
            // WorkManager can start the process with no activity in front.
            val foreground = inFront()
            sync.hint(if (foreground) Hint.Foreground else Hint.Background)
            if (foreground && !openedInFront) runCatching { session.resume() }
            if (!foreground && openedInFront) runCatching { session.suspend() }
            wake.read()
            session.startAppUpdates()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            status = Status.Failed(errorText(error))
        }
    }

    /** Retries a failed start on the process scope so leaving the failure
     * screen does not cancel it. */
    fun retryStart() {
        scope.launch { start() }
    }

    /** Opens Core's session and starts listening to it; [start] runs the
     * reads that follow. */
    private suspend fun openSession(): Session {
        TlsVerifier.install(context)
        openedInFront = inFront()
        val session = Session.open(
            sessionConfig(), KeystoreVault(context), browser, WebCookieSeed(),
            PlatformPorts.Android(ExamBrowserOpener(context), drive),
        )
        session.attachWidgets(WidgetStorage(context))
        session.attachOwnerCheck(OwnerCheck(context))
        val model = WeakReference(this)
        session.attachReminderPort(NotificationScheduler(context) { needed ->
            model.get()?.notificationsBlocked = needed
        })
        core.session = session
        val stream = session.subscribe()
        scope.launch { listen(stream) }
        // The web screen reads page snapshots only once events stream.
        web.session = session
        return session
    }

    private fun sessionConfig() = SessionConfig(
        dataDirectory = File(context.filesDir, "core").apply { mkdirs() }.absolutePath,
        filesDirectory = File(context.filesDir, "files").apply { mkdirs() }.absolutePath,
        appVersion = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty(),
        initialNetwork = SyncNetwork.UNKNOWN, startSuspended = !openedInFront,
        // Google Drive is Android's provider; Core reads whether it was
        // connected and owns every Drive request.
        cloudProviders = listOf(CloudProvider.GOOGLE_DRIVE), authorizedCloudProviders = emptyList(),
        // The name the person gave the phone in Settings › About phone.
        deviceName = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME),
    )

    // Events

    private suspend fun listen(stream: Subscription) {
        while (true) {
            val update = try {
                stream.next()
            } catch (error: Exception) {
                return
            }
            when (update) {
                is StreamUpdate.Event -> hear(update.event)
                is StreamUpdate.SnapshotRequired -> readEverything()
            }
        }
    }

    private suspend fun hear(event: CoreEvent) {
        when (event) {
            is CoreEvent.WorkspaceChanged -> refresh(force = false)
            is CoreEvent.SyncSnapshot -> sync.show(event.snapshot)
            is CoreEvent.SchoolSession -> {
                accounts.show(event.snapshot)
                accounts.refreshSaved()
            }
            is CoreEvent.CloudSyncState -> backup.refresh()
            is CoreEvent.WakeDirective -> wake.follow(event.directive)
            is CoreEvent.ExamAccount -> exams.show(event.account)
            is CoreEvent.AppUpdate -> updater.show(event.update)
            is CoreEvent.OcrProgress -> matrix.show(event.operationId, event.completed)
            is CoreEvent.SchoolWebPage -> web.adopt(event.page)
            is CoreEvent.SchoolWebNotice -> web.show(event.notice, event.site)
            // No screen here lists finder results; the catalog changes once
            // per department while it downloads.
            is CoreEvent.SchoolIngest, is CoreEvent.SchoolDownload, is CoreEvent.CatalogChanged -> Unit
        }
    }

    /** Events were missed: what they carry is read again. */
    private suspend fun readEverything() {
        runCatching { core.session?.refreshWidgets() }
        refresh(force = true)
        wake.read()
        updater.read()
        web.refreshPages()
        accounts.refresh()
        sync.read()
        backup.refresh()
        // Only once the past-exams page read it; events carry it after.
        if (exams.account != null) scope.launch { core.peek { exams.readAccount() } }
    }

    /** Reads again what the pages share, and tells open pages to ask for
     * theirs; `force` whatever Core says changed. */
    private fun refresh(force: Boolean): Job? {
        val session = core.session ?: return null
        core.contentChanged(force)
        if (force) timetable.weeks.invalidate() else timetable.weeks.invalidateIfChanged(session)
        return records.refresh(session, force)
    }

    // Lifecycle

    fun foreground(active: Boolean) {
        val session = core.session ?: return
        if (active) {
            runCatching { session.resume() }
            sync.hint(Hint.Foreground)
            backup.checkCredentialsOnReturn()
            wake.arm()
            refresh(force = true)
        } else {
            records.stopWaiting()
            wake.disarm()
            sync.hint(Hint.Background)
            browser.background()
            runCatching { session.suspend() }
            scope.launch { wake.schedule() }
        }
    }

    /** One WorkManager opportunity out of front: Core reads what is due when
     * [network] allows (LMS deadlines and assignment states over the token,
     * reference files) and runs its local work, within [budgetSeconds], then
     * suspends again unless the app came to the front. A stopped worker ends
     * it early. */
    suspend fun backgroundWake(network: Boolean, budgetSeconds: UInt, systemChange: Boolean) {
        start()
        val session = core.session ?: return
        if (systemChange) {
            runCatching { session.refreshWidgets() }
            resyncNotifications()
        }
        currentCoroutineContext().ensureActive()
        val id = UUID.randomUUID().toString()
        val operation = runCatching { session.beginBackgroundOpportunity(id, budgetSeconds, network) }
            .getOrNull() ?: return
        try {
            operation.awaitResult()
        } catch (error: CancellationException) {
            runCatching { session.endBackgroundOpportunity(id) }
            runCatching { operation.cancel() }
            throw error
        } catch (error: Exception) {
            Log.w("isct", "background opportunity", error)
        }
        refresh(force = true)?.join()
        wake.read()
        wake.schedule()
    }

    /** Reports a change in the system's reminder settings. */
    fun resyncNotifications() {
        runCatching { core.session?.refreshReminderPort() }
    }

    /** What a widget's link opens; null when Core does not know it. */
    suspend fun widgetRoute(url: String): WidgetRoute? = core.peek { it.widgetRoute(url) }

    /** Signs in on the campus Wi-Fi; [ask] shows the system's own screens. */
    internal suspend fun <T> onCampusWifi(signIn: suspend (Session) -> T): T = core.call(signIn)

    // Reset

    /** What [request] would remove now. */
    suspend fun resetPreview(request: ResetRequest): ResetSummary = core.call { it.resetPreview(request) }

    /** One reset includes the optional cloud pull. The page can be recreated
     * during either step, so it only observes this process-owned operation. */
    internal val reset = DeviceReset(scope, notices, ::clearDevice, backup::restoreAfterReset)

    private suspend fun clearDevice(request: ResetRequest) {
        try {
            core.call { it.reset(request) }
        } finally {
            if (request == ResetRequest.Everything) backup.credentialsChanged()
            timetable.clear()
        }
        accounts.refresh()
        sync.read()
        backup.refresh()
    }
}
