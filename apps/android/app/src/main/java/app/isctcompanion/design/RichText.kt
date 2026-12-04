package app.isctcompanion.design

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.core.LineStyle
import app.isctcompanion.core.LocalizedReaderDoc
import app.isctcompanion.core.ReaderBlock
import app.isctcompanion.core.RichRowMark
import app.isctcompanion.core.RichSpan
import app.isctcompanion.core.RichTableCell
import app.isctcompanion.core.RichTableRow
import app.isctcompanion.core.TextLine

/** LMS text as Core read it (`ReaderDoc`) in native text: paragraphs, lists,
 * emphasis and links keep their shape in the app's type scale, so the font
 * size setting and dark mode apply. Runs of text blocks share one `Text`, and
 * the whole document one selection; tables are a grid with Core's lesson
 * marks, file lists a card of file rows. A web link opens as Core decides
 * for the course `courseId` (`rememberMaterialOpening`). */
@Composable
fun RichText(text: LocalizedReaderDoc, courseId: String, modifier: Modifier = Modifier) {
    var original by remember(text) { mutableStateOf(false) }
    val doc = if (original) text.original ?: text.preferred else text.preferred
    val opening by rememberUpdatedState(rememberMaterialOpening())
    val look = RichLook(
        accent = Theme.colors.accent,
        muted = Theme.colors.muted,
        typography = MaterialTheme.typography,
        image = t("lms.image"),
        open = { url -> opening.open(courseId, url, "") },
    )
    Column(modifier) {
        if (text.original != null) {
            TextButton(onClick = { original = !original }) {
                Text(t(if (original) "lms.usePreferredLanguage" else "lms.showOriginal"))
            }
        }
        SelectionContainer {
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                ReaderBlocks(doc.blocks, courseId, look)
                doc.posts.forEachIndexed { index, post ->
                    if (index > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(top = Theme.space4))
                    Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                        Text(post.title.ifEmpty { t("lms.announcement") }, style = look.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                        Format.date(post.postedAt)?.let { at ->
                            Text("${Format.shownDate(Format.tokyo(at).toLocalDate())} ${Format.time(at)}",
                                style = look.typography.bodySmall, color = Theme.colors.muted)
                        }
                    }
                    ReaderBlocks(post.blocks, courseId, look)
                }
            }
        }
        opening.Banner()
    }
}

/** The colours, type scale and link action a document is built with. */
private class RichLook(
    val accent: Color,
    val muted: Color,
    val typography: Typography,
    val image: String,
    val open: (String) -> Unit,
)

@Composable
private fun ReaderBlocks(blocks: List<ReaderBlock>, courseId: String, look: RichLook) {
    for (block in blocks) {
        when (block) {
            is ReaderBlock.Text -> {
                val text = remember(block, courseId, look.accent, look.muted, look.typography, look.image) { nativeText(block.lines, look) }
                Text(text, style = look.typography.bodyLarge, color = Theme.colors.ink)
            }
            is ReaderBlock.Table -> RichTable(block.rows, look)
            ReaderBlock.Rule -> HorizontalDivider(color = Theme.colors.line)
            is ReaderBlock.Files -> Card {
                block.files.forEachIndexed { index, file ->
                    if (index > 0) RowDivider()
                    MaterialButton(file.name.ifEmpty { t("lms.file") }, LessonItemKind.FILE, file.url, courseId)
                }
            }
        }
    }
}

private fun nativeText(lines: List<TextLine>, look: RichLook): AnnotatedString = buildAnnotatedString {
    for (line in lines) {
        append(line.prefix)
        val base = when (val style = line.style) {
            LineStyle.Paragraph, is LineStyle.ListItem -> SpanStyle()
            is LineStyle.Heading -> {
                val font = when {
                    style.level <= 1u -> look.typography.titleLarge
                    style.level == 2u -> look.typography.titleMedium
                    else -> look.typography.titleSmall
                }
                SpanStyle(fontSize = font.fontSize, fontWeight = FontWeight.SemiBold)
            }
            LineStyle.Quote -> SpanStyle(color = look.muted, fontStyle = FontStyle.Italic)
            LineStyle.Code -> SpanStyle(fontFamily = FontFamily.Monospace)
        }
        append(spans(line.spans, look, base))
    }
}

/** Spans with their emphasis and links over `base`; a picture reads as a
 * link labelled by its description, to the link around it or else itself. */
private fun spans(spans: List<RichSpan>, look: RichLook, base: SpanStyle = SpanStyle()): AnnotatedString =
    buildAnnotatedString {
        withStyle(base) {
            for (span in spans) {
                val image = span.image
                val target = span.link?.url ?: image
                val text = if (image != null) {
                    "${look.image}: ${span.text.ifEmpty { image.substringAfterLast('/') }}"
                } else {
                    span.text
                }
                val style = SpanStyle(
                    fontWeight = if (span.bold) FontWeight.Bold else null,
                    fontStyle = if (span.italic) FontStyle.Italic else null,
                    fontFamily = if (span.code) FontFamily.Monospace else null,
                    textDecoration = TextDecoration.combine(
                        listOfNotNull(
                            TextDecoration.Underline.takeIf { span.underline },
                            TextDecoration.LineThrough.takeIf { span.strike },
                        ),
                    ),
                )
                if (target == null) {
                    withStyle(style) { append(text) }
                } else {
                    withLink(
                        LinkAnnotation.Clickable(
                            target,
                            TextLinkStyles(SpanStyle(color = look.accent, textDecoration = TextDecoration.Underline)),
                        ) { look.open(target) },
                    ) { withStyle(style) { append(text) } }
                }
            }
        }
    }

/** A table placed where Core put each cell (`column`, `colspan`,
 * `rowspan`): each column as wide as its widest one-column cell up to a
 * limit, each row as tall as its tallest one-row cell, and a cell spanning
 * rows taller than they are deepens the last. Wide tables scroll sideways.
 * Header cells are muted, the row of the lesson the course is at
 * highlighted, earlier rows muted, cancelled ones struck through. */
@Composable
private fun RichTable(rows: List<RichTableRow>, look: RichLook) {
    class Placed(val row: Int, val cell: RichTableCell, val mark: RichRowMark?) {
        val column = cell.column.toInt()
        val span = cell.colspan.toInt()
        val rows = cell.rowspan.toInt()
    }
    val placed = rows.flatMapIndexed { r, row -> row.cells.map { Placed(r, it, row.mark) } }
    val line = Theme.colors.line
    val accent = look.accent
    val accentSoft = Theme.colors.accentSoft
    Box(Modifier.horizontalScroll(rememberScrollState())) {
        Layout(
            content = {
                for (cell in placed) {
                    val now = cell.mark == RichRowMark.NOW
                    Text(
                        spans(cell.cell.spans, look),
                        style = if (cell.cell.header) look.typography.labelLarge else look.typography.bodyMedium,
                        fontWeight = if (cell.cell.header) FontWeight.SemiBold else null,
                        color = if (cell.cell.header || cell.mark == RichRowMark.PAST || cell.mark == RichRowMark.OFF) look.muted else Theme.colors.ink,
                        textDecoration = if (cell.mark == RichRowMark.OFF) TextDecoration.LineThrough else null,
                        modifier = Modifier
                            .background(if (now) accentSoft else Color.Transparent)
                            .drawBehind {
                                drawLine(line, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx())
                                if (now && cell.column == 0) drawRect(accent, size = Size(3.dp.toPx(), size.height))
                            }
                            .padding(horizontal = Theme.space4, vertical = Theme.space3),
                    )
                }
            },
        ) { measurables, _ ->
            val most = 240.dp.roundToPx()
            val least = 56.dp.roundToPx()
            val columns = placed.maxOfOrNull { it.column + it.span } ?: 0
            val widths = IntArray(columns) { least }
            placed.forEachIndexed { index, cell ->
                if (cell.span == 1) {
                    widths[cell.column] = maxOf(widths[cell.column], measurables[index].maxIntrinsicWidth(Constraints.Infinity).coerceAtMost(most))
                }
            }
            val cellWidth = { cell: Placed -> (cell.column until cell.column + cell.span).sumOf { widths[it] } }
            val heights = IntArray(rows.size)
            placed.indices.sortedBy { placed[it].rows }.forEach { index ->
                val cell = placed[index]
                val last = cell.row + cell.rows - 1
                val need = measurables[index].minIntrinsicHeight(cellWidth(cell))
                val have = (cell.row..last).sumOf { heights[it] }
                if (need > have) heights[last] += need - have
            }
            val tops = heights.runningFold(0) { top, height -> top + height }
            val placeables = placed.mapIndexed { index, cell ->
                measurables[index].measure(Constraints.fixed(cellWidth(cell), tops[cell.row + cell.rows] - tops[cell.row]))
            }
            layout(widths.sum(), tops.last()) {
                placed.forEachIndexed { index, cell ->
                    placeables[index].place(widths.take(cell.column).sum(), tops[cell.row])
                }
            }
        }
    }
}
