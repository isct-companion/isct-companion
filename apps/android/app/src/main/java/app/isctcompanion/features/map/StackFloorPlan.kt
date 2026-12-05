package app.isctcompanion.features.map

import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import androidx.compose.ui.graphics.toArgb
import app.isctcompanion.core.CampusMapLayer
import app.isctcompanion.core.CampusMapStackHit
import app.isctcompanion.core.CampusMapMark
import app.isctcompanion.core.CampusMapFloorPlan
import app.isctcompanion.core.CampusMapLayerRole
import app.isctcompanion.core.CampusMapMarkKind
import app.isctcompanion.core.CampusMapPoint
import app.isctcompanion.core.CampusMapPolygon
import kotlin.math.cos
import kotlin.math.hypot

/** One cached native path per Core layer in floor-local metres. Only the
 * four corners need the SDK camera projection when the person moves it. */
internal class StackFloorPlan(plan: CampusMapFloorPlan, outline: List<CampusMapPolygon>) {
    private val bounds = plan.bounds
    private val east = EAST_METRES * cos(Math.toRadians((bounds.north + bounds.south) / 2))
    private val width = ((bounds.east - bounds.west) * east).toFloat()
    private val height = ((bounds.north - bounds.south) * NORTH_METRES).toFloat()
    private val rectangle = floatArrayOf(0f, 0f, width, 0f, width, height, 0f, height)
    private val corners = listOf(
        CampusMapPoint(bounds.north, bounds.west), CampusMapPoint(bounds.north, bounds.east),
        CampusMapPoint(bounds.south, bounds.east), CampusMapPoint(bounds.south, bounds.west),
    )
    private fun x(p: CampusMapPoint) = ((p.longitude - bounds.west) * east).toFloat()
    private fun y(p: CampusMapPoint) = ((bounds.north - p.latitude) * NORTH_METRES).toFloat()

    class Ink(val path: Path, val role: CampusMapLayerRole, val width: Float)
    private val groups: List<Ink> = buildList {
        add(Ink(path(outline, emptyList()), CampusMapLayerRole.LEVEL_OUTLINE, 0f))
        for (layer in plan.layers) {
            if (layer.role != CampusMapLayerRole.HIGHLIGHT) add(ink(layer))
        }
    }
    private fun ink(layer: CampusMapLayer) = Ink(path(layer.polygons, layer.lines), layer.role, layer.widthM.toFloat())

    class Selection(val highlightId: String?, val highlight: Ink?, val labels: List<CampusMapMark>)

    fun select(plan: CampusMapFloorPlan, previous: Selection?): Selection {
        val layer = plan.layers.firstOrNull { it.role == CampusMapLayerRole.HIGHLIGHT }
        val highlight = if (layer?.id == previous?.highlightId) previous?.highlight else layer?.let(::ink)
        return Selection(layer?.id, highlight, plan.labels)
    }

    private val labels = plan.labels
    private val labelCenters = FloatArray(labels.size * 2).also { coords ->
        labels.forEachIndexed { i, mark ->
            coords[i * 2] = x(mark.point)
            coords[i * 2 + 1] = y(mark.point)
        }
    }
    data class Label(val mark: CampusMapMark, val box: RectF, val baseline: Float)

    private fun path(polygons: List<CampusMapPolygon>, lines: List<List<CampusMapPoint>>) = Path().apply {
        fillType = Path.FillType.EVEN_ODD
        fun append(points: List<CampusMapPoint>, closed: Boolean) {
            for ((i, p) in points.withIndex()) {
                if (i == 0) moveTo(x(p), y(p)) else lineTo(x(p), y(p))
            }
            if (closed) close()
        }
        for (polygon in polygons) for (ring in polygon.rings) append(ring, true)
        for (line in lines) append(line, false)
    }

    fun project(sight: Sight, altitude: Double, viewport: RectF, density: Float, fontPx: Float): Layout? {
        val pixels = FloatArray(8)
        for ((i, corner) in corners.withIndex()) {
            val at = sight.project(corner, altitude) ?: return null
            pixels[2 * i] = at.x
            pixels[2 * i + 1] = at.y
        }
        val matrix = Matrix()
        if (!matrix.setPolyToPoly(rectangle, 0, pixels, 0, 4)) return null
        val scale = hypot(pixels[2] - pixels[0], pixels[3] - pixels[1]) / width
        return Layout(matrix, scale, labelBounds(matrix, viewport, density, fontPx))
    }

    private fun labelBounds(matrix: Matrix, viewport: RectF, density: Float, fontPx: Float): Map<String, Label> {
        val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = fontPx }
        val metrics = text.fontMetrics
        val coords = labelCenters.copyOf()
        matrix.mapPoints(coords)
        val candidates = mutableMapOf<String, Label>()
        for ((i, mark) in labels.withIndex()) {
            val x = coords[2 * i]
            val y = coords[2 * i + 1]
            if (!viewport.contains(x, y)) continue
            val baseline = y - (metrics.ascent + metrics.descent) / 2
            val box = when (val kind = mark.kind) {
                is CampusMapMarkKind.Room -> {
                    val half = text.measureText(kind.label) / 2 + density
                    RectF(x - half, baseline + metrics.ascent, x + half, baseline + metrics.descent)
                }
                is CampusMapMarkKind.Amenity -> {
                    val half = FloorMapIcons.sidePx(kind.tone, density) / 2f
                    RectF(x - half, y - half, x + half, y + half)
                }
                else -> continue
            }
            candidates[mark.id] = Label(mark, box, baseline)
        }
        return candidates
    }

    inner class Layout(private val matrix: Matrix, private val scale: Float, private val candidates: Map<String, Label>) {
        fun select(selection: Selection): Projected {
            val visible = mutableListOf<Label>()
            // Core orders selected rooms first. Changing priority can also uncover a neighbour.
            for (mark in selection.labels) {
                val candidate = candidates[mark.id] ?: continue
                if (visible.none { RectF.intersects(it.box, candidate.box) }) {
                    visible.add(if (mark == candidate.mark) candidate else candidate.copy(mark = mark))
                }
            }
            return Projected(matrix, scale, visible, selection.highlight)
        }
    }

    inner class Projected(private val matrix: Matrix, private val scale: Float, val labels: List<Label>, private val highlight: Ink?) {
        fun hit(x: Float, y: Float, onFloor: Boolean): CampusMapStackHit? {
            val mark = labels.firstOrNull { it.box.contains(x, y) }?.mark
            when (val kind = mark?.kind) {
                is CampusMapMarkKind.Room -> return CampusMapStackHit.Label(kind.unitId)
                is CampusMapMarkKind.Amenity -> return CampusMapStackHit.Amenity
                else -> Unit
            }
            if (!onFloor) return null
            val inverse = Matrix()
            if (!matrix.invert(inverse)) return null
            val local = floatArrayOf(x, y)
            inverse.mapPoints(local)
            if (!local.all { it.isFinite() }) return null
            val point = CampusMapPoint(bounds.north - local[1] / NORTH_METRES, bounds.west + local[0] / east)
            return CampusMapStackHit.Floor(point)
        }

        fun draw(canvas: Canvas, icons: FloorMapIcons, density: Float, fontPx: Float, drawBorder: () -> Unit) {
            val colors = icons.palette
            val ink = Paint(Paint.ANTI_ALIAS_FLAG).apply { strokeJoin = Paint.Join.ROUND }
            val saved = canvas.save()
            canvas.concat(matrix)
            fun drawGroup(group: Ink) {
                val fill = when (group.role) {
                    CampusMapLayerRole.LEVEL_OUTLINE -> colors.surface
                    CampusMapLayerRole.CLASSROOM -> colors.surface2
                    CampusMapLayerRole.HIGHLIGHT -> colors.accent.copy(alpha = 0.35f)
                    else -> null
                }
                if (fill != null) {
                    ink.style = Paint.Style.FILL
                    ink.color = fill.toArgb()
                    canvas.drawPath(group.path, ink)
                }
                val (edge, minimum) = when (group.role) {
                    CampusMapLayerRole.CLASSROOM -> colors.accent to 0.7f
                    CampusMapLayerRole.HIGHLIGHT -> colors.accent to 1.5f
                    CampusMapLayerRole.WALL_LINE -> colors.ink to 0.7f
                    CampusMapLayerRole.DETAIL_LINE -> colors.muted to 0.35f
                    else -> return
                }
                ink.style = Paint.Style.STROKE
                ink.strokeWidth = maxOf(group.width, minimum * density / scale)
                ink.color = edge.toArgb()
                canvas.drawPath(group.path, ink)
            }
            groups.forEach(::drawGroup)
            highlight?.let(::drawGroup)
            canvas.restoreToCount(saved)
            drawBorder()

            ink.style = Paint.Style.FILL
            ink.isFilterBitmap = true
            ink.textSize = fontPx
            ink.textAlign = Paint.Align.CENTER
            for (label in labels) {
                when (val kind = label.mark.kind) {
                    is CampusMapMarkKind.Room -> {
                        ink.color = colors.surface.copy(alpha = 0.85f).toArgb()
                        canvas.drawRect(label.box, ink)
                        ink.color = colors.ink.toArgb()
                        canvas.drawText(kind.label, label.box.centerX(), label.baseline, ink)
                    }
                    is CampusMapMarkKind.Amenity -> {
                        ink.alpha = 255
                        canvas.drawBitmap(icons.amenity(kind), null, label.box, ink)
                    }
                    else -> Unit
                }
            }
        }
    }
}
