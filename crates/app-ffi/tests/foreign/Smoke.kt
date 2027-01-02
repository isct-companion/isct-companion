package app.isctcompanion.core
import java.io.File
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking

class MemoryVault : NativeVault {
    private val values = mutableMapOf<String,String>()
    private var failStore = false
    @Synchronized fun failNextStore() { failStore = true }
    @Synchronized override fun load(account:String):String? = values[account]
    @Synchronized override fun store(account:String,secret:String) {
        if(failStore) { failStore=false; throw IllegalStateException("native-vault-fixture") }
        values[account]=secret
    }
    @Synchronized override fun delete(account:String) { values.remove(account) }
}
object NoBrowser : NativeBrowserOpener {
    override suspend fun openUrl(url:String) = throw IllegalStateException("no browser here")
}
object NoTokens : NativeDriveTokens {
    override suspend fun accessToken(scope:String,interactive:Boolean):String = throw IllegalStateException("no account here")
    override fun signOut() {}
}
// A JVM has no WebView. Observe the commands at the native boundary before
// the UI thread would enqueue them, without loading any school pages.
private class BrowserHistory : NativeBrowser {
    lateinit var events: BrowserEvents
    lateinit var current: BrowserId
    val steps = java.util.concurrent.ConcurrentLinkedQueue<BrowserAction>()
    override fun attach(events: BrowserEvents) { this.events = events }
    override fun ensure(browser: BrowserId, initialUrl: String) { current = browser }
    override fun dispatch(command: BrowserCommand) {
        if (command.action == BrowserAction.GoBack || command.action == BrowserAction.GoForward) {
            steps.add(command.action)
        }
    }
    override fun present(front: SchoolWebSurface?) {}
    override fun ensureApart(browser: BrowserId, initialUrl: String, over: List<SchoolSite>) {}
    override suspend fun apartCookies(browser: BrowserId) = emptyList<WebCookieRead>()
    override fun dispose(browser: BrowserId) {}
    override fun cover(browser: BrowserId, covered: Boolean) {}
    override fun setLook(scripts: List<String>) {}
    override fun shutdown() {}
}

fun main(args:Array<String>) = runBlocking {
    val directory=if(args.isNotEmpty())File(args[0]) else File(System.getProperty("java.io.tmpdir"),"isct-kotlin-${System.nanoTime()}")
    val config=SessionConfig(File(directory,"data").absolutePath,File(directory,"files").absolutePath,"1.0.0",SyncNetwork.OFFLINE,false,listOf(),listOf(),null)
    val vault=MemoryVault()
    val browser = BrowserHistory()
    val session=Session.open(config,vault,browser,null,PlatformPorts.Android(NoBrowser,NoTokens))
    val logs=exportApplicationLogs("smoke")
    check(logs.startsWith("smoke\n") && logs.contains("Application started")) { "Opening a session must install Core's logger" }
    val credentials=SchoolCredentials("fixture","not-a-real-password","","A".repeat(70))
    vault.failNextStore()
    // A vault callback that throws leaves the sign-out unfinished and the
    // account closed; signing out again redoes every step.
    try {session.deleteCredentials(SchoolAuthProfile.TOKYO_TECH);error("Missing sign-out-incomplete")}
    catch(e:SdkException) { check(e.sdkCode==ErrorCode.SIGN_OUT_INCOMPLETE) { "Unexpected failure $e" } }
    session.deleteCredentials(SchoolAuthProfile.TOKYO_TECH)
    // The session is offline: connecting sends nothing and saves nothing.
    val offline=session.connectSchool(SchoolAuthProfile.TOKYO_TECH,credentials)
    check(offline is SchoolConnectOutcome.Unreachable) { "An offline connect must not sign in" }
    check(!session.credentialStatus().tokyoTech.saved)
    val stream=session.subscribe()
    val committed=session.commit(WorkspaceIntent.SetStudyProfile(2026,emptyList()))
    check(committed.changes.isNotEmpty())
    try {session.commit(WorkspaceIntent.SetStudyProfile(1999,emptyList()));error("Missing rejection")}
    catch(e:SdkException) { check(e.sdkCode==ErrorCode.INVALID_INPUT) { "Unexpected failure $e" } }
    check(stream.next() is StreamUpdate.Event)
    val queries=listOf(WorkspaceQuery.Today("2026-10-15T09:00:00+09:00"),WorkspaceQuery.TaskView("2026-10-15T09:00:00+09:00"))
    val result=session.scheduleQuery(queries)
    check(result.seq>=committed.seq && result.values.size==2)
    val clockResult=session.scheduleQuery(listOf(WorkspaceQuery.TeachingPeriods))
    val periods=(clockResult.values.single() as WorkspaceQueryResult.TeachingPeriods).v1
    check(periods.size==6 && periods[5].periods.contentEquals(byteArrayOf(11,12)) && periods[5].startTime=="19:05" && periods[5].endTime=="20:45")
    session.exportBackup()
    // Even truncated JSON reaches Core, so the shell can show the localized reason.
    try { session.importBackup("{"); error("Accepted truncated backup") }
    catch (e: SdkException) { check(e.sdkCode == ErrorCode.CLOUD_FORMAT) { "Unexpected failure $e" } }
    if(session.capabilities().ocr) {
        session.prepareScanner()
        try {session.scanMatrix(byteArrayOf(1,2,3)).value();error("Expected invalid image")}
        catch(e:SdkException) { check(e.sdkCode==ErrorCode.MATRIX_UNREADABLE) { "Unexpected failure $e" } }
    } else {
        try {session.scanMatrix(byteArrayOf()).value();error("Expected unavailable")}
        catch(e:SdkException) { check(e.sdkCode==ErrorCode.UNAVAILABLE) { "Unexpected failure $e" } }
    }
    val site = SchoolSite.SYLLABUS
    session.openSchool(site, "history", SchoolWebEntry.Resume)
    browser.events.historyChanged(browser.current, true, true)
    session.backSchool(site)
    session.forwardSchool(site)
    check(browser.steps.toList() == listOf(BrowserAction.GoBack, BrowserAction.GoForward))
    session.leaveSchool("history")
    session.suspend();session.resume()
    // A cancelled coroutine stops waiting at once; Core finishes what it admitted.
    val abandoned=launch(start=CoroutineStart.UNDISPATCHED) { session.commit(WorkspaceIntent.SetStudyProfile(2027,emptyList())) }
    abandoned.cancelAndJoin()
    while((stream.next() as? StreamUpdate.Event)?.event.let { it !is CoreEvent.WorkspaceChanged || it.seq<=committed.seq }) {}
    stream.unsubscribe()
    try {stream.next();error("Expected closed stream")}catch(e:SdkException){ check(e.sdkCode==ErrorCode.STOPPED) { "Unexpected failure $e" } }
    session.shutdown();session.shutdown()
    try {session.commit(WorkspaceIntent.MarkTimetableReviewed);error("Expected closed")}catch(e:SdkException){ check(e.sdkCode==ErrorCode.STOPPED) { "Unexpected failure $e" } }
    session.close();stream.close();browser.events.close();directory.deleteRecursively()
    println("KOTLIN_CORE_SDK_SMOKE_PASSED")
}
