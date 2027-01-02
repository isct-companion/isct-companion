package app.isctcompanion.features.map

import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.height
import app.isctcompanion.design.LocalReducedMotion
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.design.Theme
import kotlin.math.roundToInt

/** The page's control size, the gap between controls and its side inset. */
internal val Control = 44.dp
internal val ControlGap = Theme.space4
private val PageInset = Theme.space6

/** The campus map over OpenFreeMap's base map, full screen with a close
 * button, opened on a room string or on none to browse. The page is Core's
 * and its `apply` is the reducer: this screen draws Core's scene, forwards
 * what the person does and adds what the platform has, the blue dot. There
 * is no route: the card's one way out of the app opens the maps app the
 * settings name.
 *
 * As on iOS, the search bar runs along the top and its results drop under
 * it while typing. A selection's card is one level at the bottom, resting at
 * one of three heights, dragged by its top or stepped by its grabber; the
 * position button rides on its top edge. The map's visible part is what the
 * search bar, the card and the control rail leave. */
@Composable
fun CampusMapScreen(room: String?) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val haptics = LocalHapticFeedback.current
    val focus = LocalFocusManager.current
    val reduceMotion = LocalReducedMotion.current
    val photoCamera = rememberFloorPhotoCamera()
    val position = rememberPosition()
    val cardHeight = remember(reduceMotion) { CardHeight(reduceMotion) }
    val searchInteraction = remember { MutableInteractionSource() }
    val searchFocused by searchInteraction.collectIsFocusedAsState()
    /** The search bar's bottom edge, in px. */
    var barBottom by remember { mutableIntStateOf(0) }

    val searchEnd = remember { mutableStateOf<() -> Unit>({}) }
    val map = rememberCampusMap(room) { intent ->
        haptics.performHapticFeedback(HapticFeedbackType.ContextClick)
        // A tap on the map ends the search itself, whatever it hits.
        if (intent !is CampusMapIntent.Tap && intent !is CampusMapIntent.StackTap) searchEnd.value()
    }
    fun endSearch() {
        focus.clearFocus()
        map.search.clearText()
    }
    searchEnd.value = ::endSearch

    val scene = map.scene
    val searching = searchFocused || map.query.isNotEmpty()
    val card = scene?.card?.takeUnless { searching }

    // Each new place opens at its content's height.
    LaunchedEffect(scene?.card?.title) { cardHeight.detent = CardDetent.Fit }
    // Back closes the open place first, then the page.
    BackHandler(enabled = card != null) { map.send(CampusMapIntent.Clear) }
    BackHandler(enabled = searching) { endSearch() }

    BoxWithConstraints(Modifier.fillMaxSize().background(Theme.colors.bg)) {
        val window = constraints.maxHeight.toFloat()
        val statusBar = WindowInsets.statusBars.getTop(density)
        val keyboard = WindowInsets.ime.getBottom(density)
        val navigationBar = WindowInsets.navigationBars.getBottom(density)
        val gap = with(density) { ControlGap.toPx() }
        val control = with(density) { Control.toPx() }
        val resting = cardHeight.measure(density, window, free = window - barBottom - navigationBar - 3 * gap)
        LaunchedEffect(resting, card != null) { if (card != null) cardHeight.rest(resting) }
        // Above the card, or above the navigation bar when there is none.
        val bottomEdge = navigationBar + gap + (if (card != null) cardHeight.shown + gap else 0f)
        // The map's visible part: what the bar, the card and the rail leave.
        val chrome = MapInsets(
            left = 0,
            top = (barBottom + gap).roundToInt(),
            right = (with(density) { PageInset.toPx() } + control).roundToInt(),
            bottom = (bottomEdge + control + gap).roundToInt(),
        )
        val onBottomEdge = Modifier.padding(horizontal = PageInset).padding(bottom = with(density) { bottomEdge.toDp() })
        val atBottom = Modifier
            .align(Alignment.BottomCenter)
            .padding(horizontal = PageInset)
            .padding(bottom = with(density) { (navigationBar + gap).toDp() })

        FloorMapView(
            scene = scene,
            chrome = chrome,
            insets = { chrome },
            canFrame = keyboard == 0 && !cardHeight.dragging,
            showsPosition = position.allowed,
            onCamera = { map.send(CampusMapIntent.Camera(it)) },
            // Core ignores a tap on a floor it has already left.
            onTap = {
                if (searching) endSearch()
                map.send(it)
            },
            onSelect = { place, level -> map.send(CampusMapIntent.Activate(place, level)) },
            modifier = Modifier.fillMaxSize(),
        )
        if (scene != null && scene.levels.isNotEmpty()) {
            FloorRail(
                scene, map::send,
                Modifier.align(Alignment.TopEnd).padding(
                    top = with(density) { (barBottom + gap + control + gap).toDp() },
                    end = PageInset,
                    bottom = with(density) { (bottomEdge + control + gap).toDp() },
                ),
            )
        }
        PositionButton(position.allowed, Modifier.align(Alignment.BottomEnd).then(onBottomEdge)) {
            position.locate(context) { map.send(CampusMapIntent.Locate(it)) }
        }
        if (scene != null && scene.attribution.isNotEmpty() && !searching) {
            MapAttribution(scene.attribution, Modifier.align(Alignment.BottomStart).then(onBottomEdge))
        }
        if (card != null) {
            val height = with(density) { maxOf(cardHeight.shown, control).toDp() }
            PlaceCard(card, cardHeight, photoCamera, map::send, atBottom.height(height))
        } else if (map.load !is MapLoad.Ready && !searching) {
            MapUnavailable(map, atBottom)
        }
        SearchPanel(
            map, searchInteraction, searching, ::endSearch,
            resultsHeight = with(density) { (window * 0.5f - statusBar).coerceAtLeast(control).toDp() },
            Modifier
                .align(Alignment.TopStart)
                .fillMaxWidth()
                .windowInsetsPadding(WindowInsets.statusBars)
                .padding(horizontal = PageInset)
                .padding(top = ControlGap / 2)
                .onGloballyPositioned { barBottom = (it.positionInRoot().y + it.size.height).roundToInt() },
        )
        photoCamera.failure?.let {
            PhotoFailure(
                it, photoCamera.dismissFailure,
                Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.navigationBars).padding(Theme.gutter),
            )
        }
    }
    if (position.settingsRequired) LocationAccessDialog { position.settingsRequired = false }
}

/** A control floating over the map: a Material surface with a soft shadow. */
@Composable
internal fun Modifier.floating(shape: Shape, elevation: Int = 6): Modifier =
    shadow(elevation.dp, shape).clip(shape).background(Theme.colors.surface)
