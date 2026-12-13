package app.isctcompanion.design

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import app.isctcompanion.core.LabelTime
import app.isctcompanion.core.TimeForm
import java.time.Instant
import kotlinx.coroutines.delay

/** The text of a Core label [key] that names a moment: Core says how the key
 * takes it ([form]) and from when it reads as relative
 * ([LabelTime.relativeFrom]); this only compares that with the display clock
 * and counts down (sign-in-copy-final.md, "Time"). */
fun timedText(
    key: String,
    form: TimeForm,
    time: LabelTime?,
    vararg values: Pair<String, Any>,
    now: Instant = Instant.now(),
): String {
    val at = Format.date(time?.at)
    if (time == null || at == null || form == TimeForm.NONE) return t(key, *values)
    val left = at.toEpochMilli() - now.toEpochMilli()
    return when (form) {
        TimeForm.SECONDS -> t(key, *values, "seconds" to maxOf(0L, ceilDiv(left, 1_000)))
        TimeForm.MOMENT -> {
            val from = Format.date(time.relativeFrom)
            val isRelative = from != null && !now.isBefore(from)
            val form = if (isRelative) "in" else "at"
            val full = variant(key, form)
            t(full, *values, form to (if (isRelative) relative(left) else clock(at, now)))
        }
        TimeForm.NONE -> t(key, *values)
    }
}

/** The key's `.in` or `.at` form. */
private fun variant(key: String, form: String): String = listOf(key, form).joinToString(".")

private fun ceilDiv(value: Long, by: Long): Long = Math.floorDiv(value + by - 1, by)

private fun relative(left: Long): String =
    if (left < 60_000) t("common.time.inSeconds", "count" to maxOf(0L, ceilDiv(left, 1_000)))
    else t("common.time.inMinutes", "count" to ceilDiv(left, 60_000))

private fun clock(at: Instant, now: Instant): String =
    if (Format.today(at) == Format.today(now)) t("common.time.today", "clock" to Format.time(at))
    else t("common.time.onDay", "day" to Format.dayTitle(Format.civil(Format.today(at))), "clock" to Format.time(at))

/** The display clock for a view showing [time]: it moves every second while
 * there is one, so the countdown moves; without one it stays put. */
@Composable
fun rememberLabelNow(time: LabelTime?): Instant {
    var now by remember { mutableStateOf(Instant.now()) }
    LaunchedEffect(time) {
        while (time != null) {
            now = Instant.now()
            delay(1_000)
        }
    }
    return now
}
