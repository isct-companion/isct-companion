package app.isctcompanion.features.print

import app.isctcompanion.IsctApplication
import android.net.Uri
import androidx.compose.foundation.background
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Remove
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusPrintColor
import app.isctcompanion.core.CampusPrinterCapabilities
import app.isctcompanion.core.CampusPrinterState
import app.isctcompanion.core.CampusPrintMessage
import app.isctcompanion.core.campusPrintImageLayout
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
import app.isctcompanion.design.Choices
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private fun tooLargeText(capabilities: CampusPrinterCapabilities): String =
    t("campusPrint.notice.tooLarge", "megabytes" to capabilities.maxDocumentBytes.toLong() / (1024 * 1024))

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
    val capabilities = remember { runCatching { campusPrinterCapabilities() }.getOrNull() }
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
                CampusPrintProgress.Idle -> if (capabilities == null) {
                    EmptyState(Icons.Rounded.ErrorOutline, t("campusPrint.screen.checkFailed"))
                } else when (val document = loaded) {
                    LoadedPrintDocument.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator(color = Theme.colors.accent)
                    }
                    LoadedPrintDocument.TooLarge -> EmptyState(Icons.Rounded.ErrorOutline, tooLargeText(capabilities))
                    LoadedPrintDocument.Unsupported -> EmptyState(Icons.Rounded.ErrorOutline, t("campusPrint.screen.otherFiles"))
                    is LoadedPrintDocument.Ready -> SettingsView(app, document.document, capabilities) { submittedID = it.toLong() }
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.SettingsView(
    app: IsctApplication,
    document: PrintDocument,
    capabilities: CampusPrinterCapabilities,
    submitted: (ULong) -> Unit,
) {
    val maxCopies = capabilities.maxCopies.toInt()
    val total = document.pages
    var copies by rememberSaveable { mutableIntStateOf(1) }
    var sides by rememberSaveable { mutableStateOf(capabilities.defaultSides) }
    var color by rememberSaveable { mutableStateOf(capabilities.defaultColor) }
    var media by rememberSaveable { mutableStateOf(capabilities.media.first()) }
    var flipPaper by rememberSaveable { mutableStateOf(false) }
    var turns by rememberSaveable { mutableIntStateOf(0) }
    val layout = remember(document, media, turns, flipPaper) {
        document.imageSize?.let { (width, height) ->
            campusPrintImageLayout(media, width.toDouble(), height.toDouble(), turns.toUByte(), flipPaper)
        }
    }
    var choosing by rememberSaveable { mutableStateOf(false) }
    var pagesText by rememberSaveable { mutableStateOf("") }
    var checkRound by rememberSaveable { mutableIntStateOf(0) }
    var check by remember { mutableStateOf<CampusPrinterState?>(null) }
    LaunchedEffect(checkRound) {
        check = null
        check = app.model.printer.state() ?: CampusPrinterState.Problem(
            CampusPrintMessage("campusPrint.screen.checkFailed", emptyMap()),
        )
    }

    val canChoose = document.isPdf && total > 1
    val field = pagesText.takeIf { choosing && canChoose }
    val selection = remember(total, field, sides) { campusPrintSelection(total.toUInt(), field, null, sides) }
    // Every page is marked while all of them print.
    val chosen = remember(selection, total) {
        if (selection.text == null) (1..total).toSet() else selection.pages?.map { it.toInt() }?.toSet().orEmpty()
    }
    val pagesBad = selection.pages == null
    val count = selection.count.toInt()
    val sheets = selection.sheets.toInt()
    // Reads the field when tapped: a reference to a local function equals the
    // one before it, so Compose would keep the strip's first one and the
    // selection it was made with.
    val toggle: (Int) -> Unit = { page ->
        val next = campusPrintSelection(total.toUInt(), pagesText.takeIf { choosing && canChoose }, page.toUInt(), sides)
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
            if (layout != null) {
                ImagePage(document, layout, turns) { turns = (turns + 1) % 4 }
            } else if (total > 0) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        when {
                            !canChoose -> ""
                            chosen.isNotEmpty() -> t("campusPrint.screen.chosen", "count" to chosen.size)
                            else -> t("campusPrint.screen.tapToChoose")
                        },
                        modifier = Modifier.weight(1f),
                        style = MaterialTheme.typography.bodySmall,
                        color = Theme.colors.muted,
                    )
                    if (canChoose) {
                        val all = chosen.size == total
                        Text(
                            t(if (all) "campusPrint.screen.chooseNone" else "campusPrint.screen.chooseAll"),
                            modifier = Modifier
                                .clip(RoundedCornerShape(Theme.radiusControl))
                                .clickable(role = Role.Button) {
                                    choosing = all
                                    if (all) pagesText = ""
                                }
                                .padding(horizontal = Theme.space4, vertical = Theme.space5),
                            style = MaterialTheme.typography.bodySmall,
                            fontWeight = FontWeight.SemiBold,
                            color = Theme.colors.accent,
                        )
                    }
                }
                PageStrip(document, chosen = chosen.takeIf { canChoose }, onToggle = toggle)
            }
        }

        PrintCard(verticalPadding = Theme.space2) {
            OptionRow(t("campusPrint.window.copies"), inline = true) {
                CopiesStepper(copies, maxCopies) { copies = it }
            }
            if (canChoose) {
                OptionRow(t("campusPrint.screen.pages")) {
                    Choices(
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
            if (layout != null) {
                OptionRow(t("campusPrint.screen.orientation")) {
                    Choices(
                        listOf(false to t("campusPrint.screen.portrait"), true to t("campusPrint.screen.landscape")),
                        layout.pageWidth > layout.pageHeight,
                    ) { flipPaper = !flipPaper }
                }
            }
            OptionRow(t("campusPrint.window.sides")) {
                Choices(
                    listOf(
                        CampusPrintSides.ONE_SIDED to t("campusPrint.window.oneSided"),
                        CampusPrintSides.LONG_EDGE to t("campusPrint.window.longEdge"),
                        CampusPrintSides.SHORT_EDGE to t("campusPrint.window.shortEdge"),
                    ),
                    sides,
                ) { sides = it }
            }
            OptionRow(t("campusPrint.window.color"), last = document.isPdf) {
                Choices(
                    listOf(CampusPrintColor.MONO to t("campusPrint.window.blackAndWhite"), CampusPrintColor.COLOR to t("campusPrint.window.inColor")),
                    color,
                ) { color = it }
            }
            // A PDF prints on the paper its pages are made for; only an
            // image is laid out on the paper chosen here.
            if (!document.isPdf) {
                OptionRow(t("campusPrint.screen.paper"), last = true) {
                    Choices(
                        capabilities.media.map {
                            it to when (it) {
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

    val tooLarge = remember(document.file) { document.isPdf && document.file.length() > capabilities.maxDocumentBytes.toLong() }
    val blocked = pagesBad || tooLarge || check !is CampusPrinterState.Ready
    BottomBar(
        summary = if (tooLarge) tooLargeText(capabilities) else if (pagesBad || document.isPdf && total == 0) "" else t("campusPrint.screen.summary", "pages" to count, "sheets" to sheets, "copies" to copies),
    ) {
        ActionButton(t("campusPrint.window.print"), onClick = {
            val job = CampusPrintJob(
                title = document.name,
                copies = copies.toUInt(),
                sides = sides,
                color = color,
                pages = selection.pages ?: return@ActionButton,
            )
            val submittedTurns = turns
            document.retain()
            CampusPrintRun.start(app, job, release = document::release) { documentBytes(document, layout, submittedTurns) }?.let(submitted)
        }, modifier = Modifier.fillMaxWidth(), icon = Icons.Rounded.Print, enabled = !blocked)
    }
}

@Composable
private fun StatusLine(check: CampusPrinterState?, onCheckAgain: () -> Unit) {
    when (check) {
        null -> Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 2.dp, color = Theme.colors.muted)
            Text(t("campusPrint.screen.checking"), style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
        }
        is CampusPrinterState.Ready -> Tag(
            t("tools.campusPrinter.readyToPrint") + " · " + t("tools.campusPrinter.billedTo", "id" to check.studentId),
            Theme.colors.ok, Theme.colors.okSoft,
        )
        is CampusPrinterState.Problem -> NoticeBanner(Theme.colors.warnSoft) {
            Text(text(check.message), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink)
            ActionButton(t("tools.checkAgain"), onCheckAgain, level = ButtonLevel.Secondary, icon = Icons.Rounded.Refresh)
        }
    }
}

@Composable
internal fun PrintCard(verticalPadding: Dp = Theme.cardPadding, content: @Composable ColumnScope.() -> Unit) {
    Card {
        Column(
            Modifier.padding(horizontal = Theme.cardPadding, vertical = verticalPadding),
            verticalArrangement = Arrangement.spacedBy(Theme.space6),
            content = content,
        )
    }
}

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
internal fun BottomBar(summary: String, plain: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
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
