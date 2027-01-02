package app.isctcompanion.core

import app.isctcompanion.shared.screenNow
import app.isctcompanion.shared.waitUntil
import app.isctcompanion.BackgroundWake
import app.isctcompanion.design.t
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.PowerManager
import android.provider.Settings
import android.util.Log
import app.isctcompanion.widgets.WidgetStorage
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import app.isctcompanion.design.Format
import app.isctcompanion.design.Localizer
import java.io.File
import java.time.Instant
import java.time.LocalDate
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** The shell's one owner of the Core session. It renders Core read models,
 * forwards intents and reports lifecycle facts; every decision about what is
 * due, grouped or shown stays in Core. Lives as long as the process, so state
 * survives activity recreation. Every member is used on the main thread. */
class AppModel(internal val context: Context, private val scope: CoroutineScope) {
    /** Newer releases from GitHub, offered on 今日 (`AppUpdater`). */
    val updater = AppUpdater(context)

    sealed interface Status {
        data object Opening : Status
        data object Ready : Status
        data class Failed(val message: String) : Status
    }

    var status: Status by mutableStateOf(Status.Opening)
        private set
    val notices = app.isctcompanion.design.AppNotices()
    var announcements: AnnouncementsView? by mutableStateOf(null)
        private set
    var today: TodayView? by mutableStateOf(null)
        private set
    var board: AssignmentBoard? by mutableStateOf(null)
        private set
    var currentTerm: String? by mutableStateOf(null)
        private set
    var allTerms: List<String> by mutableStateOf(emptyList())
        private set
    var periods: List<TeachingPeriod> by mutableStateOf(emptyList())
        private set
    /** Course id → Core's display colour, identical on every surface. */
    var colors: Map<String, String> by mutableStateOf(emptyMap())
        private set
    /** Core has reminders for this device but it may not post them. */
    var notificationsBlocked: Boolean by mutableStateOf(false)
        private set
    private var shownPreferences by mutableStateOf<Preferences?>(null)
    /** The settings the screens show, typed (`WorkspaceQuery.Preferences`). */
    var preferences: Preferences?
        get() = shownPreferences
        private set(value) {
            shownPreferences = value
            Localizer.use(value?.locale.orEmpty())
        }
    var credentials: SchoolCredentialStatus? by mutableStateOf(null)
        private set
    /** Core's school session per account: state, problem, retry time and
     * maintenance, rendered as they are. */
    private var schoolSession: SchoolSessionSnapshot? by mutableStateOf(null)
    val sessions: SchoolSessionProfiles?
        get() = schoolSession?.profiles
    /** Core's sync planner: its runs and sources, rendered as they are. */
    var syncSnapshot: SyncSnapshot? by mutableStateOf(null)
        private set

    /** One source in Core's sync snapshot (`lms`, `kyomu`, `references`, `catalog`). */
    fun syncSource(source: SyncSource): SourceView? = syncSnapshot?.sources?.firstOrNull { it.source == source }

    /** Undo for the last change that offers one (a hide, a lesson change). */
    var undo: UndoAction? by mutableStateOf(null)
        private set
    /** Why the records most pages show (`today`, `board`, …) could not be read
     * again; they keep what they had. */
    var readFailure: String? by mutableStateOf(null)
        private set
    /** Cells read so far by a running Matrix scan, from Core's `ocr-progress`. */
    var ocrProgress: Int by mutableStateOf(0)
        private set
    private var ocrOperation: ULong? = null
    /** The ScienceTokyoExam account and its upload, as Core's `exam-account`
     * events and `Account` answers report it; null until the page reads it. */
    var examAccount: ExamAccount? by mutableStateOf(null)
        private set
    /** Bumped whenever a commit may have changed what a screen shows. Open
     * screens then ask [answer], which reads Core again only when a commit
     * touched what that screen read. */
    var contentRevision: Int by mutableIntStateOf(0)
        private set

    val browser = SchoolBrowserHost(context)
    /** Google Drive sign-in; the activity in front attaches its consent screen. */
    val drive = DriveTokens(context)
    val web = WebRouter(browser, scope, context, notices::show)
    internal var session: Session? = null
        private set
    internal val backup = CloudBackup(
        clockWarning = { notices.show(t("settings.backup.clockSkew")) },
        session = { session },
        refreshWorkspace = { refresh() },
    )
    private val dashboardReads = ScheduleReads()
    internal val timetableWeeks = TimetableWeeks()
    private val sessionMarks = Mutex()
    private var boundaryJob: Job? = null
    /** The one timer for Core's next deadline (`WakeDirective`). */
    private var deadlineJob: Job? = null
    private var directive: WakeDirective? = null
    /** Core's digests of the dashboard's views as shown, by query. */
    private var dashboardHashes: List<String> = emptyList()
    /** Core's answers to the screens' queries, until Core says what they read
     * changed (`approach/frontend-query-cache`, as the desktop's query
     * cache): a screen asks again only when one of its own reads moved. */
    private val answers = mutableMapOf<String, Answer>()
    private val opening = Mutex()
    private var networkState = SyncNetwork.UNKNOWN

    /** First launch: no school account configured yet. */
    val needsAccount: Boolean
        get() = credentials?.let {
            it.science.availability == CredentialAvailability.NOT_CONFIGURED &&
                it.tokyoTech.availability == CredentialAvailability.NOT_CONFIGURED
        } ?: false

    // Lifecycle

    /** Whether the session was opened running rather than suspended. */
    private var openedInFront = false

    /** Opens the session once for the activity, background work or printing,
     * and again after a failed start (the Retry of the failure screen).
     * Other system entry points can run without loading the SDK. */
    suspend fun start() = opening.withLock {
        if (status == Status.Ready) return@withLock
        status = Status.Opening
        try {
            // A retry after a failure past this point keeps the open session.
            val session = session ?: openSession()
            refresh()
            refreshAccounts()
            readSync()
            backup.refresh()
            status = Status.Ready
            watchNetwork()
            watchPowerSaver()
            // WorkManager can start the process with no activity in front.
            val foreground = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
            hint(if (foreground) Hint.Foreground else Hint.Background)
            runCatching { session.wakeDirective() }.onSuccess(::applyDirective)
            if (foreground && !openedInFront) runCatching { session.resume() }
            if (!foreground && openedInFront) runCatching { session.suspend() }
            session.startAppUpdates()
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            status = Status.Failed(describe(error))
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
        val data = File(context.filesDir, "core").apply { mkdirs() }
        val files = File(context.filesDir, "files").apply { mkdirs() }
        // Google Drive is Android's provider; Core reads whether it was
        // connected and owns every Drive request.
        val inFront = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        openedInFront = inFront
        val config = SessionConfig(
            dataDirectory = data.absolutePath, filesDirectory = files.absolutePath,
            appVersion = context.packageManager.getPackageInfo(context.packageName, 0).versionName.orEmpty(),
            initialNetwork = SyncNetwork.UNKNOWN, startSuspended = !inFront, cloudProviders = listOf(CloudProvider.GOOGLE_DRIVE),
            authorizedCloudProviders = emptyList(),
            // The name the person gave the phone in Settings › About phone.
            deviceName = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME),
        )
        val session = Session.open(
            config, KeystoreVault(context), browser, WebCookieSeed(),
            PlatformPorts.Android(ExamBrowserOpener(context), drive),
        )
        session.attachWidgets(WidgetStorage(context))
        session.attachOwnerCheck(OwnerCheck(context))
        val model = java.lang.ref.WeakReference(this)
        session.attachReminderPort(NotificationScheduler(context) { needed ->
            model.get()?.notificationsBlocked = needed
        })
        this.session = session
        val stream = session.subscribe()
        scope.launch { listen(stream) }
        // The web screen reads page snapshots only once events stream.
        web.session = session
        return session
    }

    suspend fun widgetRoute(url: String): WidgetRoute? {
        val session = session ?: return null
        return try {
            session.widgetRoute(url)
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            Log.w("isct", "widget link", error)
            null
        }
    }

    fun foreground(active: Boolean) {
        val session = session ?: return
        if (active) {
            runCatching { session.resume() }
            hint(Hint.Foreground)
            armDeadline()
            scheduleRefresh(force = true)
        } else {
            boundaryJob?.cancel()
            deadlineJob?.cancel()
            deadlineJob = null
            hint(Hint.Background)
            browser.background()
            runCatching { session.suspend() }
            scope.launch { BackgroundWake.schedule(context, directive) }
        }
    }

    /** Whether a print would go through now: Core verifies the student ID and
     * tries the printer. `null` when there is no session or the check itself
     * failed. */
    suspend fun campusPrinterState(): CampusPrinterState? {
        start()
        val session = session ?: return null
        return runCatching {
            withContext(Dispatchers.IO) { session.campusPrinterState() }
        }.getOrNull()
    }

    /** One WorkManager opportunity out of front: Core reads what is due when
     * [network] allows (LMS deadlines and assignment states over the token,
     * reference files) and runs its local work, within [budgetSeconds], then
     * suspends again unless the app came to the front. A stopped worker ends
     * it early. */
    suspend fun backgroundWake(network: Boolean, budgetSeconds: UInt, systemChange: Boolean) {
        start()
        val session = session ?: return
        if (systemChange) {
            runCatching { session.refreshWidgets() }
            resyncNotifications()
        }
        val id = java.util.UUID.randomUUID().toString()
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
        refresh()
        runCatching { session.wakeDirective() }.onSuccess(::applyDirective)
        BackgroundWake.schedule(context, directive)
    }

    /** A lifecycle fact, opened view or refresh request for Core's sync
     * planner, which decides what is due. Never waits. */
    fun hint(hint: Hint) {
        runCatching { session?.syncHint(hint) }
    }

    /** The view now on screen, so Core reads what it shows first. */
    fun open(view: SyncView) = hint(Hint.Open(view))

    fun refresh(target: SyncScope) = hint(Hint.Refresh(target))

    fun retrySync(plan: RetryPlan) = plan.scopes.forEach(::refresh)

    /** Takes Core's directive, unless an older one; the in-front timer and
     * the WorkManager requests follow it. */
    private fun applyDirective(next: WakeDirective) {
        val current = directive
        if (current != null && current.revision >= next.revision) return
        directive = next
        val foreground = ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        if (foreground) armDeadline() else scope.launch { BackgroundWake.schedule(context, next) }
    }

    /** One job sleeps until the directive's deadline and tells Core; the next
     * directive arms it again. Only in front: out of front WorkManager gives
     * Core its opportunities. */
    private fun armDeadline() {
        deadlineJob?.cancel()
        deadlineJob = null
        val session = session ?: return
        val directive = directive ?: return
        val at = directive.at ?: return
        deadlineJob = scope.launch {
            while (true) {
                val wait = wakeDelayMs(at)
                if (wait == 0L) break
                delay(wait)
            }
            runCatching { session.deadlineReached(directive.revision) }
        }
    }

    private fun watchNetwork() {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return
        val update = { state: SyncNetwork ->
            scope.launch {
                if (networkState != state) {
                    networkState = state
                    hint(Hint.Network(state))
                }
            }
        }
        manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
                update(
                    when {
                        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> SyncNetwork.WIFI
                        capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> SyncNetwork.CELLULAR
                        else -> SyncNetwork.UNKNOWN
                    },
                )
            }

            override fun onLost(network: Network) {
                update(SyncNetwork.OFFLINE)
            }
        })
    }

    /** Battery saver is a fact Core's planner weighs; the shell only reports it. */
    private fun watchPowerSaver() {
        val power = context.getSystemService(PowerManager::class.java) ?: return
        hint(Hint.PowerSaver(power.isPowerSaveMode))
        // A system broadcast still reaches a non-exported receiver.
        context.registerReceiver(
            object : BroadcastReceiver() {
                override fun onReceive(context: Context, intent: Intent) {
                    hint(Hint.PowerSaver(power.isPowerSaveMode))
                }
            },
            IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED),
            Context.RECEIVER_NOT_EXPORTED,
        )
    }

    private suspend fun listen(stream: Subscription) {
        while (true) {
            val update = try {
                stream.next()
            } catch (error: Exception) {
                return
            }
            when (update) {
                is StreamUpdate.Event -> when (val event = update.event) {
                    is CoreEvent.SyncSnapshot -> apply(event.snapshot)
                    is CoreEvent.SchoolSession -> {
                        applySchool(event.snapshot)
                        refreshCredentials()
                    }
                    is CoreEvent.CloudSyncState -> backup.refresh()
                    is CoreEvent.WakeDirective -> applyDirective(event.directive)
                    is CoreEvent.ExamAccount -> examAccount = event.account
                    is CoreEvent.AppUpdate -> updater.apply(event.update)
                    is CoreEvent.OcrProgress ->
                        if (event.operationId == ocrOperation) ocrProgress = event.completed.toInt()
                    is CoreEvent.SchoolWebPage -> web.adopt(event.page)
                    is CoreEvent.SchoolWebNotice -> web.show(event.notice, event.site)
                    // No screen here lists finder results; the catalog
                    // changes once per department while it downloads.
                    is CoreEvent.SchoolIngest, is CoreEvent.SchoolDownload, is CoreEvent.CatalogChanged -> Unit
                    is CoreEvent.WorkspaceChanged -> scheduleRefresh()
                }
                is StreamUpdate.SnapshotRequired -> {
                    runCatching { session?.refreshWidgets() }
                    scheduleRefresh(force = true)
                    session?.let { runCatching { it.wakeDirective() }.onSuccess(::applyDirective) }
                    session?.let { runCatching { it.appUpdate() }.onSuccess(updater::apply) }
                    web.refreshPages()
                    refreshAccounts()
                    readSync()
                    // Only once the past-exams page read it; events carry it after.
                    if (examAccount != null) scope.launch { runCatching { examShare(ExamAction.Account) } }
                }
            }
        }
    }

    private fun scheduleRefresh(force: Boolean = false): Job? {
        val session = session ?: return null
        contentRevision += 1
        if (force) {
            answers.clear()
            dashboardReads.invalidate()
            timetableWeeks.invalidate()
        } else {
            timetableWeeks.invalidateIfChanged(session)
        }
        return dashboardReads.refresh(scope, session, { readDashboard(session, it) }, { readFailure = describe(it) })
    }

    suspend fun refresh() { scheduleRefresh(force = true)?.join() }

    private suspend fun readDashboard(session: Session, generation: Long) {
        val instant = screenNow()
        val now = instant.toString()
        val queries = listOf(
            WorkspaceQuery.Preferences, WorkspaceQuery.Today(now),
            WorkspaceQuery.AssignmentBoard(now, null), WorkspaceQuery.TeachingPeriods, WorkspaceQuery.Announcements,
        )
        val result = session.scheduleQuery(queries)
        val overview = try {
            session.scheduleQuery(listOf(WorkspaceQuery.WorkspaceOverview("")))
        } catch (e: SdkException) {
            // A new install may have no term for an overview yet.
            null
        }
        val snapshot = if (overview == null) result else result.copy(reads = (result.reads + overview.reads).distinct())
        val boundary = result.values.filterIsInstance<WorkspaceQueryResult.Today>().firstOrNull()?.v1?.nextBoundary
        if (Format.date(boundary)?.let { !it.isAfter(screenNow()) } == true) return
        if (!dashboardReads.accept(snapshot, generation, session)) return
        // Publish every view and its revision before the next suspension. A
        // view whose digest Core reports unchanged is not set again.
        result.values.forEachIndexed { index, value ->
            if (dashboardHashes.getOrNull(index) == result.hashes[index]) return@forEachIndexed
            when (value) {
                is WorkspaceQueryResult.Preferences -> preferences = value.v1
                is WorkspaceQueryResult.Today -> today = value.v1
                is WorkspaceQueryResult.AssignmentBoard -> board = value.v1
                is WorkspaceQueryResult.TeachingPeriods -> periods = value.v1
                is WorkspaceQueryResult.Announcements -> announcements = value.v1
                else -> Unit
            }
        }
        dashboardHashes = result.hashes.take(result.values.size)
        readFailure = null
        (overview?.values?.firstOrNull() as? WorkspaceQueryResult.WorkspaceOverview)?.v1?.let { view ->
            colors = view.colors
            currentTerm = view.currentTerm
            allTerms = view.allTerms
        }
        scheduleBoundary()
    }

    private fun scheduleBoundary() {
        boundaryJob?.cancel()
        if (!ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) return
        val at = Format.date(today?.nextBoundary) ?: return
        boundaryJob = scope.launch {
            waitUntil(at)
            dashboardReads.invalidate()
            scheduleRefresh()?.join()
        }
    }

    internal suspend fun refreshAccounts() {
        val session = session ?: return
        runCatching { session.schoolSession() }
            .getOrNull()?.let(::applySchool)
        refreshCredentials()
    }

    private suspend fun refreshCredentials() {
        val session = session ?: return
        runCatching { session.credentialStatus() }
            .getOrNull()?.let { credentials = it }
    }

    /** Keeps the higher `revision` of Core's `school-session` events and
     * `schoolSession` reads. */
    internal fun applySchool(snapshot: SchoolSessionSnapshot) {
        val current = schoolSession
        if (current != null && snapshot.revision <= current.revision) return
        schoolSession = snapshot
    }

    /** Reads the 70 Matrix cells from one JPEG/PNG, in row order (A1…J1, A2…). */
    suspend fun scanMatrix(image: ByteArray): List<MatrixCell> {
        val session = session ?: return emptyList()
        ocrProgress = 0
        val operation = session.scanMatrix(image)
        val id = operation.id()
        ocrOperation = id
        return try {
            (operation.value() as? OperationResult.Recognitions)?.cells.orEmpty()
        } finally {
            if (ocrOperation == id) ocrOperation = null
        }
    }

    /** On start and after a missed stream; `sync-snapshot` events carry every
     * later one. A read that returns after a newer event does not replace it. */
    private suspend fun readSync() {
        val session = session ?: return
        val snapshot = runCatching { session.syncSnapshot() }
            .getOrNull() ?: return
        apply(snapshot)
    }

    /** A read that started before a newer event must not replace it. */
    private fun apply(snapshot: SyncSnapshot) {
        val shown = syncSnapshot
        if (shown == null || snapshot.generation >= shown.generation) syncSnapshot = snapshot
    }

    /** The Monday the timetable opens on (Core's `TodayView.timetableMonday`):
     * this week's, or the coming week's on a weekend day this week does not
     * show; this week's until Core has answered. */
    val timetableMonday: LocalDate
        get() = today?.timetableMonday?.let(LocalDate::parse)
            ?: Format.today().with(java.time.temporal.TemporalAdjusters.previousOrSame(java.time.DayOfWeek.MONDAY))

    /** The week of [monday]; null when a newer read took this one's place. */
    suspend fun week(monday: LocalDate): TimetablePage? =
        withSession { session -> timetableWeeks.week(monday, session) { session.scheduleQuery(listOf(it)) } }

    /** The academic year (April–March) a date belongs to. */
    suspend fun academicYear(date: LocalDate): Int =
        ask<WorkspaceQueryResult.AcademicYears>(WorkspaceQuery.AcademicYears(Format.civil(date), 0)).v1.currentYear

    /** Every week of an academic year with its quarter, for the week picker. */
    suspend fun timetableYear(year: Int): TimetableYear =
        held<WorkspaceQueryResult.TimetableYear>("timetableYear/$year", WorkspaceQuery.TimetableYear(year)).v1

    /** A course's page as of now: exams already over are left out. */
    suspend fun courseDetail(id: String): CourseDetail =
        held<WorkspaceQueryResult.CourseDetail>("courseDetail/$id", WorkspaceQuery.CourseDetail(id, Format.timestamp(screenNow()))).v1

    /** A course's LMS content lesson by lesson; null once the course is gone. */
    suspend fun courseContent(id: String): CourseContent? =
        held<WorkspaceQueryResult.CourseContent>("courseContent/$id", WorkspaceQuery.CourseContent(id, Format.timestamp(screenNow()))).v1

    /** The class-days editor's preview: the course's class days as `draft`
     * would leave them, numbered, without writing (Core's `ClassDays`). With
     * `edit`, Core makes that change first and the view carries the next draft. */
    suspend fun classDays(courseId: String, draft: ClassDayDraft, edit: ClassDayEdit? = null): ClassDaysView =
        ask<WorkspaceQueryResult.ClassDays>(WorkspaceQuery.ClassDays(courseId, Format.timestamp(screenNow()), draft, edit)).v1 ?: throw courseGone()

    /** One assignment with its LMS text and files, for the in-app page; null
     * once it is gone. */
    suspend fun assignmentDetail(id: String): AssignmentDetail? =
        held<WorkspaceQueryResult.AssignmentDetail>("assignmentDetail/$id", WorkspaceQuery.AssignmentDetail(id)).v1

    /** A deadline's countdown as of now; null when it cannot be had, and the
     * chip keeps what it shows until its list is read again. */
    suspend fun deadlineDisplay(at: String): TaskDeadlineView? = try {
        ask<WorkspaceQueryResult.DeadlineDisplay>(WorkspaceQuery.DeadlineDisplay(at, screenNow().toString())).v1
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Log.w("isct", "deadline display", error)
        null
    }

    suspend fun board(term: String): AssignmentBoard =
        held<WorkspaceQueryResult.AssignmentBoard>("board/$term", WorkspaceQuery.AssignmentBoard(screenNow().toString(), term)).v1

    /** The quarter's courses as Core lists them for the course list. */
    suspend fun lectureList(term: String): LectureList =
        held<WorkspaceQueryResult.LectureList>("lectureList/$term", WorkspaceQuery.LectureList(term, Format.timestamp(screenNow()))).v1

    suspend fun examShare(action: ExamAction): ExamAnswer {
        val answer = try {
            withSession { it.examShare(action) }
        } finally {
            // A connect's browser sign-in is over, whichever way it ended.
            if (action is ExamAction.Connect) SignInService.stop(context)
        }
        if (answer is ExamAnswer.Account) examAccount = answer.v1
        return answer
    }

    suspend fun examCourses(): ExamCourseList =
        held<WorkspaceQueryResult.ExamCourses>("examCourses", WorkspaceQuery.ExamCourses).v1

    /** The last axis Core gave, so a timetable draws its rows at once. */
    var lastTimetableAxis: TimetableAxis? = null

    /** A quarter as an iCalendar file, written by Core as the desktop's export. */
    suspend fun quarterIcs(term: String, scope: CalendarExportScope): String =
        ask<WorkspaceQueryResult.QuarterIcs>(WorkspaceQuery.QuarterIcs(term, scope, Format.timestamp(screenNow()))).v1

    /** What an item or link of the course `courseId` opens as; a file is
     * downloaded (or reused) through the signed-in LMS session. */
    suspend fun openMaterial(courseId: String, source: String): Material =
        withSession { it.openMaterial(courseId, source, true, false, null) }

    /** A picture in the course's text, from the course folder or downloaded
     * within Core's automatic download limit. */
    suspend fun loadPicture(courseId: String, source: String): Material =
        withSession { it.loadPicture(courseId, source) }

    suspend fun checkForUpdate() {
        val session = session ?: return
        updater.check(session)
    }

    /** "Later": Core stops offering [version] until the next launch. */
    fun setUpdateAside(version: String) {
        updater.answered(version)
        session?.let { runCatching { it.setAppUpdateAside(version) } }
    }

    suspend fun departments(): List<DepartmentView> =
        held<WorkspaceQueryResult.Departments>("departments", WorkspaceQuery.Departments).v1

    private fun courseGone() = sdkFailure(ErrorCode.CONFLICT, "The course is no longer there.")

    /** Calls Core; a session not opened or already closed is a failure like any other. */
    private suspend fun <T> withSession(call: suspend (Session) -> T): T = call(session ?: throw sessionClosed())

    /** Core's answer to one query, read each time. */
    private suspend inline fun <reified A : WorkspaceQueryResult> ask(query: WorkspaceQuery): A =
        withSession { it.scheduleQuery(listOf(query)) }.values.single() as A

    /** [query]'s answer, kept under [key] until Core says it changed. */
    private suspend inline fun <reified A : WorkspaceQueryResult> held(key: String, query: WorkspaceQuery): A =
        heldAnswer(key, query) as A

    /** One of Core's answers a screen holds (`answers`). [validUntil]: when it
     * changes with time alone (Core's `validUntil`). */
    private class Answer(
        val value: WorkspaceQueryResult,
        val reads: List<WorkspaceChange>,
        val seq: ULong,
        val hash: String,
        val validUntil: Instant?,
    )

    /** [query]'s answer: the one held under [key] while no commit since it
     * was read touched what it read and its time has not come, else Core's;
     * an answer whose digest is unchanged keeps the held value. [key] leaves
     * out the moment a query carries; a forced refresh (a boundary, the app
     * coming back) empties the answers. */
    private suspend fun heldAnswer(key: String, query: WorkspaceQuery): WorkspaceQueryResult = withSession { session ->
        val held = answers[key]
        if (held != null &&
            held.validUntil?.isAfter(screenNow()) != false &&
            session.readVersion(held.reads) <= held.seq
        ) {
            return@withSession held.value
        }

        val snapshot = session.scheduleQuery(listOf(query))
        val value = snapshot.values.single()
        val hash = snapshot.hashes.single()
        val shown = if (held?.hash == hash) held.value else value
        answers[key] = Answer(shown, snapshot.reads, snapshot.seq, hash, snapshot.validUntil?.let(Format::date))
        shown
    }

    /** Closes a closable alert on this device; Core keeps it closed. */
    fun dismissAnnouncement(id: String) = change(WorkspaceIntent.DismissAnnouncement(id))

    // Intents

    // Every status change offers Undo, which commits the opposite change.
    fun setHidden(item: DeadlineItem, hidden: Boolean) = change(
        mark(item, hidden = hidden),
        UndoAction(t(if (hidden) "app.hidTitle" else "app.shownTitle", "title" to item.title), mark(item, hidden = !hidden)),
    )

    fun setPinned(item: DeadlineItem, pinned: Boolean) = change(
        mark(item, pinned = pinned),
        UndoAction(t(if (pinned) "app.pinnedTitle" else "app.unpinnedTitle", "title" to item.title), mark(item, pinned = !pinned)),
    )

    /** For work the LMS never hears of, such as a report handed in on paper. */
    fun setDone(item: DeadlineItem, done: Boolean) = change(
        mark(item, done = done),
        UndoAction(t(if (done) "app.markedDoneTitle" else "app.markedNotDoneTitle", "title" to item.title), mark(item, done = !done)),
    )

    private fun mark(item: DeadlineItem, hidden: Boolean? = null, pinned: Boolean? = null, done: Boolean? = null) =
        WorkspaceIntent.SetAssignmentMark(item.assignmentId, hidden, pinned, done)

    /** Undo: commits the intent that puts back what the change replaced. */
    fun applyUndo(operation: UndoAction) {
        if (undo != operation) return
        undo = null
        change(operation.intent)
    }

    fun dismissUndo(operation: UndoAction) {
        if (undo == operation) undo = null
    }

    /** Retry on [readFailure]. */
    fun retryRead() {
        readFailure = null
        scope.launch { refresh() }
    }

    /** Opening an item of 今日's 新着: Core stops listing it until it changes. */
    fun markRecentSeen(list: RecentKind, id: String) = change(WorkspaceIntent.MarkRecentSeen(list, id))

    /** 新着's read all: Core stops listing everything new now, past the few it
     * shows too. */
    fun markAllRecentSeen() = change(WorkspaceIntent.MarkAllRecentSeen)

    /** Marks one session (`Occurrence.key`); `CLASS` is a plain class, and
     * Core clears the mark when that is the default.
     * The commit names `calendar`, which re-queries the week. */
    fun markSession(key: String, mark: SessionMark): Deferred<Boolean> = scope.async {
        // Marks commit one at a time, in the order they were tapped. Undo
        // puts back the record exactly as Core found it.
        sessionMarks.withLock {
            change(
                WorkspaceIntent.MarkSession(key, mark),
                UndoAction(t(sessionMarkedText(mark)), WorkspaceIntent.UndoMarkSession(key)),
            ).await()
        }
    }

    /** The form for a class's room (Core's `ClassRoom`), where
     * `Occurrence.roomEditable` offers it. */
    suspend fun classRoom(key: String): ClassRoom =
        ask<WorkspaceQueryResult.ClassRoom>(WorkspaceQuery.ClassRoom(key)).v1

    /** Sets it for the classes [scope] names. */
    suspend fun setClassRoom(key: String, room: String, scope: RoomScope) =
        save(WorkspaceIntent.SetClassRoom(key, room, scope, null))

    private fun sessionMarkedText(mark: SessionMark) = when (mark) {
        SessionMark.EXAM -> "app.markedExam"
        SessionMark.QUIZ -> "app.markedQuiz"
        SessionMark.CANCELLED -> "app.markedCancelled"
        SessionMark.CLASS -> "app.markedClass"
    }

    /** What a search inside the course finds (Core's `CourseSearch`). Asked
     * fresh each time: an answer held under the course alone would be
     * another query's. */
    suspend fun courseSearch(id: String, query: String): CourseSearch =
        ask<WorkspaceQueryResult.CourseSearch>(WorkspaceQuery.CourseSearch(id, query)).v1 ?: throw courseGone()

    /** Whether a weekly event's form can be saved, as saving judges it
     * (Core's `EventCheck`). */
    suspend fun eventCheck(title: String, days: List<Int>, startTime: String, endTime: String): EventCheck =
        ask<WorkspaceQueryResult.EventCheck>(WorkspaceQuery.EventCheck(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, null)).v1

    /** What a new weekly event starts as (Core's `NewEventDraft`): the
     * weekday and quarter of [day], at [periods]. */
    suspend fun newEventDraft(day: LocalDate, periods: ByteArray): NewEventDraft =
        ask<WorkspaceQueryResult.NewEventDraft>(WorkspaceQuery.NewEventDraft(Format.civil(day), null, periods)).v1

    /** A stored weekly event as its form opens on it (Core's `EventDraft`). */
    suspend fun eventDraft(id: String): EventDraft =
        ask<WorkspaceQueryResult.EventDraft>(WorkspaceQuery.EventDraft(id)).v1

    /** Saves a weekly event to [termId] (`WorkspaceIntent.SaveEvent`), as the
     * desktop's event editor does: a new one, to which Core gives a colour,
     * or with [editing] the stored one its form opened on, keeping [color]. */
    suspend fun saveEvent(
        termId: String, title: String, room: String, days: List<Int>, startTime: String, endTime: String,
        color: String?, editing: EditedRow?,
    ) {
        val draft = EventFields(title, days.map { it.toByte() }.toByteArray(), startTime, endTime, room, color)
        save(WorkspaceIntent.SaveEvent(draft, termId, editing))
    }

    /** Deletes the stored weekly event its form opened on. */
    suspend fun deleteEvent(editing: EditedRow) = save(WorkspaceIntent.DeleteEvent(editing))

    /** What a control without a form asks for: it goes on when the page that
     * asked is left (a pin or hide takes its own row out of the list), and a
     * failure shows over whichever page is open. Whether Core took it. */
    internal fun change(intent: WorkspaceIntent, undoing: UndoAction? = null): Deferred<Boolean> = scope.async {
        notices.attempt {
            commit(intent)
            if (undoing != null) undo = undoing
        }
    }

    /** What a form saves: it goes on when the form is left, and a failure is
     * the form's to show. */
    internal suspend fun save(intent: WorkspaceIntent, undoing: UndoAction? = null) {
        val saving = scope.async {
            commit(intent)
            if (undoing != null) undo = undoing
        }
        try {
            saving.await()
        } catch (left: CancellationException) {
            // Nobody is there to show a failure any more.
            scope.launch { notices.attempt { saving.await() } }
            throw left
        }
    }

    /** Commits one intent, then re-reads; after a failure too, since another
     * device may have changed the row the screen showed. */
    private suspend fun commit(intent: WorkspaceIntent) {
        try {
            withSession { it.commit(intent) }
        } catch (error: Exception) {
            refresh()
            throw error
        }
        scheduleRefresh()?.join()
    }

    /** The study profile as the workspace stores it (`academicProfile`). */
    data class StudyProfile(val admissionYear: Int?, val enrollments: List<StudyEnrollment>)

    suspend fun studyProfile(): StudyProfile {
        val view = held<WorkspaceQueryResult.StudyProfile>("studyProfile", WorkspaceQuery.StudyProfile).v1
        return StudyProfile(view.admissionYear, view.studyEnrollments)
    }

    /** Saves the cohort and degree history through the desktop's intent;
     * throws when Core did not take it. */
    suspend fun setStudyProfile(profile: StudyProfile) =
        save(WorkspaceIntent.SetStudyProfile(profile.admissionYear, profile.enrollments))

    /** Pull to refresh: Core's planner decides what to read, and the sync
     * snapshot shows it. */
    fun refreshFromSchool() {
        refresh(SyncScope.Everything)
    }

    /** Changes settings the screens show (`WorkspaceIntent.SetPreferences`);
     * each names only its own field, so writes need no ordering. */
    fun setPreferences(changes: List<Preference>) = change(WorkspaceIntent.SetPreferences(changes))

    fun setPreference(change: Preference) = setPreferences(listOf(change))

    /** Reports a change in the system's reminder settings. */
    fun resyncNotifications() {
        runCatching { session?.refreshReminderPort() }
    }



    /** Settings → Reset: what `request` would remove now. */
    suspend fun resetPreview(request: ResetRequest): ResetSummary = withSession { it.resetPreview(request) }

    /** Clears what `request` names. Core decides what each scope removes and
     * announces the change, which re-reads every screen. */
    suspend fun reset(request: ResetRequest) {
        val session = session ?: return
        try {
            session.reset(request)
        } finally {
            timetableWeeks.invalidate(discard = true)
            lastTimetableAxis = null
        }
        refreshAccounts()
        readSync()
        backup.refresh()
    }

    companion object {
        fun sessionText(session: SchoolProfileSession): String = signInText(session.presentation)

        fun signInText(presentation: SignInPresentation): String =
            listOfNotNull(stateText(presentation), reasonText(presentation)).joinToString(" · ")

        fun stateText(presentation: SignInPresentation): String =
            Format.waits(presentation.stateKey, presentation.time)

        fun reasonText(presentation: SignInPresentation): String? =
            presentation.reasonKey?.let { Format.waits(it, presentation.time) }

        /** Retry while nobody may sign in: greyed out, saying when it works. */
        fun retryWaitText(presentation: SignInPresentation): String? =
            if (presentation.retryWaits) Format.waits("schoolSession.retryWhen", presentation.time) else null

        /** An account's site under maintenance (LMS for Science Tokyo,
         * 教務Web for Tokyo Tech), with the school's notice. */
        fun maintenanceText(profile: SchoolAuthProfile, maintenance: SchoolMaintenance): String {
            val source = t(if (profile == SchoolAuthProfile.SCIENCE) "syncStatus.source.lms" else "syncStatus.source.kyomu")
            return listOfNotNull(t("schoolSession.maintenance", "site" to source), maintenance.notice?.ifBlank { null }).joinToString("\n")
        }

        /** The copy to show for an error: an SDK failure's is its code's. */
        fun describe(error: Throwable): String {
            Log.w("isct", "core error", error)
            return error.sdkFailure?.let(::describe) ?: error.message ?: error.toString()
        }

        fun describe(failure: CoreFailure): String =
            t(errorCopyKey(failure.code), *failure.params.toList().toTypedArray())
    }
}

/** A change the snackbar offers to undo: what it says, and the intent that
 * puts back what the change replaced. */
data class UndoAction(val text: String, val intent: WorkspaceIntent, val id: java.util.UUID = java.util.UUID.randomUUID())

/** What opening Core's campus map page answered. */
sealed interface CampusMapOpening {
    data class Ready(val scene: CampusMapScene) : CampusMapOpening

    /** No map file is stored yet: it comes with the data updates. */
    data object Missing : CampusMapOpening

    data class Failed(val message: String) : CampusMapOpening
}
