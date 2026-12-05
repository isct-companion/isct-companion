package app.isctcompanion.features.map

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.ui.graphics.toArgb
import app.isctcompanion.R
import app.isctcompanion.core.CampusMapAmenityTone
import app.isctcompanion.core.CampusMapMarkKind
import app.isctcompanion.design.Palette
import kotlin.math.roundToInt

/** The flat style and raised floor canvas draw the same screen-sized icons. */
internal class FloorMapIcons(private val context: Context, val palette: Palette, private val density: Float) {
    private val amenities = mutableMapOf<String, Bitmap>()

    fun amenity(kind: CampusMapMarkKind.Amenity): Bitmap = amenities.getOrPut(kind.key) {
        val fill = when (kind.tone) {
            CampusMapAmenityTone.AED -> palette.danger
            CampusMapAmenityTone.RESTROOM -> palette.accent
            CampusMapAmenityTone.STAY -> palette.ok
            CampusMapAmenityTone.PASSAGE -> palette.muted
        }
        badge(amenityDrawables.getValue(kind.key), android.graphics.Color.WHITE, fill.toArgb(), kind.tone)
    }

    val entrance = badge(R.drawable.campus_map_entrance, palette.accent.toArgb(), palette.surface.toArgb())
    val selectedEntrance = badge(R.drawable.campus_map_entrance, palette.accentInk.toArgb(), palette.accent.toArgb())

    private fun badge(drawable: Int, tint: Int, fill: Int, tone: CampusMapAmenityTone? = null): Bitmap {
        val side = sidePx(tone, density)
        val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val rim = if (tone == null) density else 1.5f * density
        val edge = rim / 2
        val radius = if (tone == null) side / 2f else side * 0.26f
        paint.color = fill
        canvas.drawRoundRect(edge, edge, side - edge, side - edge, radius, radius, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = rim
        paint.color = (if (tone == null) palette.line else palette.surface).toArgb()
        canvas.drawRoundRect(edge, edge, side - edge, side - edge, radius, radius, paint)
        val inset = (side * 0.18f).roundToInt()
        context.getDrawable(drawable)?.mutate()?.apply {
            setTint(tint)
            setBounds(inset, inset, side - inset, side - inset)
            draw(canvas)
        }
        return bitmap
    }

    companion object {
        fun sidePx(tone: CampusMapAmenityTone?, density: Float): Int =
            ((if (tone == CampusMapAmenityTone.PASSAGE) 24 else 28) * density).roundToInt()
    }
}

/** The drawable of each amenity, by Core's amenity key; the same pictures
 * iOS holds as `CampusMap/<key>`. */
private val amenityDrawables = mapOf(
    "aed" to R.drawable.campus_map_aed,
    "calm-down" to R.drawable.campus_map_calm_down,
    "elevator" to R.drawable.campus_map_elevator,
    "lounge" to R.drawable.campus_map_lounge,
    "lounge-international" to R.drawable.campus_map_lounge_international,
    "lounge-women" to R.drawable.campus_map_lounge_women,
    "rest-room" to R.drawable.campus_map_rest_room,
    "restroom" to R.drawable.campus_map_restroom,
    "restroom-accessible" to R.drawable.campus_map_restroom_accessible,
    "restroom-female" to R.drawable.campus_map_restroom_female,
    "restroom-male" to R.drawable.campus_map_restroom_male,
    "stairs" to R.drawable.campus_map_stairs,
    "study-room" to R.drawable.campus_map_study_room,
)
