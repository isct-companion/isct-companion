package app.isctcompanion.features.pastexams

import app.isctcompanion.design.BackButton
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Clear
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.R
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ExamAccountStatus
import app.isctcompanion.core.ExamAction
import app.isctcompanion.core.ExamAnswer
import app.isctcompanion.core.ExamChoices
import app.isctcompanion.core.ExamDocument
import app.isctcompanion.core.ExamLibrary
import app.isctcompanion.core.ExamOccasion
import app.isctcompanion.core.ExamRequest
import app.isctcompanion.core.ExamRequestCursor
import app.isctcompanion.core.ExamRequestPage
import app.isctcompanion.core.ExamSitePages
import app.isctcompanion.core.ExamSubject
import app.isctcompanion.core.ExamTeacher
import app.isctcompanion.core.ExamUploadPhase
import app.isctcompanion.core.SdkException
import app.isctcompanion.design.Card
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Tag
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.Theme
import app.isctcompanion.design.lookup
import app.isctcompanion.design.t
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private enum class Tab(val key: String) {
    Browse("examShare.browse"),
    Requests("examShare.requests"),
    Library("examShare.library"),
}

/** A destructive step to confirm: [key] titles it, [body] explains it and
 * [confirmKey] names its button with the verb it performs, never a bare OK. */
internal data class Confirmation(
    val key: String,
    val action: ExamAction,
    val confirmKey: String,
    val body: String? = null,
)

/** The API word an enum value stands for (`WRONG_ANSWER` → `wrongAnswer`),
 * which names its label; the API calls `NOT_APPLICABLE` `none`. */
internal val Enum<*>.wire: String
    get() = if (this == ExamOccasion.NOT_APPLICABLE) "none" else name.lowercase().split('_')
        .mapIndexed { index, word -> if (index == 0) word else word.replaceFirstChar(Char::uppercase) }
        .joinToString("")

/** What one past-exams page hands the next across a navigation: Core answers
 * with values, which routes cannot carry. Lost with the process, when each
 * page loads its own again. */
internal object ExamViews {
    /** Requests listed on a board, read by the request page. */
    val requests = mutableMapOf<String, ExamRequest>()

    fun board(page: ExamRequestPage) {
        page.items.forEach { requests[it.id] = it }
    }
}

/** One page's calls into Core; a failure shows on the page. */
@Stable
internal class ExamCalls(private val model: AppModel) {
    private var running by mutableIntStateOf(0)
    val busy: Boolean get() = running > 0
    var connecting by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)

    suspend fun call(action: ExamAction): ExamAnswer? {
        running++
        if (action == ExamAction.Connect) connecting = true
        error = null
        return try {
            model.examShare(action)
        } catch (_: SdkException.Cancelled) {
            null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = AppModel.describe(e)
            null
        } finally {
            if (action == ExamAction.Connect) connecting = false
            running--
        }
    }
}

@Composable
internal fun rememberExamCalls(): ExamCalls {
    val model = LocalModel.current
    return remember(model) { ExamCalls(model) }
}

/** Core's form choices and limits, asked for each time a form opens (Core
 * caches them for a few minutes); null when the service could not give
 * them, the failure shown on the page, so the next open asks again. */
internal suspend fun ExamCalls.choices(): ExamChoices? = (call(ExamAction.Choices) as? ExamAnswer.Choices)?.v1

/** The website's pages, read once per page without the network. */
@Composable
internal fun rememberExamSite(calls: ExamCalls): State<ExamSitePages?> {
    val model = LocalModel.current
    return produceState<ExamSitePages?>(null) {
        value = try {
            (model.examShare(ExamAction.Site) as? ExamAnswer.Site)?.v1
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: Exception) {
            calls.error = AppModel.describe(failure)
            null
        }
    }
}

/** An exam page: a [TabPage] whose failure banner leads its content, under
 * the bar, and stays until dismissed or tried again. */
@Composable
internal fun ExamPage(
    calls: ExamCalls,
    title: String,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    onRefresh: (suspend () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val account = LocalModel.current.examAccount
    val problem = calls.error?.takeIf { account?.status != ExamAccountStatus.UNSUPPORTED }
    TabPage(title, navigationIcon, actions, onRefresh) {
        Column(Modifier.fillMaxSize()) {
            problem?.let {
                NoticeBanner(Theme.colors.dangerSoft, Modifier.padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                    Text(it, color = Theme.colors.danger)
                    TextButton(onClick = { calls.error = null }) { Text(t("common.close")) }
                }
            }
            Box(Modifier.weight(1f)) { content() }
        }
    }
}

/**
 * ScienceTokyoExam: this quarter's courses (or a search), requests and the
 * person's own documents, each a list that opens its course, request or
 * document as a destination of its own. Core decides everything shown here.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PastExamsScreen(onBack: (() -> Unit)? = null) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val links = rememberExamLinks()
    val scope = rememberCoroutineScope()
    val calls = rememberExamCalls()
    val site by rememberExamSite(calls)
    val account = model.examAccount
    var tab by rememberSaveable { mutableStateOf(Tab.Browse) }
    var pulls by remember { mutableIntStateOf(0) }

    /** Reads the account, or changes it with [action]; the lists reload themselves. */
    suspend fun reload(action: ExamAction = ExamAction.Account): ExamAnswer? = calls.call(action)

    // Returning to the page (from a pushed one, or to the app) reads the account again.
    LifecycleResumeEffect(Unit) {
        val refresh = scope.launch { reload() }
        onPauseOrDispose { refresh.cancel() }
    }

    ExamPage(
        calls,
        t("examShare.title"),
        navigationIcon = {
            if (onBack != null) BackButton(onBack)
        },
        actions = {
            // The tab's page; before connecting the tabs are hidden, so the search.
            site?.let { pages ->
                ExamLinkButton(links) {
                    if (account?.status != ExamAccountStatus.CONNECTED) pages.search
                    else when (tab) {
                        Tab.Browse -> pages.search
                        Tab.Requests -> pages.requests
                        Tab.Library -> pages.library
                    }
                }
            }
        },
        // The account, then the shown list, as returning to the page reads them.
        onRefresh = { reload(); pulls++ },
    ) {
        when (account?.status) {
            ExamAccountStatus.CONNECTED -> Column(Modifier.fillMaxSize()) {
                // An upload the site may have half-taken waits for recovery.
                account.upload.takeIf { it.phase == ExamUploadPhase.PENDING }?.let { upload ->
                    Card(Modifier.padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                        Row(
                            Modifier.padding(horizontal = Theme.space8, vertical = Theme.space4),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Box(Modifier.weight(1f)) { ExamUploadProgress(upload, false) }
                            TextButton(enabled = !calls.busy, onClick = {
                                scope.launch {
                                    (calls.call(ExamAction.RecoverUpload) as? ExamAnswer.Uploaded)?.let { answer ->
                                        model.notices.show(t("examShare.upload.uploaded"))
                                        answer.v1?.let(navigator::openExamDocument)
                                    }
                                }
                            }) { Text(t("examShare.upload.recover")) }
                        }
                    }
                }
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                    Tab.entries.forEachIndexed { index, choice ->
                        SegmentedButton(
                            selected = tab == choice,
                            onClick = { tab = choice; calls.error = null },
                            shape = SegmentedButtonDefaults.itemShape(index, Tab.entries.size),
                            label = { Text(t(choice.key), maxLines = 1) },
                        )
                    }
                }
                when (tab) {
                    Tab.Browse -> BrowseList(calls)
                    Tab.Requests -> RequestList(calls, pulls)
                    Tab.Library -> LibraryList(calls, pulls) { reload(it) }
                }
            }
            null -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            else -> AccountGate(calls, site) { reload(it) }
        }
    }
}

/** Before a usable session: sign in, the terms, or why not. */
@Composable
internal fun AccountGate(calls: ExamCalls, site: ExamSitePages?, reload: suspend (ExamAction) -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val links = rememberExamLinks()
    val status = model.examAccount?.status
    // The consent button running: it alone spins, and neither takes a tap.
    var consenting by remember { mutableStateOf<ExamAction?>(null) }
    fun consent(action: ExamAction) {
        consenting = action
        scope.launch {
            try {
                reload(action)
            } finally {
                consenting = null
            }
        }
    }
    val idle = consenting == null && !calls.busy
    Column(
        Modifier.fillMaxSize().padding(Theme.space11),
        verticalArrangement = Arrangement.spacedBy(Theme.space6, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(t("examShare.title"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
        when (status) {
            ExamAccountStatus.NEEDS_CONSENT -> {
                Text(t("error.exam-share-consent"), color = Theme.colors.muted)
                Button(enabled = idle, onClick = { consent(ExamAction.AcceptTerms) }) {
                    ConsentLabel(consenting == ExamAction.AcceptTerms, t("examShare.accept"))
                }
                TextButton(enabled = idle, onClick = { consent(ExamAction.Decline) }) {
                    ConsentLabel(consenting == ExamAction.Decline, t("examShare.decline"))
                }
                if (site != null) Row {
                    TextButton(onClick = { links.open(site.terms) }) { Text(t("examShare.terms")) }
                    TextButton(onClick = { links.open(site.privacy) }) { Text(t("examShare.privacy")) }
                }
            }
            ExamAccountStatus.UNSUPPORTED -> Text(t("error.exam-share-unsupported"), color = Theme.colors.muted)
            else -> {
                Text(t(if (calls.connecting) "common.signingIn" else "error.exam-share-signed-out"), color = Theme.colors.muted)
                Button(enabled = !calls.busy, onClick = { scope.launch { reload(ExamAction.Connect) } }) {
                    Text(t("examShare.connect"))
                }
                // A sign-in waits on the browser; this gives up on it.
                if (calls.connecting) TextButton(onClick = {
                    scope.launch {
                        try {
                            model.examShare(ExamAction.CancelConnect)
                        } catch (cancelled: CancellationException) {
                            throw cancelled
                        } catch (failure: Exception) {
                            calls.error = AppModel.describe(failure)
                        }
                    }
                }) { Text(t("common.cancel")) }
            }
        }
        ExamCredit()
    }
}

@Composable
private fun ConsentLabel(running: Boolean, label: String) {
    if (running) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp) else Text(label)
}

/** English only by design: it names the service and its operator. */
@Composable
internal fun ExamCredit() {
    Image(
        painterResource(R.drawable.past_exams_credit),
        "Supported by ScienceTokyoExam · teduryu",
        Modifier.fillMaxWidth().padding(top = Theme.space6).height(11.dp),
        alignment = Alignment.CenterEnd,
        contentScale = ContentScale.Fit,
        colorFilter = ColorFilter.tint(Theme.colors.muted),
    )
}

/** A row: title, muted line, and what sits at its end; one that opens a
 * page ends in [RowChevron]. */
@Composable
internal fun ExamRow(
    title: String,
    meta: String?,
    onClick: (() -> Unit)?,
    leading: @Composable (() -> Unit)? = null,
    trailing: @Composable (() -> Unit)? = null,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        leading?.invoke()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (!meta.isNullOrBlank()) {
                Text(meta, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke()
        if (onClick != null) RowChevron()
    }
}

/** Rows in one card, divided by hairlines. */
internal fun <T> LazyListScope.cardRows(items: List<T>, key: (T) -> Any, row: @Composable (T) -> Unit) {
    item(key = "card-${items.firstOrNull()?.let(key)}") {
        Card {
            items.forEachIndexed { index, item ->
                if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
                row(item)
            }
        }
    }
}

@Composable
internal fun StatusTag(status: String) {
    val (ink, soft) = when (status) {
        "fulfilled" -> Theme.colors.ok to Theme.colors.okSoft
        "open" -> Theme.colors.accent to Theme.colors.accentSoft
        else -> Theme.colors.muted to Theme.colors.surface2
    }
    Tag(t("examShare.requestStatus.$status"), color = ink, soft = soft)
}

/** How every past-exams page names a document's occasion, role and teachers. */
internal object ExamLabels {
    /** An `other` occasion's own name, else the code's label (a code this
     * build has no words for reads as other); none without an occasion. */
    fun occasion(code: String?, text: String = ""): String? =
        text.ifBlank { null } ?: code?.let { lookup("examShare.occasion.$it") ?: t("examShare.occasion.other") }

    /** An `other` role's own name, else the code's label, as [occasion]. */
    fun role(code: String?, text: String = ""): String? =
        text.ifBlank { null } ?: code?.let { lookup("examShare.role.$it") ?: t("examShare.role.other") }

    fun teachers(teachers: List<ExamTeacher>, allTeachers: Boolean): String = when {
        allTeachers -> t("examShare.allTeachers")
        teachers.isEmpty() -> t("examShare.unknownTeacher")
        else -> teachers.joinToString(" / ") { it.name }
    }

    /** "2024 期末 2", the desktop's sitting label; [occasion] is its name. */
    fun sitting(year: UInt?, occasion: String?, number: UInt, variant: String): String = listOfNotNull(
        year?.toString(),
        occasion?.let { if (number > 0u) "$it $number" else it },
        variant.ifBlank { null },
    ).joinToString(" ")

    fun sitting(document: ExamDocument): String = sitting(
        document.academicYear, occasion(document.occasion, document.occasionText), document.occasionNumber, document.variant,
    )

}

internal fun documentTitle(document: ExamDocument): String = listOfNotNull(
    document.subjects.joinToString(" / ") { it.name }.ifBlank { null },
    ExamLabels.sitting(document).ifBlank { null },
    ExamLabels.role(document.role, document.roleText),
).joinToString(" · ").ifEmpty { document.fileName }

internal fun requestFacts(item: ExamRequest): String = listOfNotNull(
    item.academicYear?.toString(),
    ExamLabels.occasion(item.occasion?.wire),
    ExamLabels.role(item.wantedRole?.wire),
).joinToString(" · ")

/** This quarter's courses, or what a search finds; each opens its course. */
@Composable
private fun BrowseList(calls: ExamCalls) {
    val navigator = LocalNavigator.current
    var query by rememberSaveable { mutableStateOf("") }
    var hits by remember { mutableStateOf<Pair<String, List<ExamSubject>>?>(null) }
    val courses = rememberCurrentCourses()
    LaunchedEffect(query) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return@LaunchedEffect
        delay(300)
        (calls.call(ExamAction.Search(trimmed)) as? ExamAnswer.Subjects)?.v1?.let { hits = query to it }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        item {
            OutlinedTextField(
                query, { query = it },
                placeholder = { Text(t("examShare.search")) },
                leadingIcon = { Icon(Icons.Rounded.Search, null) },
                trailingIcon = {
                    if (query.isNotEmpty()) IconButton(onClick = { query = "" }) { Icon(Icons.Rounded.Clear, t("common.clear")) }
                },
                singleLine = true,
                shape = RoundedCornerShape(Theme.radiusControl),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (query.isNotBlank()) {
            val found = hits?.takeIf { it.first == query }?.second
            if (found != null) {
                if (found.isEmpty()) item { Text(t("examShare.noItems"), color = Theme.colors.muted) }
                else cardRows(found, { it.code }) { subject ->
                    ExamRow(subject.name, subject.code, onClick = { navigator.openExamSubject(subject.code) })
                }
            }
        } else {
            currentCourses(courses) { navigator.openPastExams(it) }
        }
        item { ExamCredit() }
    }
}

/** Requests from everyone, or the person's own; each opens its detail. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RequestList(calls: ExamCalls, pulls: Int) {
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var mine by rememberSaveable { mutableStateOf(false) }
    var pages by remember { mutableStateOf(mapOf<Boolean, ExamRequestPage>()) }
    suspend fun load(cursor: ExamRequestCursor? = null) {
        val forMine = mine
        val page = (calls.call(ExamAction.Requests(forMine, cursor)) as? ExamAnswer.Requests)?.v1 ?: return
        ExamViews.board(page)
        val previous = if (cursor == null) emptyList() else pages[forMine]?.items.orEmpty()
        pages = pages + (forMine to page.copy(items = previous + page.items))
    }
    // Shown, back from a request that changed, or pulled: read the list again.
    LifecycleResumeEffect(mine, pulls) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }
    val page = pages[mine]
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        item {
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                listOf(false to "examShare.openRequests", true to "examShare.myRequests").forEachIndexed { index, (value, key) ->
                    SegmentedButton(
                        selected = mine == value, onClick = { mine = value },
                        shape = SegmentedButtonDefaults.itemShape(index, 2),
                        label = { Text(t(key)) },
                    )
                }
            }
        }
        if (page == null) {
            if (calls.busy) item { Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() } }
        } else {
            if (page.items.isEmpty()) item {
                Text(t("examShare.noItems"), color = Theme.colors.muted)
            } else cardRows(page.items, { it.id }) { item ->
                ExamRow(
                    item.subject.name,
                    listOf(requestFacts(item), item.description).filter { it.isNotBlank() }.joinToString(" · "),
                    onClick = { navigator.openExamRequest(item.id, mine) },
                    trailing = if (item.status != "open") ({ StatusTag(item.status) }) else null,
                )
            }
            page.cursor?.let { cursor ->
                item { TextButton(enabled = !calls.busy, onClick = { scope.launch { load(cursor) } }) { Text(t("examShare.more")) } }
            }
        }
    }
}

/** The phases in which an upload is under way. */
private val uploadRunning = setOf(
    ExamUploadPhase.PREPARING, ExamUploadPhase.TRANSFERRING, ExamUploadPhase.REGISTERING, ExamUploadPhase.CLEANING,
)

/** Saved, downloaded and shared documents; the account at the foot. */
@Composable
private fun LibraryList(calls: ExamCalls, pulls: Int, reload: suspend (ExamAction) -> ExamAnswer?) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val scope = rememberCoroutineScope()
    var library by remember { mutableStateOf<ExamLibrary?>(null) }
    suspend fun load() { (calls.call(ExamAction.Library) as? ExamAnswer.Library)?.v1?.let { library = it } }
    fun confirm(request: Confirmation) {
        model.notices.confirm(t(request.key), t(request.confirmKey), request.body?.let { t(it) }, destructive = true) {
            scope.launch {
                when (val action = request.action) {
                    ExamAction.Disconnect -> reload(action)
                    ExamAction.DeleteAccount -> {
                        if (reload(action) != null) model.notices.show(t("examShare.accountDeleted"))
                    }
                    else -> when (val answer = calls.call(action)) {
                        is ExamAnswer.Library -> { library = answer.v1 }
                        null -> Unit
                        else -> load()
                    }
                }
            }
        }
    }
    LifecycleResumeEffect(pulls) {
        val refresh = scope.launch { load() }
        onPauseOrDispose { refresh.cancel() }
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(Theme.gutter), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        val content = library
        if (content == null) {
            if (calls.busy) item { Box(Modifier.fillMaxWidth().padding(Theme.space10), Alignment.Center) { CircularProgressIndicator() } }
        } else {
            val groups = buildList {
                if (!content.offline) add(Triple("examShare.saved", content.saved, null))
                add(Triple("examShare.downloaded", content.downloaded, "examShare.removeDownload"))
                if (!content.offline) add(Triple("examShare.submitted", content.submitted, "examShare.deleteSubmission"))
            }
            if (content.offline) item { Text(t("examShare.libraryUnavailable"), color = Theme.colors.muted) }
            if (groups.all { it.second.isEmpty() }) item { Text(t("examShare.noItems"), color = Theme.colors.muted) }
            groups.filter { it.second.isNotEmpty() }.forEach { (title, items, removal) ->
                item(key = "label:$title") { SectionLabel(t(title)) }
                cardRows(items, { "$title:${it.id}" }) { document ->
                    ExamRow(
                        document.subjects.joinToString(" / ") { it.name }.ifBlank { document.fileName },
                        listOfNotNull(
                            ExamLabels.sitting(document).ifBlank { null },
                            ExamLabels.role(document.role, document.roleText),
                            ExamLabels.teachers(document.teachers, document.allTeachers),
                        ).joinToString(" · "),
                        onClick = { navigator.openExamDocument(document.id) },
                        trailing = removal?.let { key ->
                            {
                                // A download is removed from this device; a submission is deleted from the service.
                                val download = key == "examShare.removeDownload"
                                val verb = if (download) "common.remove" else "common.delete"
                                TextButton(enabled = !calls.busy, onClick = {
                                    confirm(Confirmation(
                                        key,
                                        if (download) ExamAction.RemoveDownload(document.id)
                                        else ExamAction.DeleteSubmission(document.id),
                                        confirmKey = verb,
                                    ))
                                }) { Text(t(verb), color = Theme.colors.danger) }
                            }
                        },
                    )
                }
            }
        }
        item { SectionLabel(t("examShare.account")) }
        item {
            Card {
                model.examAccount?.email?.let { ExamRow(it, null, onClick = null) }
                TextButton(
                    enabled = !calls.busy,
                    onClick = { confirm(Confirmation("examShare.disconnectHint", ExamAction.Disconnect, confirmKey = "examShare.disconnect")) },
                    modifier = Modifier.padding(horizontal = Theme.space2),
                ) { Text(t("examShare.disconnect"), color = Theme.colors.danger) }
                // Not while an upload runs: it would lose the account mid-transfer.
                TextButton(
                    enabled = !calls.busy && model.examAccount?.upload?.phase?.let { it in uploadRunning } != true,
                    onClick = {
                        confirm(Confirmation(
                            "examShare.deleteAccountTitle", ExamAction.DeleteAccount,
                            confirmKey = "examShare.deleteAccount", body = "examShare.deleteAccountBody",
                        ))
                    },
                    modifier = Modifier.padding(horizontal = Theme.space2),
                ) { Text(t("examShare.deleteAccount"), color = Theme.colors.danger) }
            }
            ExamCredit()
        }
    }

}
