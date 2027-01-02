package app.isctcompanion.features.map

import app.isctcompanion.core.CampusMapCard
import androidx.compose.runtime.Stable
import androidx.compose.ui.unit.Density
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.height
import kotlin.math.abs
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.design.Theme
import kotlinx.coroutines.launch

/** The card's resting heights: about 150 dp, its content up to half the
 * window, or up to the search bar. */
internal enum class CardDetent { Peek, Fit, Full }

private val PeekHeight = 150.dp

/** How high the place's card stands, in px: dragged by its top, resting at one
 * of three heights. */
@Stable
internal class CardHeight(private val reduceMotion: Boolean) {
    var detent by mutableStateOf(CardDetent.Fit)
    var dragging by mutableStateOf(false)
        private set
    var header by mutableIntStateOf(0)
    var content by mutableIntStateOf(0)
    private val height = Animatable(0f)
    val shown get() = height.value
    private var heights = mapOf<CardDetent, Float>()

    /** Works out the resting heights in a [window] that leaves [free] above
     * the navigation bar; the one to rest at. */
    fun measure(density: Density, window: Float, free: Float): Float {
        val whole = (header + content).toFloat()
        val peek = minOf(whole, maxOf(header.toFloat(), with(density) { PeekHeight.toPx() }))
        val fit = maxOf(peek, minOf(whole, window * 0.5f))
        val full = maxOf(fit, minOf(whole, free))
        heights = mapOf(CardDetent.Peek to peek, CardDetent.Fit to fit, CardDetent.Full to full)
        return heights.getValue(detent)
    }

    suspend fun rest(at: Float) {
        if (dragging) return
        if (height.value == 0f) height.snapTo(at) else settle(at)
    }

    fun toggle() {
        detent = if (detent == CardDetent.Peek) CardDetent.Fit else CardDetent.Peek
    }

    fun grab() {
        dragging = true
    }

    /** Past either end the card follows the finger only a little. */
    suspend fun drag(delta: Float) {
        val next = height.value - delta
        val inside = next in heights.getValue(CardDetent.Peek)..heights.getValue(CardDetent.Full)
        height.snapTo(if (inside) next else height.value - delta * 0.2f)
    }

    /** Rests where the throw would carry it, as a scroll view coasts. */
    suspend fun release(velocity: Float) {
        val projected = height.value - velocity * 0.2f
        val nearest = heights.minBy { abs(it.value - projected) }
        dragging = false
        detent = nearest.key
        settle(nearest.value)
    }

    private suspend fun settle(at: Float) {
        if (reduceMotion) height.snapTo(at) else height.animateTo(at, spring(stiffness = Spring.StiffnessMediumLow))
    }
}

/** A selected place's card, one level at the bottom. */
@Composable
internal fun PlaceCard(card: CampusMapCard, height: CardHeight, photos: FloorPhotoCamera, send: (CampusMapIntent) -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    Column(modifier.fillMaxWidth().floating(RoundedCornerShape(Theme.radiusPanel), elevation = 8)) {
        Column(
            Modifier
                .onSizeChanged { height.header = it.height }
                .draggable(
                    orientation = Orientation.Vertical,
                    state = rememberDraggableState { delta -> scope.launch { height.drag(delta) } },
                    onDragStarted = { height.grab() },
                    onDragStopped = { velocity -> height.release(velocity) },
                ),
        ) {
            CardHeader(
                card, folded = height.detent == CardDetent.Peek,
                fold = height::toggle,
                close = { send(CampusMapIntent.Clear) },
            )
        }
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Box(Modifier.onSizeChanged { height.content = it.height }) {
                CardDetails(
                    card,
                    openInMaps = { openInMaps(context, card.mapsUrl) },
                    select = { send(CampusMapIntent.Select(it)) },
                    choose = { send(CampusMapIntent.Choose(it.toUInt())) },
                    photos = card.photoBuildingId?.takeIf { photos.available }?.let { photos.uploads[it] ?: FloorPhotoUploads() },
                    takePhoto = { card.photoBuildingId?.let(photos.take) },
                )
            }
        }
    }
}

/** Core's link is a plain https link to the maps app the settings name; the
 * app opens it when installed, else the browser does. */
private fun openInMaps(context: Context, url: String) {
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
}
