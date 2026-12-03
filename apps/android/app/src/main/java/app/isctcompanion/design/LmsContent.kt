package app.isctcompanion.design

import app.isctcompanion.core.openInAnotherApp
import app.isctcompanion.core.showsInApp
import androidx.compose.material3.TextButton
import android.content.Intent
import android.text.format.Formatter
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AttachFile
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.core.Material
import app.isctcompanion.core.MaterialFailure
import app.isctcompanion.core.SchoolWebTarget
import app.isctcompanion.core.WebRouter
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Typography
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import app.isctcompanion.core.LocalizedRichDoc
import app.isctcompanion.core.RichBlock
import app.isctcompanion.core.RichDoc
import app.isctcompanion.core.RichFile
import app.isctcompanion.core.RichLinkKind
import app.isctcompanion.core.RichRowMark
import app.isctcompanion.core.RichSpan
import app.isctcompanion.core.RichTableCell
import app.isctcompanion.core.RichTableRow
import java.io.File
import kotlinx.coroutines.launch

/** LMS text as Core read it (`RichDoc`) in native text: paragraphs, lists,
 * emphasis and links keep their shape in the app's type scale, so the font
 * size setting and dark mode apply. Runs of text blocks share one `Text`, and
 * the whole document one selection; tables are a grid with Core's lesson
 * marks, file lists a card of file rows. A web link opens as Core decides
 * for the course `courseId` (`rememberMaterialOpening`); other links (mail,
 * phone) go to the system. */
@Composable
fun RichText(text: LocalizedRichDoc, courseId: String, modifier: Modifier = Modifier) {
    var original by remember(text) { mutableStateOf(false) }
    val doc = if (original) text.original ?: text.preferred else text.preferred
    val context = LocalContext.current
    val opening by rememberUpdatedState(rememberMaterialOpening())
    val look = RichLook(
        accent = Theme.colors.accent,
        muted = Theme.colors.muted,
        typography = MaterialTheme.typography,
        image = t("lms.image"),
        open = { url ->
            if (url.toUri().scheme?.lowercase() in setOf("http", "https")) {
                opening.open(courseId, url, "")
            } else {
                runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, url.toUri())) }
            }
        },
    )
    val pieces = remember(doc, courseId, look.accent, look.muted, look.typography, look.image) { richPieces(doc, look) }
    Column(modifier) {
        if (text.original != null) {
            TextButton(onClick = { original = !original }) {
                Text(t(if (original) "lms.usePreferredLanguage" else "lms.showOriginal"))
            }
        }
        SelectionContainer {
            Column(verticalArrangement = Arrangement.spacedBy(Theme.space5)) {
                var posts = 0
                for (piece in pieces) {
                    when (piece) {
                        is RichPiece.Words -> Text(piece.text, style = look.typography.bodyLarge, color = Theme.colors.ink)
                        is RichPiece.Table -> RichTable(piece.rows, look)
                        is RichPiece.Files -> Card {
                            piece.files.forEachIndexed { index, file ->
                                if (index > 0) RowDivider()
                                MaterialButton(file.name.ifEmpty { t("lms.file") }, LessonItemKind.FILE, file.url, courseId)
                            }
                        }
                        RichPiece.Rule -> HorizontalDivider(color = Theme.colors.line)
                        is RichPiece.Post -> {
                            if (posts++ > 0) HorizontalDivider(color = Theme.colors.line, modifier = Modifier.padding(top = Theme.space4))
                            Column(verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
                                Text(
                                    piece.title.ifEmpty { t("lms.announcement") }, style = look.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold, color = Theme.colors.ink,
                                )
                                Format.date(piece.postedAt)?.let { at ->
                                    Text(
                                        "${Format.shownDate(Format.tokyo(at).toLocalDate())} ${Format.time(at)}",
                                        style = look.typography.bodySmall, color = Theme.colors.muted,
                                    )
                                }
                            }
                        }
                    }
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

/** What a document shows, in order: runs of text blocks as one annotated
 * string, and the blocks that are views of their own. */
private sealed interface RichPiece {
    class Words(val text: AnnotatedString) : RichPiece
    class Table(val rows: List<RichTableRow>) : RichPiece
    class Files(val files: List<RichFile>) : RichPiece
    data object Rule : RichPiece
    class Post(val title: String, val postedAt: String?) : RichPiece
}

private fun richPieces(doc: RichDoc, look: RichLook): List<RichPiece> {
    val pieces = mutableListOf<RichPiece>()
    var run = AnnotatedString.Builder()
    var previous: RichBlock? = null
    fun close() {
        if (run.length > 0) pieces.add(RichPiece.Words(run.toAnnotatedString()))
        run = AnnotatedString.Builder()
        previous = null
    }
    for (block in doc.blocks) {
        val text: AnnotatedString = when (block) {
            is RichBlock.Paragraph -> spans(block.spans, look)
            is RichBlock.Heading -> {
                val style = when {
                    block.level <= 1u -> look.typography.titleLarge
                    block.level == 2u -> look.typography.titleMedium
                    else -> look.typography.titleSmall
                }
                spans(block.spans, look, SpanStyle(fontSize = style.fontSize, fontWeight = FontWeight.SemiBold))
            }
            is RichBlock.ListItem -> buildAnnotatedString {
                append("\u2003".repeat(block.depth.toInt() - 1))
                append(block.number?.let { "$it. " } ?: "•  ")
                append(spans(block.spans, look))
            }
            is RichBlock.Quote -> spans(block.spans, look, SpanStyle(color = look.muted, fontStyle = FontStyle.Italic))
            is RichBlock.Code -> AnnotatedString(block.text, SpanStyle(fontFamily = FontFamily.Monospace))
            RichBlock.Rule -> { close(); pieces.add(RichPiece.Rule); continue }
            is RichBlock.Table -> { close(); pieces.add(RichPiece.Table(block.rows)); continue }
            is RichBlock.Files -> { close(); pieces.add(RichPiece.Files(block.files)); continue }
            is RichBlock.Announcement -> { close(); pieces.add(RichPiece.Post(block.title, block.postedAt)); continue }
        }
        previous?.let { run.append(if (it is RichBlock.ListItem && block is RichBlock.ListItem) "\n" else "\n\n") }
        run.append(text)
        previous = block
    }
    close()
    return pieces
}

/** Spans with their emphasis and links over `base`; a picture reads as a
 * link labelled by its description. */
private fun spans(spans: List<RichSpan>, look: RichLook, base: SpanStyle = SpanStyle()): AnnotatedString =
    buildAnnotatedString {
        withStyle(base) {
            for (span in spans) {
                val link = span.link
                val text = if (link != null && link.kind == RichLinkKind.IMAGE) {
                    "${look.image}: ${span.text.ifEmpty { link.url.substringAfterLast('/') }}"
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
                if (link == null) {
                    withStyle(style) { append(text) }
                } else {
                    withLink(
                        LinkAnnotation.Clickable(
                            link.url,
                            TextLinkStyles(SpanStyle(color = look.accent, textDecoration = TextDecoration.Underline)),
                        ) { look.open(link.url) },
                    ) { withStyle(style) { append(text) } }
                }
            }
        }
    }

/** A table whose columns line up across rows, each as wide as its widest
 * cell up to a limit; wide tables scroll sideways. Header cells are muted,
 * the row of the lesson the course is at highlighted, earlier rows muted,
 * cancelled ones struck through. A cell spanning rows takes one. */
@Composable
private fun RichTable(rows: List<RichTableRow>, look: RichLook) {
    class Placed(val row: Int, val column: Int, val span: Int, val cell: RichTableCell, val mark: RichRowMark?)
    val placed = rows.flatMapIndexed { r, row ->
        var column = 0
        row.cells.map { cell -> Placed(r, column, cell.colspan.toInt(), cell, row.mark).also { column += it.span } }
    }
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
            val cellWidth = { cell: Placed -> (cell.column until minOf(cell.column + cell.span, columns)).sumOf { widths[it] } }
            val heights = IntArray(rows.size)
            placed.forEachIndexed { index, cell ->
                heights[cell.row] = maxOf(heights[cell.row], measurables[index].minIntrinsicHeight(cellWidth(cell)))
            }
            val placeables = placed.mapIndexed { index, cell ->
                measurables[index].measure(Constraints.fixed(cellWidth(cell), heights[cell.row]))
            }
            val tops = heights.runningFold(0) { top, height -> top + height }
            layout(widths.sum(), tops.last()) {
                placed.forEachIndexed { index, cell ->
                    placeables[index].place(widths.take(cell.column).sum(), tops[cell.row])
                }
            }
        }
    }
}

/** A course file or page row with its icon; see `rememberMaterialOpening`. */
@Composable
fun MaterialButton(title: String, kind: LessonItemKind, source: String?, courseId: String) {
    val opening = rememberMaterialOpening()
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.rowGap),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(enabled = !opening.busy && source != null) { source?.let { opening.open(courseId, it, title) } }
            .padding(horizontal = Theme.rowX, vertical = Theme.rowY),
    ) {
        Icon(materialIcon(kind), null, tint = Theme.colors.muted, modifier = Modifier.size(18.dp))
        Text(title, color = Theme.colors.ink, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
        if (opening.busy) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
    }
    opening.Banner()
}

fun materialIcon(kind: LessonItemKind): ImageVector = when (kind) {
    LessonItemKind.FILE -> Icons.Rounded.AttachFile
    LessonItemKind.FOLDER -> Icons.Rounded.Folder
    LessonItemKind.LINK, LessonItemKind.OTHER -> Icons.Rounded.Link
    LessonItemKind.FORUM -> Icons.Rounded.Forum
    LessonItemKind.PAGE, LessonItemKind.LABEL -> Icons.Rounded.Description
}

/** Opens a course item or link; `busy` while Core answers. */
class MaterialOpening(
    val busy: Boolean,
    val open: (courseId: String, source: String, title: String) -> Unit,
    val Banner: @Composable () -> Unit,
)

/** Opens an item or link as Core decides (`open_material`): a file Core
 * fetches with the signed-in LMS session (or from the course folder) shows
 * as its viewer says, a ZIP as a folder of its files, a school page opens in its in-app view, any other page
 * in the browser. When the file is not shown, the banner offers the LMS page
 * Core names for it. A download that only failed this time asks instead of
 * showing the LMS page: silently doing so made Share hand out a link where it
 * had handed out the file. */
@Composable
fun rememberMaterialOpening(): MaterialOpening {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var retry by remember { mutableStateOf<Triple<String, String, String>?>(null) }
    var notice by remember { mutableStateOf<String?>(null) }
    /** The LMS page Core named for the item last opened. */
    var fallback by remember { mutableStateOf<WebRouter.PushedPage?>(null) }
    fun show(page: SchoolWebTarget, title: String) = navigator.openPage(WebRouter.PushedPage(page.site, page.url, title))
    lateinit var open: (String, String, String) -> Unit
    open = { courseId, source, title ->
        scope.launch {
            busy = true
            retry = null
            notice = null
            fallback = null
            fun offer(page: SchoolWebTarget?) {
                fallback = page?.let { WebRouter.PushedPage(it.site, it.url, title) }
            }
            try {
                when (val material = model.openMaterial(courseId, source)) {
                    // How a file shows is Core's (`file_preview`): in the app's
                    // own viewer, or in the app that opens its type.
                    is Material.Ready -> {
                        val file = material.file
                        if (showsInApp(file.viewer)) navigator.openCourseFile(file.path, title, file.viewer)
                        else if (!openInAnotherApp(context, File(file.path))) show(material.page, title)
                    }
                    // A ZIP Core lists opens as a folder of its files.
                    is Material.Archive -> navigator.openCourseArchive(courseId, source, title)
                    is Material.Page -> navigator.openPage(WebRouter.PushedPage(material.site, material.url, title))
                    is Material.External ->
                        runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, material.url.toUri())) }
                    is Material.TooLarge -> {
                        offer(material.page)
                        notice = t("lmsFile.thisFileIsTooLarge", "size" to Formatter.formatShortFileSize(context, material.bytes.toLong()))
                    }
                    is Material.Failed -> when (material.reason) {
                        MaterialFailure.LOGIN -> {
                            offer(material.page)
                            notice = t("lmsFile.signInToTheLMS")
                        }
                        MaterialFailure.NETWORK, MaterialFailure.TIMEOUT, MaterialFailure.CANCELLED -> {
                            offer(material.page)
                            retry = Triple(courseId, source, title)
                        }
                        // What Core could not read (it logged why) still opens on its LMS page.
                        else -> material.page?.let { show(it, title) } ?: run { notice = t("lmsFile.thisCantBeShownHere") }
                    }
                    // A folder's files are listed on its LMS page.
                    is Material.Folder -> show(material.page, title)
                    is Material.Missing -> show(material.page, title)
                    null -> notice = t("lmsFile.thisCantBeShownHere")
                }
            } finally {
                busy = false
            }
        }
    }
    return MaterialOpening(busy, open) {
        val message = notice ?: retry?.let { t("lmsFile.theFileCouldNotBe") }
        if (message != null) {
            NoticeBanner(Theme.colors.dangerSoft) {
                Text(message, color = Theme.colors.ink)
                Row {
                    retry?.let { (courseId, source, title) ->
                        TextButton(onClick = { open(courseId, source, title) }) { Text(t("common.tryAgain")) }
                    }
                    fallback?.let { page ->
                        TextButton(onClick = {
                            notice = null
                            retry = null
                            navigator.openPage(page)
                        }) { Text(t("common.openInLMS")) }
                    }
                    TextButton(onClick = { notice = null; retry = null }) { Text(t("common.close")) }
                }
            }
        }
    }
}
