package app.isctcompanion.features.map

import android.content.ComponentCallbacks2
import android.content.res.Configuration
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.core.CampusMapCamera
import app.isctcompanion.core.CampusMapMark
import app.isctcompanion.core.CampusMapMarkKind
import app.isctcompanion.core.CampusMapPlace
import app.isctcompanion.core.CampusMapScene
import app.isctcompanion.design.LocalReducedMotion
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.flow.first
import org.maplibre.android.MapLibre
import org.maplibre.android.maps.MapLibreMapOptions
import org.maplibre.android.maps.MapView

/** What the page's own controls cover at each edge of the map, in pixels:
 * the close button, the control rail, the panel. What is left is the part
 * of the map the person can see. */
data class MapInsets(val left: Int, val top: Int, val right: Int, val bottom: Int)

/** OpenFreeMap's base map (OpenStreetMap data, no key) with Core's scene
 * drawn over it by role. Core decides every layer and mark; this view only
 * paints them with MapLibre (`SceneStyle`), moves the camera where Core
 * frames, and reports the person's own moves of it over the part of the map
 * the controls leave visible.
 *
 * The overview draws floor plates over the SDK camera. */
@Composable
fun FloorMapView(
    scene: CampusMapScene?,
    /** The controls as last measured; a change moves the map's own buttons. */
    chrome: MapInsets,
    /** The same, read when a framing is applied or the camera reported: by
     * then the panel a new scene brought has been measured. */
    insets: () -> MapInsets,
    /** False while the keyboard is up: a framing waits for the panel to
     * come to rest, since it frames the part the panel leaves visible. */
    canFrame: Boolean,
    showsPosition: Boolean,
    /** Where the camera settled after the person moved it. */
    onCamera: (CampusMapCamera) -> Unit,
    /** A tap off the marks, the floor drawn under it and the map's metres
     * per dp there. */
    onTap: (CampusMapIntent) -> Unit,
    onSelect: (CampusMapPlace, String?) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val palette = Theme.colors
    val density = LocalDensity.current.density
    val icons = remember(context, palette, density) { FloorMapIcons(context, palette, density) }
    val dark = isSystemInDarkTheme()
    val animates = !LocalReducedMotion.current
    val view = remember {
        // MapLibre is initialised once before its first view.
        MapLibre.getInstance(context)
        // A TextureView, not MapLibre's default SurfaceView: a SurfaceView
        // is a window of its own that reaches the screen on its own time, so
        // the stack drawn over it slid against the map while it moved.
        // MapLibre warns texture mode costs some drawing speed.
        MapView(context, MapLibreMapOptions.createFromAttributes(context).textureMode(true))
    }
    val painter = remember { FloorPainter(view) }
    var placed by remember { mutableStateOf(emptyList<PlacedMark>()) }
    var stack by remember { mutableStateOf<StackPicture?>(null) }
    SideEffect {
        painter.insets = insets
        painter.onCamera = onCamera
        painter.onTap = onTap
        painter.onPlaced = { placed = it }
        painter.onStack = { stack = it }
    }
    MapLifecycle(view)
    DisposableEffect(view) {
        view.getMapAsync { painter.attach(it) }
        onDispose { painter.detach() }
    }
    // Each of Core's framings moves the camera once, when the map has a size
    // and the panel is at rest. Core never hears it landed.
    val framing = scene?.framing
    val frames by rememberUpdatedState(canFrame)
    val animated by rememberUpdatedState(animates)
    LaunchedEffect(framing?.key) {
        if (framing == null) return@LaunchedEffect
        snapshotFlow { frames && painter.hasRoom() }.first { it }
        // After this frame's layout, so the insets include the panel this
        // scene brought.
        withFrameNanos {}
        painter.frame(framing, animated)
    }
    LaunchedEffect(painter, scene?.page, scene?.revision, scene?.dataHash, scene?.stacked) {
        painter.prepareStack(scene)
    }
    val font = MaterialTheme.typography.labelSmall.fontSize
    val fontPx = with(LocalDensity.current) { font.toPx() }
    Box(modifier) {
        AndroidView(
            factory = { view },
            modifier = Modifier.fillMaxSize(),
            update = { painter.show(scene, icons, dark, chrome, showsPosition, animates, fontPx) },
        )
        val current = scene
        val picture = stack?.takeIf { current?.stacked == true && it.page == current.page && it.hash == current.dataHash }
        StackDrawing(picture, icons, painter::didDraw)
        if (current != null) {
            val spoken = if (current.stacked) {
                painter.drawnStack?.takeIf { it.matches(current) }?.plan?.let { plan ->
                    plan.labels.map { label ->
                        PlacedMark(current.dataHash, current.levelId, plan.mark(label), label.box.centerX().toInt(), label.box.centerY().toInt())
                    }
                }.orEmpty()
            } else placed.filter { it.hash == current.dataHash && it.level == current.levelId }
            SpokenMarks(spoken) { item, place ->
                val active = painter.canActivate(item, current)
                if (active) onSelect(place, item.level)
                active
            }
        }
    }
}

/** A mark and where it is on screen, in the map's pixels. */
internal data class PlacedMark(val hash: String, val level: String?, val mark: CampusMapMark, val x: Int, val y: Int)

/** The marks for a screen reader. MapLibre paints them into the map's one
 * surface, which says nothing; these are unpainted, untouchable boxes over
 * each mark in view that carry its name and, for a room, a building or an entrance, the
 * same pick a tap makes. A finger still reaches the map through them. */
@Composable
private fun SpokenMarks(placed: List<PlacedMark>, onSelect: (PlacedMark, CampusMapPlace) -> Boolean) {
    val half = with(LocalDensity.current) { (SPOKEN_DP.dp / 2).roundToPx() }
    for (item in placed) {
        key(item.mark.id) {
            val kind = item.mark.kind
            val spoken = when (kind) {
                is CampusMapMarkKind.Room -> kind.label
                is CampusMapMarkKind.Building -> kind.label
                is CampusMapMarkKind.Amenity -> t("campusMap.amenity.${kind.key}")
                is CampusMapMarkKind.Entrance -> kind.name ?: t("campusMap.entrance")
            }
            val place = when (kind) {
                is CampusMapMarkKind.Room -> CampusMapPlace.Unit(kind.unitId)
                is CampusMapMarkKind.Building -> CampusMapPlace.Building(kind.buildingId)
                is CampusMapMarkKind.Entrance -> CampusMapPlace.Entrance(kind.entranceId)
                is CampusMapMarkKind.Amenity -> null
            }
            val chosen = when (kind) {
                is CampusMapMarkKind.Room -> kind.highlighted
                is CampusMapMarkKind.Building -> false
                is CampusMapMarkKind.Entrance -> kind.selected
                is CampusMapMarkKind.Amenity -> false
            }
            Box(
                Modifier
                    .offset { IntOffset(item.x - half, item.y - half) }
                    .size(SPOKEN_DP.dp)
                    .semantics {
                        contentDescription = spoken
                        if (place != null) {
                            role = Role.Button
                            selected = chosen
                            onClick { onSelect(item, place) }
                        }
                    },
            )
        }
    }
}

/** The side of a mark's box for a screen reader, the size of its icon. */
private const val SPOKEN_DP = 28
@Composable
private fun MapLifecycle(view: MapView) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val context = LocalContext.current.applicationContext
    DisposableEffect(lifecycle, view) {
        var started = false
        var resumed = false
        view.onCreate(null)
        // A new observer is walked up to the current state, so a map opened
        // on a resumed screen starts and resumes at once.
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_START -> {
                    view.onStart()
                    started = true
                }
                Lifecycle.Event.ON_RESUME -> {
                    view.onResume()
                    resumed = true
                }
                Lifecycle.Event.ON_PAUSE -> {
                    view.onPause()
                    resumed = false
                }
                Lifecycle.Event.ON_STOP -> {
                    view.onStop()
                    started = false
                }
                else -> Unit
            }
        }
        lifecycle.addObserver(observer)
        // MapLibre asks its host to pass on the system's memory warnings, so
        // it can drop what it caches. Since Android 14 they arrive as a trim
        // once the app is in the background.
        val memory = object : ComponentCallbacks2 {
            override fun onConfigurationChanged(newConfig: Configuration) = Unit

            @Suppress("OVERRIDE_DEPRECATION")
            override fun onLowMemory() = view.onLowMemory()

            override fun onTrimMemory(level: Int) {
                if (level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND) view.onLowMemory()
            }
        }
        context.registerComponentCallbacks(memory)
        onDispose {
            context.unregisterComponentCallbacks(memory)
            lifecycle.removeObserver(observer)
            if (resumed) view.onPause()
            if (started) view.onStop()
            view.onDestroy()
        }
    }
}
