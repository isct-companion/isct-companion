package app.isctcompanion.features.map

import androidx.annotation.Keep
import androidx.compose.ui.graphics.Color
import app.isctcompanion.core.CampusMapScene
import org.maplibre.android.maps.Style
import org.maplibre.android.style.layers.CustomLayer

/** The reference rim belongs to this style. Room selections keep the same host. */
internal class OutlineProbe(private val style: Style, private val color: Color) {
    private var floor: Pair<String, String>? = null

    fun show(scene: CampusMapScene?) {
        val stack = scene?.takeIf { it.stacked }
        val level = stack?.let { frame -> frame.levels.firstOrNull { it.id == frame.levelId } }
        val next = if (stack != null && level != null) stack.dataHash to level.id else null
        if (floor == next) return
        if (floor != null) style.removeLayer(LAYER)
        floor = next
        if (level == null) return

        val segments = buildList {
            for (polygon in level.outline) for (ring in polygon.rings) {
                if (ring.isEmpty()) continue
                var from = ring.last()
                for (to in ring) {
                    if (from != to) {
                        add(from.longitude)
                        add(from.latitude)
                        add(to.longitude)
                        add(to.latitude)
                    }
                    from = to
                }
            }
        }
        val host = OutlineHost.create(segments.toDoubleArray(), level.baseM, color.red, color.green, color.blue)
        style.addLayer(CustomLayer(LAYER, host))
    }

    private companion object {
        const val LAYER = "campus-frame-reference"
    }
}

@Keep
private object OutlineHost {
    init {
        System.loadLibrary("campus_outline")
    }

    external fun create(segments: DoubleArray, meters: Double, red: Float, green: Float, blue: Float): Long
}
