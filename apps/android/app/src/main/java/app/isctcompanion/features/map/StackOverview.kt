package app.isctcompanion.features.map

import android.graphics.Paint
import android.graphics.RectF
import android.graphics.PointF
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.PathHitTester
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import app.isct.design.IsctTokens
import app.isctcompanion.core.CampusMapBounds
import app.isctcompanion.core.CampusMapLevel
import app.isctcompanion.core.CampusMapPoint
import app.isctcompanion.core.CampusMapPolygon
import app.isctcompanion.core.CampusMapScene
import app.isctcompanion.core.CampusMapStackHit
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.maps.MapLibreMap
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.log2
import kotlin.math.sin
import kotlin.math.tan

/** Local tangent plane about the SDK camera target, in metres. A point at
 * height h is drawn at the SDK projection of the ground on the same ray. */
internal class Sight(val map: MapLibreMap, val target: LatLng, height: Int) {
    val focal = height / (2 * tan(Math.toRadians(map.cameraPosition.fov) / 2))
    val east = cos(Math.toRadians(target.latitude)) * EAST_METRES
    private val center = map.projection.toScreenLocation(target)
    private val across = map.projection.fromScreenLocation(PointF(center.x + 20f, center.y))
    val distance = focal * target.distanceTo(across) / 20
    private val pitch = Math.toRadians(map.cameraPosition.tilt)
    private val bearing = Math.toRadians(map.cameraPosition.bearing)
    private val altitude = distance * cos(pitch)
    private val eyeX = -distance * sin(pitch) * sin(bearing)
    private val eyeY = -distance * sin(pitch) * cos(bearing)

    fun project(point: CampusMapPoint, h: Double): Offset? {
        if (h >= altitude) return null
        val scale = altitude / (altitude - h)
        val x = eyeX + ((point.longitude - target.longitude) * east - eyeX) * scale
        val y = eyeY + ((point.latitude - target.latitude) * NORTH_METRES - eyeY) * scale
        val px = map.projection.toScreenLocation(LatLng(target.latitude + y / NORTH_METRES, target.longitude + x / east))
        return Offset(px.x, px.y)
    }
}

internal const val EAST_METRES = 111_320.0
internal const val NORTH_METRES = 110_574.0

/** Fit each corner at both extreme heights in the padded viewport. At a
 * fixed pitch and bearing the depth of a corner is distance + forward:
 * its projected offset is focal * (right, up) / depth. */
internal fun fitOverview(
    map: MapLibreMap, width: Int, height: Int, padding: IntArray,
    bounds: CampusMapBounds, levels: List<CampusMapLevel>, pitchDegrees: Double,
): CameraPosition? {
    val camera = map.cameraPosition
    val sight = Sight(map, camera.target ?: return null, height)
    val center = LatLng((bounds.north + bounds.south) / 2, (bounds.east + bounds.west) / 2)
    val halfX = (bounds.east - bounds.west) * cos(Math.toRadians(center.latitude)) * EAST_METRES / 2
    val halfY = (bounds.north - bounds.south) * NORTH_METRES / 2
    val halfW = (width - padding[0] - padding[2]) / 2.0
    val halfH = (height - padding[1] - padding[3]) / 2.0
    val pitch = Math.toRadians(pitchDegrees)
    val bearing = Math.toRadians(camera.bearing)
    var distance = 0.0
    for (z in listOf(levels.first().baseM, levels.last().baseM)) {
        for (x in listOf(-halfX, halfX)) for (y in listOf(-halfY, halfY)) {
            val ahead = x * sin(bearing) + y * cos(bearing)
            val right = x * cos(bearing) - y * sin(bearing)
            val forward = ahead * sin(pitch) - z * cos(pitch)
            val up = ahead * cos(pitch) + z * sin(pitch)
            distance = maxOf(distance, sight.focal * maxOf(abs(right) / halfW, abs(up) / halfH) - forward)
        }
        // The overlay projects to the ground; even the roof must be below the eye.
        distance = maxOf(distance, (z + 1) / cos(pitch))
    }
    val latitudeScale = cos(Math.toRadians(center.latitude)) / cos(Math.toRadians(sight.target.latitude))
    return CameraPosition.Builder(camera).target(center).tilt(pitchDegrees)
        .padding(DoubleArray(4) { padding[it].toDouble() })
        .zoom(camera.zoom + log2(sight.distance * latitudeScale / distance)).build()
}

internal data class FloorPlate(
    val paths: List<Path>, val title: String, val label: Offset?, val selected: Boolean,
    val street: Boolean, val entered: Boolean, val dashed: Boolean,
)

internal data class StackPicture(
    val page: ULong, val revision: ULong, val hash: String, val level: String?,
    val floors: List<FloorPlate>, val ground: List<Path>, val plan: StackFloorPlan.Projected?,
) {
    // Text bounds are published with this picture by the Canvas that measured them.
    val captions = mutableListOf<RectF>()

    fun matches(scene: CampusMapScene) = scene.stacked && page == scene.page && revision == scene.revision &&
        hash == scene.dataHash && level == scene.levelId

    fun hit(at: Offset, map: MapLibreMap): CampusMapStackHit {
        val tester = PathHitTester()
        fun covers(path: Path): Boolean {
            if (!path.getBounds().contains(at)) return false
            tester.updatePath(path)
            return at in tester
        }
        val onFloor = floors.firstOrNull { it.selected }?.paths.orEmpty().any(::covers)
        plan?.hit(at.x, at.y, onFloor)?.let { return it }
        if (onFloor || captions.any { it.contains(at.x, at.y) } || ground.any(::covers) ||
            floors.any { !it.selected && it.paths.any(::covers) }
        ) return CampusMapStackHit.Covered
        val point = map.projection.fromScreenLocation(PointF(at.x, at.y))
        return CampusMapStackHit.Ground(CampusMapPoint(point.latitude, point.longitude))
    }
}

internal class StackLayout(
    private val floors: List<FloorPlate>,
    private val ground: List<Path>,
    private val plan: StackFloorPlan.Layout?,
) {
    fun picture(scene: CampusMapScene, selection: StackFloorPlan.Selection?) = StackPicture(
        scene.page, scene.revision, scene.dataHash, scene.levelId, floors, ground, selection?.let { plan?.select(it) },
    )

    companion object {
        fun project(scene: CampusMapScene, map: MapLibreMap, height: Int, visible: RectF, plan: StackFloorPlan?, density: Float, fontPx: Float): StackLayout? {
            val sight = Sight(map, map.cameraPosition.target ?: return null, height)
            fun plate(polygons: List<CampusMapPolygon>, z: Double): Pair<List<Path>, Offset?> {
                var label: Offset? = null
                val paths = polygons.mapNotNull { polygon ->
                    val path = Path().apply { fillType = PathFillType.EvenOdd }
                    for (ring in polygon.rings) {
                        for ((index, point) in ring.withIndex()) {
                            val at = sight.project(point, z) ?: return@mapNotNull null
                            if (index == 0) path.moveTo(at.x, at.y) else path.lineTo(at.x, at.y)
                            if (at.x > (label?.x ?: Float.NEGATIVE_INFINITY)) label = at
                        }
                        path.close()
                    }
                    path
                }
                return paths to label
            }
            val floors = scene.levels.asReversed().map { level ->
                val (paths, label) = plate(level.outline, level.baseM)
                FloorPlate(paths, level.name, label, level.id == scene.levelId, level.street, level.entered,
                    !level.hasPlan || level.baseM < 0)
            }
            val selected = scene.levels.firstOrNull { it.plan != null }
            return StackLayout(floors, plate(scene.stackGround, 0.0).first,
                selected?.let { plan?.project(sight, it.baseM, visible, density, fontPx) })
        }
    }
}

@Composable
internal fun StackDrawing(picture: StackPicture?, icons: FloorMapIcons, onDrawn: (StackPicture) -> Unit) {
    if (picture == null) return
    val colors = Theme.colors
    val fontSize = MaterialTheme.typography.labelSmall.fontSize
    val entrance = t("campusMap.entrance")
    Canvas(Modifier.fillMaxSize()) {
        val dash = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))
        val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = fontSize.toPx() }
        fun border(floor: FloorPlate, color: Color) {
            val stroke = Stroke(width = 1.dp.toPx(), pathEffect = if (floor.dashed) dash else null)
            for (path in floor.paths) drawPath(path, color, style = stroke)
        }
        picture.captions.clear()
        for (floor in picture.floors) {
            if (floor.street) for (path in picture.ground) {
                drawPath(path, colors.bg.copy(alpha = IsctTokens.mapContextFill.toFloat()))
                drawPath(path, colors.line.copy(alpha = IsctTokens.mapContextInk.toFloat()), style = Stroke(width = 1.dp.toPx()))
            }
            val edge = if (floor.selected) colors.accent else colors.muted.copy(alpha = IsctTokens.mapContextInk.toFloat())
            if (!floor.selected || picture.plan == null) {
                val fill = colors.surface.copy(alpha = if (floor.selected) 1f else IsctTokens.mapContextFill.toFloat())
                for (path in floor.paths) drawPath(path, fill)
                border(floor, edge)
            }
            floor.label?.let { at ->
                text.color = edge.toArgb()
                val title = if (floor.entered) "${floor.title} · $entrance" else floor.title
                drawContext.canvas.nativeCanvas.drawText(title, at.x, at.y, text)
                picture.captions.add(RectF(at.x, at.y + text.ascent(), at.x + text.measureText(title), at.y + text.descent()))
            }
        }
        picture.plan?.draw(drawContext.canvas.nativeCanvas, icons, density, fontSize.toPx()) {
            border(picture.floors.first { it.selected }, colors.accent)
        }
        onDrawn(picture)
    }
}
