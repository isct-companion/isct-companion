package app.isctcompanion.features.map

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.ui.graphics.toArgb
import app.isctcompanion.R
import app.isctcompanion.design.Palette
import kotlin.math.roundToInt

/** The flat style and raised floor canvas draw the same screen-sized icons. */
internal class FloorMapIcons(private val context: Context, val palette: Palette, private val density: Float) {
    val amenities = amenityDrawables.mapValues { (_, drawable) ->
        round(drawable, palette.ink.toArgb(), palette.surface.toArgb())
    }
    val entrance = round(R.drawable.campus_map_entrance, palette.accent.toArgb(), palette.surface.toArgb())
    val selectedEntrance = round(R.drawable.campus_map_entrance, palette.accentInk.toArgb(), palette.accent.toArgb())

    /** An icon on a 28 dp disc with a hairline rim, as iOS draws them. */
    private fun round(drawable: Int, tint: Int, fill: Int): Bitmap {
        val side = (ICON_DP * density).roundToInt()
        val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val center = side / 2f
        paint.color = fill
        canvas.drawCircle(center, center, center - density / 2, paint)
        paint.style = Paint.Style.STROKE
        paint.strokeWidth = density
        paint.color = palette.line.toArgb()
        canvas.drawCircle(center, center, center - density / 2, paint)
        val inset = (5 * density).roundToInt()
        context.getDrawable(drawable)?.mutate()?.apply {
            setTint(tint)
            setBounds(inset, inset, side - inset, side - inset)
            draw(canvas)
        }
        return bitmap
    }

    companion object {
        const val ICON_DP = 28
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
