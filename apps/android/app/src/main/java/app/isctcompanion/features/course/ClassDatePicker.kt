package app.isctcompanion.features.course

import app.isctcompanion.design.classDay
import app.isctcompanion.design.name
import app.isctcompanion.design.lessonTitle
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import app.isctcompanion.core.ClassDaysView
import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.LessonContent
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.RowDivider
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import app.isctcompanion.design.tapClearsFocus
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

@Composable
private fun ClassWhen(lesson: ClassLesson, modifier: Modifier = Modifier) {
    val off = !lesson.takesPlace
    Column(modifier) {
        Text(
            classDay(lesson), style = MaterialTheme.typography.bodyLarge.tabular(),
            fontWeight = if (lesson.held || off) FontWeight.Normal else FontWeight.Medium,
            color = if (lesson.held || off) Theme.colors.muted else Theme.colors.ink,
            textDecoration = if (off) TextDecoration.LineThrough else null,
        )
        Text(
            "${lesson.startTime}–${lesson.endTime}", style = MaterialTheme.typography.bodySmall.tabular(),
            color = Theme.colors.muted,
        )
    }
}

/** A day of the course's quarters without a class yet. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AddClassDateDialog(view: ClassDaysView, pick: (String) -> Unit, onDismiss: () -> Unit) {
    val from = view.classFrom?.let(LocalDate::parse)
    val to = view.classTo?.let(LocalDate::parse)
    val taken = view.takenDates.toSet()
    val day = { millis: Long -> Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate() }
    val state = rememberDatePickerState(
        initialSelectedDateMillis = null,
        selectableDates = object : SelectableDates {
            override fun isSelectableDate(utcTimeMillis: Long): Boolean {
                val date = day(utcTimeMillis)
                return (from == null || date >= from) && (to == null || date <= to) && date.toString() !in taken
            }

            override fun isSelectableYear(year: Int): Boolean =
                (from == null || year >= from.year) && (to == null || year <= to.year)
        },
    )
    DatePickerDialog(
        onDismissRequest = onDismiss,
        // The date can be typed too.
        modifier = Modifier.tapClearsFocus(),
        confirmButton = {
            TextButton(
                enabled = state.selectedDateMillis != null,
                onClick = { state.selectedDateMillis?.let { pick(day(it).toString()) } },
            ) { Text(t("lessonDates.addDate")) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(t("common.cancel")) } },
    ) { DatePicker(state) }
}

/** Which class a lesson was: the course's classes that take place only, so a
 * day without its class cannot be chosen. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ClassDatePickerSheet(
    lesson: LessonContent,
    classes: List<ClassLesson>,
    pick: (ClassLesson) -> Unit,
    onDismiss: () -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = Theme.colors.bg) {
        Text(
            t("lessonDates.pickClass", "lesson" to lesson.name),
            style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = Theme.space8),
        )
        if (classes.isEmpty()) {
            EmptyState(Icons.Rounded.CalendarMonth, t("lessonDates.empty"))
            return@ModalBottomSheet
        }
        LazyColumn(Modifier.fillMaxWidth().padding(top = Theme.space5)) {
            items(classes, key = { it.occurrence }) { item ->
                Row(
                    Modifier.fillMaxWidth().clickable { pick(item) }
                        .padding(horizontal = Theme.space8, vertical = Theme.space5),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ClassWhen(item, Modifier.weight(1f))
                    Text(
                        item.lessonTitle.orEmpty(),
                        style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                    )
                }
                RowDivider()
            }
        }
    }
}
