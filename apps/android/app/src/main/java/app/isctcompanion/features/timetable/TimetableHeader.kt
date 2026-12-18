package app.isctcompanion.features.timetable

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import app.isctcompanion.core.TimetableWeek
import app.isctcompanion.core.TimetableYear
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.CountingText
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.LocalModel
import java.time.LocalDate

/** The week chip, 今日 and the quarter export above the week's date range,
 * which rolls on one line across the full width. Weeks change by swiping
 * the grid; the chip and the range open the week picker. */
@Composable
internal fun TimetableHeader(
    monday: LocalDate,
    /** The days from Monday the week shows. */
    days: Int,
    year: TimetableYear?,
    term: String?,
    openPicker: () -> Unit,
    toToday: () -> Unit,
    /** Opens a new weekly event for today. */
    addEvent: () -> Unit,
) {
    val atThisWeek = monday == LocalModel.current.timetableMonday
    Column(
        Modifier.fillMaxWidth().padding(top = Theme.space6, start = Theme.space2, end = Theme.space2),
        verticalArrangement = Arrangement.spacedBy(Theme.space3),
    ) {
        // One row: the chip takes what the actions leave and ellipsizes a
        // label that does not fit, so the export stays at the trailing edge.
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Box(Modifier.weight(1f)) {
                WeekChip(weekChip(year, year?.weeks?.firstOrNull { it.monday == Format.civil(monday) }), openPicker)
            }
            Actions(term, atThisWeek, toToday, addEvent)
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val typography = MaterialTheme.typography
            val style = typography.headlineLarge.tabular().copy(
                fontWeight = FontWeight.Bold,
                lineHeight = TextUnit.Unspecified,
            )
            val range = weekDateRange(monday, days)
            CountingText(
                range,
                Modifier
                    .clickable(role = Role.Button, onClickLabel = t("timetable.chooseAWeek"), onClick = openPicker)
                    // Read as one range, not figure by rolling figure.
                    .clearAndSetSemantics { contentDescription = range },
                style = style,
                color = Theme.colors.ink,
                fontSize = rollingSize(style, constraints.maxWidth, typography.bodySmall.fontSize),
                countsDown = false,
            )
        }
    }
}

/** The way into the week picker, a secondary button. */
@Composable
private fun WeekChip(label: String, openPicker: () -> Unit) {
    // The week stays the spoken name; choosing one is what a tap does.
    ActionButton(
        label, openPicker,
        level = ButtonLevel.Secondary,
        icon = Icons.Rounded.CalendarMonth,
        onClickLabel = t("timetable.chooseAWeek"),
    )
}

@Composable
private fun Actions(term: String?, atThisWeek: Boolean, toToday: () -> Unit, addEvent: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        // 今日 rests while this week is shown, which doubles as "you are here".
        ActionButton(
            t("common.today"), toToday,
            Modifier.semantics { contentDescription = t("timetable.backToThisWeek") },
            level = ButtonLevel.Secondary,
            enabled = !atThisWeek,
        )
        IconButton(
            onClick = addEvent,
            colors = IconButtonDefaults.iconButtonColors(contentColor = Theme.colors.accent),
        ) {
            Icon(Icons.Rounded.Add, t("courses.newWeeklyEvent"))
        }
        ExportButton(term)
    }
}

/** The largest size, from [style]'s down to [floor], at which the range fits
 * [width] at its widest moment: each rolling figure keeps its own slot and,
 * mid-roll, takes the wider of its two figures, so the longest form of the
 * range is sized with its widest figure in every slot. Every week shares
 * that size, so neither a month change nor a roll cuts the end off. */
@Composable
private fun rollingSize(style: TextStyle, width: Int, floor: TextUnit): TextUnit {
    val measurer = rememberTextMeasurer()
    return remember(style, width, floor, measurer) {
        val longest = weekDateRange(LocalDate.of(2026, 12, 14))
        val figures = longest.toSet().map(Char::toString)
        generateSequence(style.fontSize.value) { it - 1f }
            .takeWhile { it >= floor.value }
            .map { it.sp }
            .firstOrNull { size ->
                figures.maxOf { measurer.measure(it, style.copy(fontSize = size)).size.width } * longest.length <= width
            }
            ?: floor
    }
}

/** "3Q 第 2 週", from Core's week list; between quarters, 休み. The year
 * shows only for a week the calendar does not name, so the chip is never
 * empty; the picker's title names the year. */
private fun weekChip(year: TimetableYear?, week: TimetableWeek?): String {
    year ?: return t("common.timetable")
    return week?.let { weekLabel(it, year) } ?: t("timetable.academicYear", "year" to year.year)
}

/** Monday to the week's last shown day: Friday, or a weekend day the week
 * shows ([days] from Monday). */
internal fun weekDateRange(monday: LocalDate, days: Int = 5): String {
    val last = monday.plusDays(days - 1L)
    return "${Format.shownDate(monday)} – ${Format.shownDate(last)}"
}
