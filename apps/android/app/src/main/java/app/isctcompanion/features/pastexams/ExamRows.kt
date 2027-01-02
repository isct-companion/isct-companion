package app.isctcompanion.features.pastexams

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import app.isctcompanion.core.ExamDocument
import app.isctcompanion.core.ExamOccasion
import app.isctcompanion.core.ExamRequest
import app.isctcompanion.core.ExamTeacher
import app.isctcompanion.design.Card
import app.isctcompanion.design.RowChevron
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.lookup
import app.isctcompanion.design.t

/** The API word an enum value stands for (`WRONG_ANSWER` → `wrongAnswer`),
 * which names its label; the API calls `NOT_APPLICABLE` `none`. */
internal val Enum<*>.wire: String
    get() = if (this == ExamOccasion.NOT_APPLICABLE) "none" else name.lowercase().split('_')
        .mapIndexed { index, word -> if (index == 0) word else word.replaceFirstChar(Char::uppercase) }
        .joinToString("")

/** A row: title, muted line, and what sits at its end; one that opens a
 * page ends in [RowChevron]. */
@Composable
internal fun ExamRow(
    title: String,
    meta: String?,
    onClick: (() -> Unit)?,
    leading: @Composable (() -> Unit)? = null,
    trailing: @Composable (() -> Unit)? = null,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        leading?.invoke()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
            Text(title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (!meta.isNullOrBlank()) {
                Text(meta, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        trailing?.invoke()
        if (onClick != null) RowChevron()
    }
}

/** Rows in one card, divided by hairlines. */
internal fun <T> LazyListScope.cardRows(items: List<T>, key: (T) -> Any, row: @Composable (T) -> Unit) {
    item(key = "card-${items.firstOrNull()?.let(key)}") {
        Card {
            items.forEachIndexed { index, item ->
                if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(start = Theme.rowX))
                row(item)
            }
        }
    }
}

@Composable
internal fun StatusTag(status: String) {
    val (ink, soft) = when (status) {
        "fulfilled" -> Theme.colors.ok to Theme.colors.okSoft
        "open" -> Theme.colors.accent to Theme.colors.accentSoft
        else -> Theme.colors.muted to Theme.colors.surface2
    }
    Tag(t("examShare.requestStatus.$status"), color = ink, soft = soft)
}

/** How every past-exams page names a document's occasion, role and teachers. */
internal object ExamLabels {
    /** An `other` occasion's own name, else the code's label (a code this
     * build has no words for reads as other); none without an occasion. */
    fun occasion(code: String?, text: String = ""): String? =
        text.ifBlank { null } ?: code?.let { lookup("examShare.occasion.$it") ?: t("examShare.occasion.other") }

    /** An `other` role's own name, else the code's label, as [occasion]. */
    fun role(code: String?, text: String = ""): String? =
        text.ifBlank { null } ?: code?.let { lookup("examShare.role.$it") ?: t("examShare.role.other") }

    fun teachers(teachers: List<ExamTeacher>, allTeachers: Boolean): String = when {
        allTeachers -> t("examShare.allTeachers")
        teachers.isEmpty() -> t("examShare.unknownTeacher")
        else -> teachers.joinToString(" / ") { it.name }
    }

    /** "2024 期末 2", the desktop's sitting label; [occasion] is its name. */
    fun sitting(year: UInt?, occasion: String?, number: UInt, variant: String): String = listOfNotNull(
        year?.toString(),
        occasion?.let { if (number > 0u) "$it $number" else it },
        variant.ifBlank { null },
    ).joinToString(" ")

    fun sitting(document: ExamDocument): String = sitting(
        document.academicYear, occasion(document.occasion, document.occasionText), document.occasionNumber, document.variant,
    )

}

internal fun documentTitle(document: ExamDocument): String = listOfNotNull(
    document.subjects.joinToString(" / ") { it.name }.ifBlank { null },
    ExamLabels.sitting(document).ifBlank { null },
    ExamLabels.role(document.role, document.roleText),
).joinToString(" · ").ifEmpty { document.fileName }

internal fun requestFacts(item: ExamRequest): String = listOfNotNull(
    item.academicYear?.toString(),
    ExamLabels.occasion(item.occasion?.wire),
    ExamLabels.role(item.wantedRole?.wire),
).joinToString(" · ")
