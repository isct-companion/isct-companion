package app.isctcompanion.features.map

import android.annotation.SuppressLint
import android.graphics.PointF
import android.graphics.RectF
import android.os.Looper
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.toArgb
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.unit.IntSize
import app.isctcompanion.core.CampusMapBounds
import app.isctcompanion.core.CampusMapCamera
import app.isctcompanion.core.CampusMapIntent
import app.isctcompanion.core.CampusMapFraming
import app.isctcompanion.core.CampusMapPlace
import app.isctcompanion.core.CampusMapPoint
import app.isctcompanion.core.CampusMapScene
import app.isctcompanion.design.Theme
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.location.LocationComponentActivationOptions
import org.maplibre.android.location.modes.CameraMode
import org.maplibre.android.location.modes.RenderMode
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** One MapLibre map: draws scenes on it (`SceneStyle`), moves its camera to
 * Core's framings and reports what the person does on it. */
internal class FloorPainter(private val view: MapView) {
    var insets: () -> MapInsets = { MapInsets(0, 0, 0, 0) }
    var onCamera: (CampusMapCamera) -> Unit = {}
    var onTap: (CampusMapIntent) -> Unit = {}
    var drawnStack by mutableStateOf<StackPicture?>(null)
        private set
    private var labelSize = 0f
    /** The marks in the visible part and where they are, for a screen reader. */
    var onPlaced: (List<PlacedMark>) -> Unit = {}
    var onStack: (StackPicture?) -> Unit = {}

    private val context = view.context
    private val density = context.resources.displayMetrics.density
    private var map by mutableStateOf<MapLibreMap?>(null)
    /** The view's size, which a framing needs. */
    private var size by mutableStateOf(IntSize.Zero)
    private var scene: CampusMapScene? = null
    private var icons: FloorMapIcons? = null
    private var dark = false
    private var showsPosition = false
    private var chrome = MapInsets(0, 0, 0, 0)
    /** The camera's current move is the person's own gesture. */
    private var personMoving = false
    /** Ground target at the start of a flat-map gesture. */
    private var movedFrom: LatLng? = null
    /** A first framing places the camera; later ones animate. */
    private var framed = false
    /** The theme the style was asked for, and the scene's content in the
     * style once it is loaded. */
    private var appearance: Pair<FloorMapIcons, Boolean>? = null
    private var scenery: SceneStyle? = null
    /** The appearance shown without a base map, which is tried only once. */
    private var plainFor: Pair<FloorMapIcons, Boolean>? = null
    /** The style the blue dot was last attached to. */
    private var positionStyle: Style? = null
    /** Whether the camera is tilted for the stack. */
    private var tilted = false
    private var animates = false
    private var startZoom = 0.0
    private var touchScene: CampusMapScene? = null
    private var touchPlan: CampusMapIntent? = null
    private var doubleTap = false
    private var prepared: StackScene? = null
    private var layout: StackLayout? = null

    init {
        val taps = android.view.GestureDetector(context, object : android.view.GestureDetector.SimpleOnGestureListener() {
            override fun onDoubleTap(e: android.view.MotionEvent): Boolean {
                doubleTap = true
                return false
            }
        })
        view.setOnTouchListener { _, event ->
            if (event.actionMasked == android.view.MotionEvent.ACTION_DOWN) {
                val current = scene
                touchScene = current
                val drawn = drawnStack
                val level = current?.levelId
                touchPlan = if (current?.stacked == true && level != null && drawn != null &&
                    drawn.matches(current)
                ) {
                    map?.let { CampusMapIntent.StackTap(level, drawn.hit(Offset(event.x, event.y), it)) }
                } else null
                doubleTap = false
            }
            taps.onTouchEvent(event)
            false
        }
        view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            val next = IntSize(view.width, view.height)
            if (size != next) {
                size = next
                raise()
            }
        }
    }

    fun attach(map: MapLibreMap) {
        this.map = map
        // No tilt, as on iOS. The attribution button stays: it credits
        // OpenFreeMap, OpenMapTiles and OpenStreetMap.
        map.uiSettings.isTiltGesturesEnabled = false
        map.uiSettings.isLogoEnabled = false
        map.addOnCameraMoveStartedListener { reason ->
            personMoving = reason == MapLibreMap.OnCameraMoveStartedListener.REASON_API_GESTURE
            if (personMoving) {
                movedFrom = map.cameraPosition.target
                startZoom = map.cameraPosition.zoom
            }
        }
        view.addOnDidFinishRenderingFrameListener(frameDrawn)
        // A base map that cannot be read (offline, the provider down) leaves
        // a plain background: Core's scene is the map, the streets only
        // frame it.
        view.addOnDidFailLoadingMapListener { plain() }
        map.addOnCameraIdleListener {
            if (personMoving && !tilted && !doubleTap && (panned(map) || kotlin.math.abs(map.cameraPosition.zoom - startZoom) > 0.01)) report(map)
            personMoving = false
            place()
        }
        // MapLibre invokes this only for a confirmed single tap.
        map.addOnMapClickListener { at ->
            val current = scene ?: return@addOnMapClickListener false
            if (current !== touchScene) return@addOnMapClickListener true
            if (current.stacked) {
                touchPlan?.let(onTap)
                return@addOnMapClickListener true
            }
            val point = map.projection.toScreenLocation(at)
            val mark = map.queryRenderedFeatures(point, *SceneStyle.TAPPABLE).firstOrNull()
            if (mark != null && mark.getStringProperty("dataHash") != current.dataHash) return@addOnMapClickListener true
            val place = when {
                mark == null -> null
                mark.hasNonNullValueForProperty("entrance") -> CampusMapPlace.Entrance(mark.getStringProperty("entrance"))
                mark.hasNonNullValueForProperty("unit") -> CampusMapPlace.Unit(mark.getStringProperty("unit"))
                mark.hasNonNullValueForProperty("building") -> CampusMapPlace.Building(mark.getStringProperty("building"))
                else -> return@addOnMapClickListener true
            }
            val across = map.projection.fromScreenLocation(PointF(point.x + SCALE_DP * density, point.y))
            onTap(CampusMapIntent.Tap(CampusMapPoint(at.latitude, at.longitude), current.levelId, at.distanceTo(across) / SCALE_DP, place))
            true
        }
        render()
        raise()
    }

    /** The camera the stack was last projected for. Frames redrawn for
     * tiles, with the camera still, need no new picture. */
    private var raisedFor: CameraPosition? = null
    private val frameDrawn = MapView.OnDidFinishRenderingFrameListener { _, _, _ ->
        // MapLibre does not say on which thread a frame is reported.
        if (Looper.myLooper() == Looper.getMainLooper()) followFrame() else view.post(::followFrame)
    }

    private fun followFrame() {
        val camera = map?.cameraPosition ?: return
        if (camera == raisedFor) return
        raise()
    }

    /** The view is destroyed with the page; nothing drawn outlives it. */
    fun detach() {
        view.removeOnDidFinishRenderingFrameListener(frameDrawn)
        map = null
        scenery = null
    }

    fun show(
        scene: CampusMapScene?,
        icons: FloorMapIcons,
        dark: Boolean,
        chrome: MapInsets,
        showsPosition: Boolean,
        animates: Boolean,
        fontPx: Float,
    ) {
        val layoutChanged = labelSize != fontPx || this.chrome != chrome
        labelSize = fontPx
        this.animates = animates
        this.scene = scene
        this.icons = icons
        this.dark = dark
        this.showsPosition = showsPosition
        this.chrome = chrome
        render()
        if (layoutChanged) raise()
    }

    /** Launched by the scene effect. Cancellation discards a superseded floor
     * before publication; the last prepared scene can still follow the camera. */
    suspend fun prepareStack(scene: CampusMapScene?) {
        val last = prepared
        if (scene?.stacked != true) {
            prepared = null
            drawnStack = null
            layout = null
            onStack(null)
            return
        }
        val next = withContext(Dispatchers.Default) { StackScene.prepare(scene, last) }
        prepared = next
        if (last?.sameFloor(scene) == true && layout != null && raisedFor == map?.cameraPosition) {
            onStack(layout?.picture(scene, next.selection))
        } else {
            raise()
        }
    }

    fun didDraw(picture: StackPicture) {
        drawnStack = picture
    }

    fun canActivate(item: PlacedMark, source: CampusMapScene): Boolean {
        if (scene !== source || item.hash != source.dataHash || item.level != source.levelId) return false
        if (!source.stacked) return true
        val drawn = drawnStack ?: return false
        val plan = drawn.plan ?: return false
        return drawn.matches(source) && plan.labels.any { plan.mark(it) == item.mark }
    }

    /** MapLibre's compass and attribution button sit clear of the page's
     * controls: the compass heads the rail, the button rests on the panel. */
    private fun layOut(map: MapLibreMap) {
        val gap = (CONTROL_GAP_DP * density).roundToInt()
        val inset = (PAGE_INSET_DP * density).roundToInt()
        map.uiSettings.setCompassMargins(0, chrome.top - (CONTROL_DP * density).roundToInt(), inset, 0)
        map.uiSettings.setAttributionMargins(inset, 0, 0, chrome.bottom + gap)
    }

    private fun render() {
        val map = map ?: return
        val icons = icons ?: return
        layOut(map)
        tilt(map, scene?.stacked == true)
        val next = icons to dark
        if (next != appearance) {
            // Theme colours are layer content too; a rare theme change loads
            // the matching base map and draws everything again.
            appearance = next
            scenery = null
            // Offline, MapLibre holds the base map's request until a network
            // returns instead of failing it, so the plain map shows at once.
            if (MapLibre.isConnected() == false) plain()
            else show(next, Style.Builder().fromUri(if (dark) DARK_STYLE else LIGHT_STYLE))
            return
        }
        val scenery = scenery ?: return
        showPosition(map, scenery.style)
        if (scenery.draw(scene?.layers.orEmpty(), scene?.marks.orEmpty(), scene?.dataHash)) place()
    }

    private fun show(next: Pair<FloorMapIcons, Boolean>, style: Style.Builder) {
        map?.setStyle(style) { loaded ->
            if (appearance == next && this.map != null) {
                scenery = SceneStyle(loaded, next.first)
                render()
            }
        }
    }

    /** The current appearance without a base map: its background colour,
     * and the provider's glyphs for Core's labels, or offline the few the
     * app carries (ASCII and the map's other non-CJK characters; MapLibre
     * draws CJK with the system font). */
    private fun plain() {
        val next = appearance ?: return
        if (scenery != null || plainFor == next) return
        plainFor = next
        val background = "#" + (next.first.palette.bg.toArgb() and 0xFFFFFF).toString(16).padStart(6, '0')
        show(next, Style.Builder().fromJson(
            "{\"version\":8,\"glyphs\":\"${if (MapLibre.isConnected() == false) OFFLINE_GLYPHS else GLYPHS}\",\"sources\":{},\"layers\":" +
                "[{\"id\":\"background\",\"type\":\"background\",\"paint\":{\"background-color\":\"$background\"}}]}"
        ))
    }

    private fun raise() {
        val map = map ?: return
        val stack = prepared ?: return
        raisedFor = map.cameraPosition
        val open = RectF(chrome.left.toFloat(), chrome.top.toFloat(),
            (view.width - chrome.right).toFloat(), (view.height - chrome.bottom).toFloat())
        layout = if (view.height > 0) {
            StackLayout.project(stack.scene, map, view.height, open, stack.plan, density, labelSize)
        } else null
        onStack(layout?.picture(stack.scene, stack.selection))
    }

    /** The stack is seen at an angle and may be turned and tilted; a single
     * floor is seen from above, as on iOS. A framing for the stack keeps the
     * angle (`frame`). The tilt is this painter's own move, which the camera
     * reports to no one. */
    private fun tilt(map: MapLibreMap, stacked: Boolean) {
        if (stacked == tilted) return
        tilted = stacked
        map.uiSettings.isTiltGesturesEnabled = stacked
        // Entering the overview already has a framing with its own pitch.
        if (!stacked) {
            val update = CameraUpdateFactory.tiltTo(0.0)
            if (animates) map.animateCamera(update, FRAMING_MS) else map.moveCamera(update)
        }
    }

    // Camera

    /** The visible part leaves room for a framing's margins. */
    fun hasRoom(): Boolean {
        if (map == null) return false
        val inset = insets()
        val margin = 2 * (FRAMING_MARGIN_DP * density).roundToInt()
        return size.width - inset.left - inset.right > margin && size.height - inset.top - inset.bottom > margin
    }

    /** Moves the camera to Core's framing, within the part of the map the
     * controls leave visible, keeping the map's turn. */
    fun frame(framing: CampusMapFraming, animates: Boolean) {
        val map = map ?: return
        val inset = insets()
        val margin = (FRAMING_MARGIN_DP * density).roundToInt()
        // The camera is Core's now, not the blue dot's.
        if (positionStyle != null) runCatching { map.locationComponent.cameraMode = CameraMode.NONE }
        val bounds = framing.bounds
        if (framing.reveal) {
            reveal(map, bounds, inset, margin, animates)
            return
        }
        val box = LatLngBounds.from(bounds.north, bounds.east, bounds.south, bounds.west)
        val padding = intArrayOf(inset.left + margin, inset.top + margin, inset.right + margin, inset.bottom + margin)
        // The stack keeps its angle; a floor is framed from above.
        val overview = scene?.takeIf { it.stacked }
        val fitted = if (overview != null) {
            fitOverview(map, view.width, view.height, padding, bounds, overview.levels, STACK_TILT)
        } else map.getCameraForLatLngBounds(box, padding, map.cameraPosition.bearing, 0.0)
        val update = fitted
            ?.let(CameraUpdateFactory::newCameraPosition)
            ?: CameraUpdateFactory.newLatLngBounds(box, padding[0], padding[1], padding[2], padding[3])
        if (framed && animates) map.animateCamera(update, FRAMING_MS) else map.moveCamera(update)
        framed = true
    }

    /** Pans the least that brings `bounds` inside the visible part, at the
     * same zoom; centres them when they are larger than it. */
    private fun reveal(map: MapLibreMap, bounds: CampusMapBounds, inset: MapInsets, margin: Int, animates: Boolean) {
        val corners = listOf(
            LatLng(bounds.north, bounds.west), LatLng(bounds.north, bounds.east),
            LatLng(bounds.south, bounds.east), LatLng(bounds.south, bounds.west),
        ).map(map.projection::toScreenLocation)
        val left = (inset.left + margin).toFloat()
        val top = (inset.top + margin).toFloat()
        val right = (view.width - inset.right - margin).toFloat()
        val bottom = (view.height - inset.bottom - margin).toFloat()
        fun shift(low: Float, high: Float, from: Float, to: Float): Float = when {
            high - low > to - from -> (low + high) / 2 - (from + to) / 2
            low < from -> low - from
            high > to -> high - to
            else -> 0f
        }
        val dx = shift(corners.minOf { it.x }, corners.maxOf { it.x }, left, right)
        val dy = shift(corners.minOf { it.y }, corners.maxOf { it.y }, top, bottom)
        framed = true
        if (dx == 0f && dy == 0f) return
        if (positionStyle != null) runCatching { map.locationComponent.cameraMode = CameraMode.NONE }
        val center = map.projection.toScreenLocation(map.cameraPosition.target ?: return)
        val target = map.projection.fromScreenLocation(PointF(center.x + dx, center.y + dy))
        val update = CameraUpdateFactory.newLatLng(target)
        if (animates) map.animateCamera(update, FRAMING_MS) else map.moveCamera(update)
    }

    /** The person's move took the centre of the view somewhere else, rather
     * than turning or tilting the map about it. */
    private fun panned(map: MapLibreMap): Boolean {
        val from = movedFrom ?: return true
        val at = map.projection.toScreenLocation(from)
        val target = map.projection.toScreenLocation(map.cameraPosition.target ?: return false)
        val dx = at.x - target.x
        val dy = at.y - target.y
        return dx * dx + dy * dy >= density * density
    }

    /** Report the flat view left visible by the map controls. */
    private fun report(map: MapLibreMap) {
        if (view.width == 0 || view.height == 0) return
        val inset = insets()
        val left = inset.left.toFloat()
        val bottom = (view.height - inset.bottom).toFloat().coerceAtLeast(inset.top + 1f)
        val top = inset.top.toFloat()
        val right = (view.width - inset.right).toFloat().coerceAtLeast(left + 1)
        fun at(x: Float, y: Float): CampusMapPoint {
            val ground = map.projection.fromScreenLocation(PointF(x, y))
            return CampusMapPoint(latitude = ground.latitude, longitude = ground.longitude)
        }
        onCamera(
            CampusMapCamera(
                center = at((left + right) / 2, (top + bottom) / 2),
                topLeft = at(left, top),
                topRight = at(right, top),
                bottomRight = at(right, bottom),
                bottomLeft = at(left, bottom),
            ),
        )
    }

    /** MapLibre draws the blue dot itself, from Android's own location
     * service. `showsPosition` is true only once the permission is granted. */
    @SuppressLint("MissingPermission")
    private fun showPosition(map: MapLibreMap, style: Style) {
        val component = map.locationComponent
        runCatching {
            if (showsPosition) {
                if (positionStyle !== style) {
                    component.activateLocationComponent(LocationComponentActivationOptions.builder(context, style).build())
                    positionStyle = style
                    component.cameraMode = CameraMode.NONE
                    component.renderMode = RenderMode.NORMAL
                }
                if (!component.isLocationComponentEnabled) component.isLocationComponentEnabled = true
            } else if (positionStyle === style && component.isLocationComponentEnabled) {
                component.isLocationComponentEnabled = false
            }
        }
    }

    /** Where each mark is on screen now, for those in the visible part. */
    private fun place() {
        val map = map ?: return
        val inset = insets()
        val current = scene ?: return
        val placed = scenery?.marks.orEmpty().mapNotNull { mark ->
            val at = map.projection.toScreenLocation(LatLng(mark.point.latitude, mark.point.longitude))
            val inside = at.x >= inset.left && at.x <= view.width - inset.right &&
                at.y >= inset.top && at.y <= view.height - inset.bottom
            if (inside) PlacedMark(current.dataHash, current.levelId, mark, at.x.roundToInt(), at.y.roundToInt()) else null
        }
        onPlaced(placed)
    }

    private companion object {
        /** The span across a tap that measures the map's scale there. */
        const val SCALE_DP = 20f
        /** The page's control size, gap and side inset (`CampusMapScreen`). */
        const val CONTROL_DP = 44
        val CONTROL_GAP_DP = Theme.space4.value
        val PAGE_INSET_DP = Theme.space6.value
        /** Room between the visible part's edges and what a framing shows. */
        const val FRAMING_MARGIN_DP = 16
        const val FRAMING_MS = 400
        /** How the stack is seen: degrees from straight down. */
        const val STACK_TILT = 55.0
        /** OpenFreeMap's quiet styles and glyphs, asked for through the
         * API Worker (Homepage `workers/api/src/basemap.ts`), which redirects
         * to the provider so it can change without a release. */
        const val LIGHT_STYLE = "https://api.isctcomp.app/basemap/light"
        const val DARK_STYLE = "https://api.isctcomp.app/basemap/dark"
        const val GLYPHS = "https://api.isctcomp.app/basemap/fonts/{fontstack}/{range}.pbf"
        /** `resources/map-glyphs`, written by `scripts/android/map-glyphs.mjs`. */
        const val OFFLINE_GLYPHS = "asset://glyphs/{fontstack}/{range}.pbf"
    }
}
