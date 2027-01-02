package app.isctcompanion.features.map

import androidx.compose.runtime.Stable
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.foundation.text.input.TextFieldState
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.resultOf
import app.isctcompanion.core.SyncSnapshot
import app.isctcompanion.core.CampusMapSearchResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SyncScope
import app.isctcompanion.core.SyncSource
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.core.CampusMapOpening
import app.isctcompanion.core.CampusMapScene
import app.isctcompanion.core.CampusMapSearch
import kotlinx.coroutines.channels.Channel

/** Where opening the map stands. */
internal sealed interface MapLoad {
    data object Loading : MapLoad

    /** No map file is stored yet: it comes with the data updates. */
    data object Missing : MapLoad

    data class Failed(val message: String) : MapLoad

    /** Core's page as last drawn; the answer to each intent replaces it. */
    data class Ready(val scene: CampusMapScene) : MapLoad
}

/** The open page: Core's scene, the intents on their way to it, and the places
 * it finds for what is typed. */
@Stable
internal class CampusMapState(private val model: AppModel) {
    var load by mutableStateOf<MapLoad>(MapLoad.Loading)
        private set
    val scene: CampusMapScene? get() = (load as? MapLoad.Ready)?.scene

    /** What is typed in the search bar. */
    val search = TextFieldState()
    val query get() = search.text.toString()
    private var found by mutableStateOf<Result<CampusMapSearch>?>(null)

    /** Core's places for the text as it is now; null while it looks. */
    val answer: Result<CampusMapSearch>?
        get() = found?.takeIf { answer ->
            val result = answer.getOrNull() ?: return@takeIf true
            result.page == scene?.page && result.dataHash == scene?.dataHash && result.query == query
        }

    /** Intents reach Core one after another, in the order sent. */
    private val intents = Channel<Pair<String, CampusMapIntent>>(Channel.UNLIMITED)

    // The map is one of Core's reference files: once asked for, the page looks
    // again each time the data or a sync run changes, and the downloading label
    // goes when the sync run settles.
    var downloading by mutableStateOf(false)
        private set
    private var sawSyncChange = false
    private var snapshotAtStart: SyncSnapshot? = null

    fun download() {
        downloading = true
        sawSyncChange = false
        snapshotAtStart = model.sync.snapshot
        model.sync.refresh(SyncScope.References)
    }

    fun followDownload() {
        if (!downloading) return
        val snapshot = model.sync.snapshot
        val syncBusy = snapshot?.attention?.busy == true
        if (syncBusy || snapshot !== snapshotAtStart) sawSyncChange = true
        if (load == MapLoad.Missing) load = MapLoad.Loading
        if (sawSyncChange && !syncBusy) {
            downloading = false
            sawSyncChange = false
        }
    }

    suspend fun open(room: String?) {
        load = when (val opened = model.map.open(room)) {
            is CampusMapOpening.Ready -> MapLoad.Ready(opened.scene)
            CampusMapOpening.Missing -> MapLoad.Missing
            is CampusMapOpening.Failed -> MapLoad.Failed(opened.message)
        }
    }

    fun retry() {
        load = MapLoad.Loading
    }

    /** The map's data may have changed. */
    fun look() {
        if (load == MapLoad.Missing) load = MapLoad.Loading else send(CampusMapIntent.Refresh)
    }

    fun send(intent: CampusMapIntent) {
        scene?.let { intents.trySend(it.dataHash to intent) }
    }

    /** Selects a place of [result], which names the data it was found in. */
    fun select(result: CampusMapSearch, place: CampusMapSearchResult) {
        intents.trySend(result.dataHash to CampusMapIntent.Select(place.place))
    }

    /** Sends the intents to Core's [page] and draws each answer, unless a newer
     * scene is already drawn. [picked] hears which intent opened a place. */
    suspend fun forward(page: ULong, picked: (CampusMapIntent) -> Unit) {
        for ((hash, intent) in intents) {
            val cardBefore = scene?.card
            val next = model.map.send(page, hash, intent) ?: continue
            val drawn = scene
            if (drawn == null || next.revision <= drawn.revision) continue
            load = MapLoad.Ready(next)
            if (intent.picksPlace && next.dataHash == hash && next.card != null && next.card != cardBefore) picked(intent)
        }
    }

    suspend fun find(page: ULong?, query: String) {
        found = null
        if (page == null || query.isBlank()) return
        val answer = resultOf { model.map.search(page, query) }
        if (answer.getOrNull()?.let { it.dataHash != scene?.dataHash } == true) send(CampusMapIntent.Refresh)
        else found = answer
    }
}

/** A place picked on the map, by search or by position. */
private val CampusMapIntent.picksPlace: Boolean
    get() = this is CampusMapIntent.Activate || this is CampusMapIntent.Tap || this is CampusMapIntent.StackTap ||
        this is CampusMapIntent.Select || this is CampusMapIntent.Locate

/** The map's page opened on [room], and closed with the screen. */
@Composable
internal fun rememberCampusMap(room: String?, picked: (CampusMapIntent) -> Unit): CampusMapState {
    val model = LocalModel.current
    val state = remember { CampusMapState(model) }
    val onPicked by rememberUpdatedState(picked)
    val page = state.scene?.page
    LaunchedEffect(model.contentRevision, model.sync.snapshot) { state.followDownload() }
    // Opens the page; a retry sets `Loading` and opens it again.
    if (state.load == MapLoad.Loading) LaunchedEffect(Unit) { state.open(room) }
    LaunchedEffect(page) { if (page != null) state.forward(page) { onPicked(it) } }
    LaunchedEffect(page, model.contentRevision, model.sync.source(SyncSource.REFERENCES)?.lastUpdated) { state.look() }
    // The map does not move while they type.
    LaunchedEffect(page, state.scene?.dataHash, state.query) { state.find(page, state.query) }
    // Also when left before the open finished: Core drops it.
    DisposableEffect(Unit) { onDispose { model.map.close() } }
    return state
}
