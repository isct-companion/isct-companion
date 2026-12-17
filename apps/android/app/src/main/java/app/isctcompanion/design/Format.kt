package app.isctcompanion.design

import app.isctcompanion.core.CountdownUnit
import app.isctcompanion.core.DeadlineState
import app.isctcompanion.core.TaskDeadlineView
import app.isctcompanion.shared.screenNow
import java.text.NumberFormat
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.time.temporal.ChronoUnit
import kotlin.math.ceil

/** School dates are Tokyo dates wherever the phone is. */
val Tokyo: ZoneId = ZoneId.of("Asia/Tokyo")

/** Text formatting of Core's timestamps. Urgency (`tone`) comes from Core; the
 * shell only turns times into words, in the UI language. */
object Format {
    /** `木`, `Thu`, `周四` */
    fun weekday(date: LocalDate): String =
        date.dayOfWeek.getDisplayName(TextStyle.SHORT_STANDALONE, Localizer.locale)

    /** A weekday as Core numbers them, from Sunday (0). */
    fun weekday(day: Int): String =
        java.time.DayOfWeek.of(if (day.coerceIn(0, 6) == 0) 7 else day.coerceIn(0, 6))
            .getDisplayName(TextStyle.SHORT_STANDALONE, Localizer.locale)

    fun date(raw: String?): Instant? =
        raw?.let { runCatching { OffsetDateTime.parse(it).toInstant() }.getOrNull() }

    fun civilDate(civil: String): LocalDate? = runCatching { LocalDate.parse(civil) }.getOrNull()

    fun civil(date: LocalDate): String = date.toString()

    /** A complete Tokyo date as it is shown, `2026/11/29`: slashes, so a dash
     * only ever joins a range. Stored and compared dates stay ISO ([civil]). */
    fun shownDate(date: LocalDate): String = shownDate(civil(date))

    /** `2026/11/29` from a civil date, `2026/11` from a civil month. */
    fun shownDate(civil: String): String = civil.replace('-', '/')

    /** RFC 3339 in Tokyo time, as Core expects `now`. */
    fun timestamp(instant: Instant): String =
        DateTimeFormatter.ISO_OFFSET_DATE_TIME.format(instant.atZone(Tokyo).truncatedTo(ChronoUnit.SECONDS))

    fun tokyo(instant: Instant): ZonedDateTime = instant.atZone(Tokyo)

    fun today(now: Instant = screenNow()): LocalDate = tokyo(now).toLocalDate()

    /** A complete Tokyo date followed by the localized weekday. */
    fun dayTitle(civil: String): String = civilDate(civil)?.let(::dayTitle).orEmpty()

    private fun dayTitle(date: LocalDate): String = "${shownDate(date)} (${weekday(date)})"

    /** `3Q` from a term id such as `2026-3Q`. */
    fun quarter(term: String): String = term.split("-").lastOrNull() ?: term

    /** `H:MM` in Tokyo time. */
    fun time(instant: Instant): String {
        val at = tokyo(instant)
        return "%d:%02d".format(at.hour, at.minute)
    }

    /** When something waited for comes: `14:05`, with its day once that is
     * more than half a day away. */
    fun clock(raw: String?, now: Instant = screenNow()): String? {
        val at = date(raw) ?: return null
        val far = Duration.between(now, at).abs() > Duration.ofHours(12)
        return if (far) "${dayTitle(tokyo(at).toLocalDate())} ${time(at)}" else time(at)
    }

    /** A catalog text, with the time it names (`{{time}}`) when it names one. */
    fun waits(key: String, until: String?): String =
        clock(until)?.let { t(key, "time" to it) } ?: t(key)

    /** `今日 23:59`, `Tomorrow 23:59`, `2026/10/18 (Sun) 23:59` */
    fun due(raw: String?, now: Instant = screenNow()): String {
        val due = date(raw) ?: return t("common.noDeadline")
        val day = tokyo(due).toLocalDate()
        val today = today(now)
        val time = time(due)
        return when (day) {
            today -> t("format.todayTime", "time" to time)
            today.plusDays(1) -> t("format.tomorrowTime", "time" to time)
            else -> "${dayTitle(day)} $time"
        }
    }

    /** Minutes until `instant`, rounded up so "1 min left" lasts until the minute. */
    fun minutes(until: Instant, now: Instant): Int =
        ceil((until.toEpochMilli() - now.toEpochMilli()) / 60_000.0).toInt()

    fun countdown(display: TaskDeadlineView): String {
        val number = NumberFormat.getIntegerInstance(Localizer.locale)
        val duration = display.units.joinToString(" ") { component ->
            val key = when (component.unit) {
                CountdownUnit.DAYS -> "format.durationDays"
                CountdownUnit.HOURS -> "format.durationHours"
                CountdownUnit.MINUTES -> "format.countdownMinutes"
                CountdownUnit.SECONDS -> "format.countdownSeconds"
            }
            t(key, "count" to number.format(component.count.toLong()))
        }
        val key = if (display.state == DeadlineState.OVERDUE) "deadlineText.durationAgo" else "format.countdownRemaining"
        return t(key, "duration" to duration)
    }

    /** `3–4限`, `Periods 3–4` */
    fun periods(value: ByteArray?): String? {
        if (value == null || value.size != 2) return null
        val first = value[0].toUByte()
        val last = value[1].toUByte()
        return t("format.periodsRange", "range" to if (first == last) "$first" else "$first–$last")
    }
}
