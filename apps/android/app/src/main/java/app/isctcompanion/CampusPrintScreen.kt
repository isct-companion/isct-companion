package app.isctcompanion

import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Remove
import androidx.compose.material.icons.rounded.RotateRight
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusPrintColor
import app.isctcompanion.core.CampusPrintJob
import app.isctcompanion.core.CampusPrintMedia
import app.isctcompanion.core.CampusPrintProgress
import app.isctcompanion.core.CampusPrintSides
import app.isctcompanion.core.campusPrintSelection
import app.isctcompanion.core.campusPrinterCapabilities
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel
import app.isctcompanion.design.Card
import app.isctcompanion.design.EmptyState
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.SegmentedChoices
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberPdfPages
import app.isctcompanion.design.t
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Core's words for a document past its limit. */
private fun tooLargeText(): String = t("campusPrint.notice.tooLarge", "megabytes" to maxDocumentBytes() / (1024 * 1024))

// ---- The screen ----

private sealed interface PrinterCheck {
    data object Checking : PrinterCheck
    data class Ready(val studentId: String) : PrinterCheck
    data class Problem(val message: String) : PrinterCheck
}

@Composable
internal fun CampusPrintScreen(uri: Uri?, localFile: File?, name: String?, onClose: () -> Unit) {
    val context = LocalContext.current
    val app = context.applicationContext as IsctApplication
    val run by CampusPrintRun.state.collectAsState()
    val loaded by produceState<LoadedPrintDocument>(LoadedPrintDocument.Loading, uri, localFile) {
        var opened: LoadedPrintDocument? = null
        try {
            withContext(Dispatchers.IO) { opened = loadPrintDocument(app, uri, localFile, name) }
            value = opened ?: LoadedPrintDocument.Unsupported
            awaitDispose {}
        } finally {
            (opened as? LoadedPrintDocument.Ready)?.document?.release()
        }
    }
    var submittedID by rememberSaveable { mutableStateOf<Long?>(null) }
    TabPage(
        t("campusPrint.window.printToCampusPrinter"),
        navigationIcon = {
            IconButton(onClick = onClose) { Icon(Icons.Rounded.Close, t("common.close")) }
        },
    ) {
        Column(Modifier.fillMaxSize().navigationBarsPadding()) {
            when (val current = run) {
                is CampusPrintProgress.Sending -> SendingView(current.title, onClose)
                is CampusPrintProgress.Ended -> {
                    val ownJob = submittedID == current.id.toLong()
                    val acknowledge = { CampusPrintRun.acknowledge(app.model, current.id) }
                    EndedView(current, onClose = {
                        acknowledge()
                        if (ownJob) onClose()
                    }, onAgain = acknowledge.takeIf { ownJob })
                }
                CampusPrintProgress.Idle -> when (val document = loaded) {
                    LoadedPrintDocument.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = Theme.colors.accent)
                    }
                    LoadedPrintDocument.TooLarge -> EmptyState(Icons.Rounded.ErrorOutline, tooLargeText())
                    LoadedPrintDocument.Unsupported -> EmptyState(Icons.Rounded.ErrorOutline, t("campusPrint.screen.otherFiles"))
                    is LoadedPrintDocument.Ready -> SettingsView(app, document.document) { submittedID = it.toLong() }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.SettingsView(app: IsctApplication, document: PrintDocument, submitted: (ULong) -> Unit) {
    val capabilities = remember { campusPrinterCapabilities() }
    val maxCopies = capabilities.maxCopies.toInt()
    val total = document.pages
    var copies by rememberSaveable { mutableIntStateOf(1) }
    var sides by rememberSaveable { mutableStateOf(capabilities.defaultSides) }
    var color by rememberSaveable { mutableStateOf(capabilities.defaultColor) }
    var media by rememberSaveable { mutableStateOf(capabilities.media.first().media) }
    // An image's page lies the way the image does until the person says
    // otherwise; turning the image turns the page with it.
    var landscape by rememberSaveable { mutableStateOf(document.landscape) }
    var turn by rememberSaveable { mutableIntStateOf(0) }
    val paper = capabilities.media.first { it.media == media }
    val margin = capabilities.marginMils
    var choosing by rememberSaveable { mutableStateOf(false) }
    var pagesText by rememberSaveable { mutableStateOf("") }
    var checkRound by rememberSaveable { mutableIntStateOf(0) }
    var check by remember { mutableStateOf<PrinterCheck>(PrinterCheck.Checking) }
    LaunchedEffect(checkRound) {
        check = PrinterCheck.Checking
        val state = app.model.campusPrinterState()
        val problem = state?.problem
        val studentId = state?.studentId
        // Core answers with a student ID to bill or a reason it would not
        // print; no answer (no session, a failed call) is neither.
        check = when {
            problem != null -> PrinterCheck.Problem(text(problem))
            studentId != null -> PrinterCheck.Ready(studentId)
            else -> PrinterCheck.Problem(t("campusPrint.screen.checkFailed"))
        }
    }

    val canChoose = document.isPdf && total > 1
    val field = pagesText.takeIf { choosing && canChoose }
    val selection = remember(total, field, sides) { campusPrintSelection(total.toUInt(), field, null, sides) }
    val chosen = remember(selection) { selection.pages?.map { it.toInt() }?.toSet() }
    val pagesBad = selection.pages == null
    val count = selection.count.toInt()
    val sheets = selection.sheets.toInt()
    fun toggle(page: Int) {
        val next = campusPrintSelection(total.toUInt(), field, page.toUInt(), sides)
        choosing = next.text != null
        pagesText = next.text.orEmpty()
    }

    Column(
        Modifier
            .weight(1f)
            .verticalScroll(rememberScrollState())
            .padding(start = Theme.gutter, end = Theme.gutter, bottom = Theme.gutter),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        StatusLine(check, onCheckAgain = { checkRound++ })

        PrintCard {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                Box(
                    Modifier
                        .size(44.dp)
                        .clip(RoundedCornerShape(Theme.radiusBlock))
                        .background(Theme.colors.accentSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Description, contentDescription = null, tint = Theme.colors.accent)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                    Text(document.name, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (canChoose) {
                        Text(t("campusPrint.screen.allPages", "count" to total), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
                    }
                }
            }
            if (!document.isPdf) {
                ImagePage(
                    document,
                    ImageLayout(paper, landscape, turn),
                    margin,
                    onTurn = {
                        turn = (turn + 90) % 360
                        landscape = !landscape
                    },
                )
            } else if (total > 0) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        when {
                            !canChoose -> ""
                            choosing && chosen != null -> t("campusPrint.screen.chosen", "count" to chosen.size)
                            else -> t("campusPrint.screen.tapToChoose")
                        },
                        modifier = Modifier.weight(1f),
                        style = MaterialTheme.typography.bodySmall,
                        color = Theme.colors.muted,
                    )
                    if (choosing && canChoose) {
                        Text(
                            t("campusPrint.screen.chooseAll"),
                            modifier = Modifier
                                .clip(RoundedCornerShape(Theme.radiusControl))
                                .clickable(role = Role.Button) { choosing = false }
                                .padding(horizontal = Theme.space4, vertical = Theme.space5),
                            style = MaterialTheme.typography.bodySmall,
                            fontWeight = FontWeight.SemiBold,
                            color = Theme.colors.accent,
                        )
                    }
                }
                PageStrip(document, chosen = if (choosing) chosen.orEmpty() else null, enabled = canChoose, onToggle = ::toggle)
            }
        }

        PrintCard(verticalPadding = Theme.space2) {
            OptionRow(t("campusPrint.window.copies"), inline = true) {
                CopiesStepper(copies, maxCopies) { copies = it }
            }
            if (canChoose) {
                OptionRow(t("campusPrint.screen.pages")) {
                    SegmentedChoices(
                        listOf(false to t("campusPrint.screen.allPages", "count" to total), true to t("campusPrint.screen.choosePages")),
                        choosing,
                    ) { choosing = it }
                    if (choosing) {
                        val hint = when {
                            !pagesBad -> null
                            pagesText.isBlank() -> t("campusPrint.screen.pagesEmpty")
                            else -> t("campusPrint.screen.pagesInvalid", "count" to total)
                        }
                        val pagesHint: (@Composable () -> Unit)? = hint?.let { words -> { Text(words) } }
                        OutlinedTextField(
                            value = pagesText,
                            onValueChange = { pagesText = it },
                            label = { Text(t("campusPrint.screen.pagesField")) },
                            placeholder = { Text(t("campusPrint.screen.pagesExample")) },
                            isError = pagesBad,
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii),
                            supportingText = pagesHint,
                            colors = OutlinedTextFieldDefaults.colors(
                                focusedBorderColor = Theme.colors.accent,
                                focusedLabelColor = Theme.colors.accent,
                                cursorColor = Theme.colors.accent,
                            ),
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
            if (!document.isPdf) {
                OptionRow(t("campusPrint.screen.orientation")) {
                    SegmentedChoices(
                        listOf(false to t("campusPrint.screen.portrait"), true to t("campusPrint.screen.landscape")),
                        landscape,
                    ) { landscape = it }
                }
            }
            OptionRow(t("campusPrint.window.sides")) {
                SegmentedChoices(
                    listOf(
                        CampusPrintSides.ONE_SIDED to t("campusPrint.window.oneSided"),
                        CampusPrintSides.LONG_EDGE to t("campusPrint.window.longEdge"),
                        CampusPrintSides.SHORT_EDGE to t("campusPrint.window.shortEdge"),
                    ),
                    sides,
                ) { sides = it }
            }
            OptionRow(t("campusPrint.window.color"), last = document.isPdf) {
                SegmentedChoices(
                    listOf(CampusPrintColor.MONO to t("campusPrint.window.blackAndWhite"), CampusPrintColor.COLOR to t("campusPrint.window.inColor")),
                    color,
                ) { color = it }
            }
            // A PDF prints on the paper its pages are made for; only an
            // image is laid out on the paper chosen here.
            if (!document.isPdf) {
                OptionRow(t("campusPrint.screen.paper"), last = true) {
                    SegmentedChoices(
                        capabilities.media.map {
                            it.media to when (it.media) {
                                CampusPrintMedia.A4 -> "A4"
                                CampusPrintMedia.LETTER -> "Letter"
                            }
                        },
                        media,
                    ) { media = it }
                }
            }
        }

        Text(
            t("campusPrint.screen.rules"),
            modifier = Modifier.padding(horizontal = Theme.space2),
            style = MaterialTheme.typography.bodySmall,
            color = Theme.colors.muted,
        )
    }

    // Larger than Core takes: refused here, before anything is read.
    val tooLarge = remember(document.file) { document.isPdf && document.file.length() > maxDocumentBytes() }
    val blocked = pagesBad || tooLarge || check is PrinterCheck.Problem || check is PrinterCheck.Checking
    BottomBar(
        summary = if (tooLarge) tooLargeText() else if (pagesBad || document.isPdf && total == 0) "" else t("campusPrint.screen.summary", "pages" to count, "sheets" to sheets, "copies" to copies),
    ) {
        ActionButton(t("campusPrint.window.print"), onClick = {
            val job = CampusPrintJob(
                title = document.name,
                copies = copies.toUInt(),
                sides = sides,
                color = color,
                pages = selection.pages ?: return@ActionButton,
            )
            val layout = ImageLayout(paper, landscape, turn)
            document.retain()
            CampusPrintRun.start(app, job, release = document::release) { documentBytes(document, layout, margin) }?.let(submitted)
        }, modifier = Modifier.fillMaxWidth(), icon = Icons.Rounded.Print, enabled = !blocked)
    }
}

@Composable
private fun StatusLine(check: PrinterCheck, onCheckAgain: () -> Unit) {
    when (check) {
        PrinterCheck.Checking -> Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 2.dp, color = Theme.colors.muted)
            Text(t("campusPrint.screen.checking"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        is PrinterCheck.Ready -> Tag(
            t("tools.campusPrinter.readyToPrint") + " · " + t("tools.campusPrinter.billedTo", "id" to check.studentId),
            Theme.colors.ok, Theme.colors.okSoft,
        )
        is PrinterCheck.Problem -> NoticeBanner(Theme.colors.warnSoft) {
            Text(check.message, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
            ActionButton(t("tools.checkAgain"), onCheckAgain, level = ButtonLevel.Secondary, icon = Icons.Rounded.Refresh)
        }
    }
}

/** The image's page as it will print: the paper the way it lies, the
 * printer's margin, the image fitted inside; and a button to turn it. */
@Composable
private fun ImagePage(document: PrintDocument, layout: ImageLayout, marginMils: Int, onTurn: () -> Unit) {
    val picture by produceState<ImageBitmap?>(null, document.file, layout.turn) {
        value = withContext(Dispatchers.IO) {
            runCatching { decodeUpright(document.file, PREVIEW_SIDE, layout.turn)?.asImageBitmap() }.getOrNull()
        }
    }
    val (pageWidth, pageHeight) = layout.page
    val boxHeight = if (layout.landscape) 150.dp else 210.dp
    val boxWidth = boxHeight * (pageWidth.toFloat() / pageHeight)
    val margin = boxWidth * (marginMils * 72f / 1000f / pageWidth)
    Row(
        Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space8, Alignment.CenterHorizontally),
    ) {
        Box(
            Modifier
                .size(boxWidth, boxHeight)
                .clip(RoundedCornerShape(Theme.radiusBlock))
                .background(Color.White)
                .border(1.dp, Theme.colors.line, RoundedCornerShape(Theme.radiusBlock))
                .padding(margin),
            contentAlignment = Alignment.Center,
        ) {
            picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize()) }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            IconButton(onClick = onTurn) {
                Icon(Icons.Rounded.RotateRight, t("campusPrint.screen.rotate"))
            }
            Text(t("campusPrint.screen.rotate"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
    }
}

@Composable
private fun PageStrip(document: PrintDocument, chosen: Set<Int>?, enabled: Boolean, onToggle: (Int) -> Unit) {
    val pdf = rememberPdfPages(document.file)?.getOrNull()
    val widthPx = with(LocalDensity.current) { THUMB_WIDTH.roundToPx() }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        items(document.pages) { index ->
            val number = index + 1
            val picture by produceState<ImageBitmap?>(null, pdf, index, widthPx) {
                value = runCatching { pdf?.render(index, widthPx)?.asImageBitmap() }.getOrNull()
            }
            val on = chosen == null || number in chosen
            val marked = chosen != null && number in chosen
            val label = t("campusPrint.screen.page", "number" to number)
            Column(
                Modifier
                    .alpha(if (on) 1f else 0.45f)
                    .toggleable(value = marked, enabled = enabled, role = Role.Checkbox) { onToggle(number) }
                    .semantics { contentDescription = label }
                    .padding(vertical = Theme.space2),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(Theme.space2),
            ) {
                // The page sits low and left in a box a badge's half larger,
                // so the check mark on its corner is drawn whole.
                Box(Modifier.size(THUMB_WIDTH + BADGE / 2, THUMB_HEIGHT + BADGE / 2)) {
                    val shape = RoundedCornerShape(Theme.radiusBlock)
                    Box(
                        Modifier
                            .align(Alignment.BottomStart)
                            .size(THUMB_WIDTH, THUMB_HEIGHT)
                            .clip(shape)
                            .background(Color.White)
                            .border(if (marked) 2.dp else 1.dp, if (marked) Theme.colors.accent else Theme.colors.line, shape),
                        contentAlignment = Alignment.Center,
                    ) {
                        picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize().padding(Theme.space1)) }
                    }
                    if (marked) {
                        Box(
                            Modifier
                                .align(Alignment.TopEnd)
                                .size(BADGE)
                                .clip(CircleShape)
                                .background(Theme.colors.accent),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(Icons.Rounded.Check, contentDescription = null, tint = Theme.colors.accentInk, modifier = Modifier.size(12.dp))
                        }
                    }
                }
                Text(
                    "$number",
                    modifier = Modifier.align(Alignment.Start).width(THUMB_WIDTH),
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = if (marked) FontWeight.Bold else FontWeight.Normal,
                    color = if (marked) Theme.colors.accent else Theme.colors.muted,
                )
            }
        }
    }
}

@Composable
private fun ColumnScope.SendingView(title: String, onClose: () -> Unit) {
    Column(
        Modifier
            .weight(1f)
            .padding(horizontal = Theme.gutter),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
    ) {
        PrintCard {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 3.dp, color = Theme.colors.accent)
                Text(t("campusPrint.window.sending"), style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
            }
            Text(title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Text(
            t("campusPrint.screen.leaveNote"),
            modifier = Modifier.padding(horizontal = Theme.space2),
            style = MaterialTheme.typography.bodySmall,
            color = Theme.colors.muted,
        )
    }
    BottomBar(summary = "") {
        ActionButton(t("campusPrint.screen.inBackground"), onClose, Modifier.fillMaxWidth(), ButtonLevel.Secondary)
    }
}

@Composable
private fun ColumnScope.EndedView(ended: CampusPrintProgress.Ended, onClose: () -> Unit, onAgain: (() -> Unit)?) {
    Column(
        Modifier
            .weight(1f)
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = Theme.space10, vertical = Theme.space11),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Theme.space8),
    ) {
        Box(
            Modifier
                .size(88.dp)
                .clip(CircleShape)
                .background(if (ended.report.printed) Theme.colors.okSoft else Theme.colors.warnSoft),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (ended.report.printed) Icons.Rounded.Check else Icons.Rounded.ErrorOutline,
                contentDescription = null,
                tint = if (ended.report.printed) Theme.colors.ok else Theme.colors.warn,
                modifier = Modifier.size(44.dp),
            )
        }
        Text(text(ended.report.message), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold, color = Theme.colors.ink, textAlign = TextAlign.Center)
        Text(ended.title, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    BottomBar(summary = "", plain = true) {
        ActionButton(t("common.done"), onClose, Modifier.fillMaxWidth())
        onAgain?.let { ActionButton(t("campusPrint.screen.printAgain"), it, Modifier.fillMaxWidth(), ButtonLevel.Secondary) }
    }
}

@Composable
private fun PrintCard(verticalPadding: Dp = Theme.cardPadding, content: @Composable ColumnScope.() -> Unit) {
    Card {
        Column(
            Modifier.padding(horizontal = Theme.cardPadding, vertical = verticalPadding),
            verticalArrangement = Arrangement.spacedBy(Theme.space6),
            content = content,
        )
    }
}

/** One option: its name and its control, beside it ([inline]) or below,
 * with a rule under every row but the [last]. */
@Composable
private fun OptionRow(label: String, inline: Boolean = false, last: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth()) {
        if (inline) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = Theme.space4),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(label, modifier = Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                Column { content() }
            }
        } else {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = Theme.space6),
                verticalArrangement = Arrangement.spacedBy(Theme.space5),
            ) {
                Text(label, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                content()
            }
        }
        if (!last) {
            HorizontalDivider(color = Theme.colors.line)
        }
    }
}

@Composable
private fun CopiesStepper(value: Int, maximum: Int, choose: (Int) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        IconButton(onClick = { choose(value - 1) }, enabled = value > 1) {
            Icon(Icons.Rounded.Remove, t("campusPrint.screen.fewerCopies"))
        }
        Text(
            "$value",
            modifier = Modifier.widthIn(min = 36.dp),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Bold,
            color = Theme.colors.ink,
        )
        IconButton(onClick = { choose(value + 1) }, enabled = value < maximum) {
            Icon(Icons.Rounded.Add, t("campusPrint.screen.moreCopies"))
        }
    }
}

@Composable
private fun BottomBar(summary: String, plain: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .background(if (plain) Theme.colors.bg else Theme.colors.surface)
            .padding(start = Theme.gutter, end = Theme.gutter, top = Theme.space5, bottom = Theme.space6),
        verticalArrangement = Arrangement.spacedBy(Theme.space5),
    ) {
        if (summary.isNotEmpty()) {
            Text(summary, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        content()
    }
}

private val THUMB_WIDTH = 52.dp
private val THUMB_HEIGHT = 72.dp
private val BADGE = 18.dp
private const val PREVIEW_SIDE = 800
