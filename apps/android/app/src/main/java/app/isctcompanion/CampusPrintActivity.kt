package app.isctcompanion

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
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
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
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
import androidx.compose.ui.unit.sp
import app.isctcompanion.core.CampusPrintColor
import app.isctcompanion.core.CampusPrintJob
import app.isctcompanion.core.campusPrintSelection
import app.isctcompanion.core.CampusPrintMedia
import app.isctcompanion.core.CampusPrintProgress
import app.isctcompanion.core.CampusPrintMessage
import app.isctcompanion.core.CampusPrintSides
import app.isctcompanion.core.campusPrinterCapabilities
import app.isctcompanion.design.IsctTheme
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import java.io.File
import kotlin.math.max
import kotlin.math.min
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The app's own print screen, "Print to campus printer" in the share sheet.
 *
 * A shared PDF or image opens here instead of in the system's print dialog,
 * so the campus printer is reached the same way on every phone, whatever
 * the maker did to that dialog (HyperOS lists only its built-in printers
 * in its own). The person picks pages from the thumbnails or by number,
 * copies, sides and colour; Core checks the account and the printer as the
 * screen opens, keeps only the chosen pages, bills the student ID and
 * sends. The send outlives the screen ([CampusPrintRun]): the person may
 * leave, and a notification tells how it ended.
 *
 * The shared file is copied into the cache first: the sender's read grant
 * ends with this activity, and the thumbnails and the send read it later.
 */
open class CampusPrintActivity : ComponentActivity() {
    protected open val readerFile: File? get() = null
    protected open val readerName: String? get() = null
    private val model get() = (application as IsctApplication).model

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val uri = if (readerFile != null) null else sharedUri(intent)?.takeIf {
            it.scheme == "content" && it.authority?.substringAfterLast('@') != "${packageName}.files" &&
                checkUriPermission(it, android.os.Process.myPid(), android.os.Process.myUid(), Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED
        }
        setContent {
            IsctTheme(model.records.settings.optString("theme").ifEmpty { "warm" }) {
                PrintScreen(uri, readerFile, readerName, onClose = ::finish)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        CampusPrintRun.visibleScreens++
        CampusPrintRun.refresh(model)
    }

    override fun onStop() {
        CampusPrintRun.visibleScreens--
        super.onStop()
    }

    private fun sharedUri(intent: Intent): Uri? =
        intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
            ?: intent.clipData?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
            ?: intent.data

    companion object {
        fun print(context: Context, file: File, name: String) {
            context.startActivity(Intent(context, ReaderPrintActivity::class.java)
                .putExtra(Intent.EXTRA_STREAM, file.path).putExtra(Intent.EXTRA_TITLE, name))
        }
    }
}

/** Only the non-exported activity accepts a path in the app's own storage. */
class ReaderPrintActivity : CampusPrintActivity() {
    override val readerFile get() = intent.getStringExtra(Intent.EXTRA_STREAM)?.let(::File)
    override val readerName get() = intent.getStringExtra(Intent.EXTRA_TITLE)
}

/** Core's words for a document past its limit. */
private fun tooLargeText(): String = t("campusPrint.notice.tooLarge", "megabytes" to maxDocumentBytes() / (1024 * 1024))

/** Core's words for how a print ended or why it would not go through. */
internal fun text(message: CampusPrintMessage): String =
    t(message.key, *message.args.map { (name, value) -> Pair<String, Any>(name, value) }.toTypedArray())

// ---- The screen ----

private sealed interface PrinterCheck {
    data object Checking : PrinterCheck
    data class Ready(val studentId: String) : PrinterCheck
    data class Problem(val message: String) : PrinterCheck
}

@Composable
private fun PrintScreen(uri: Uri?, localFile: File?, name: String?, onClose: () -> Unit) {
    val context = LocalContext.current
    val app = context.applicationContext as IsctApplication
    val run by CampusPrintRun.state.collectAsState()
    val loaded by produceState<LoadedPrintDocument>(LoadedPrintDocument.Loading, uri, localFile) {
        var opened: LoadedPrintDocument? = null
        try {
            withContext(Dispatchers.IO) { opened = loadPrintDocument(context, uri, localFile, name) }
            value = opened ?: LoadedPrintDocument.Unsupported
            awaitDispose {}
        } finally {
            (opened as? LoadedPrintDocument.Ready)?.document?.release()
        }
    }
    fun close() {
        (run as? CampusPrintProgress.Ended)?.let { CampusPrintRun.acknowledge(app.model, it.id) }
        onClose()
    }
    Column(
        Modifier
            .fillMaxSize()
            .background(Theme.colors.bg)
            .safeDrawingPadding(),
    ) {
        TopBar(::close)
        when (val current = run) {
            is CampusPrintProgress.Sending -> SendingView(current.title, onClose)
            is CampusPrintProgress.Ended -> EndedView(current, ::close, onAgain = { CampusPrintRun.acknowledge(app.model, current.id) })
            CampusPrintProgress.Idle -> when (val document = loaded) {
                LoadedPrintDocument.Loading -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(color = Theme.colors.accent)
                }
                LoadedPrintDocument.TooLarge -> Message(Icons.Rounded.ErrorOutline, tooLargeText(), Theme.colors.warn)
                LoadedPrintDocument.Unsupported -> Message(Icons.Rounded.ErrorOutline, t("campusPrint.screen.otherFiles"), Theme.colors.warn)
                is LoadedPrintDocument.Ready -> SettingsView(app, document.document)
            }
        }
    }
}

@Composable
private fun TopBar(onClose: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .height(56.dp)
            .padding(horizontal = Theme.space2),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconButton(onClick = onClose) {
            Icon(Icons.Rounded.Close, contentDescription = t("common.close"), tint = Theme.colors.ink)
        }
        Text(
            t("campusPrint.window.printToCampusPrinter"),
            modifier = Modifier.weight(1f),
            textAlign = TextAlign.Center,
            fontSize = 17.sp,
            fontWeight = FontWeight.Bold,
            color = Theme.colors.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.width(48.dp))
    }
}

@Composable
private fun ColumnScope.SettingsView(app: IsctApplication, document: PrintDocument) {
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

        Panel {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                Box(
                    Modifier
                        .size(44.dp)
                        .clip(RoundedCornerShape(12.dp))
                        .background(Theme.colors.accentSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Rounded.Description, contentDescription = null, tint = Theme.colors.accent)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                    Text(document.name, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (canChoose) {
                        Text(t("campusPrint.screen.allPages", "count" to total), fontSize = 13.sp, color = Theme.colors.muted)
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
                        fontSize = 12.sp,
                        color = Theme.colors.muted,
                    )
                    if (choosing && canChoose) {
                        Text(
                            t("campusPrint.screen.chooseAll"),
                            modifier = Modifier
                                .clip(RoundedCornerShape(8.dp))
                                .clickable(role = Role.Button) { choosing = false }
                                .padding(horizontal = Theme.space4, vertical = Theme.space5),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = Theme.colors.accent,
                        )
                    }
                }
                PageStrip(document, chosen = if (choosing) chosen.orEmpty() else null, enabled = canChoose, onToggle = ::toggle)
            }
        }

        Panel(padding = 4.dp) {
            OptionRow(t("campusPrint.window.copies"), inline = true) {
                Stepper(copies, onLess = { copies = max(1, copies - 1) }, onMore = { copies = min(maxCopies, copies + 1) })
            }
            if (canChoose) {
                OptionRow(t("campusPrint.screen.pages")) {
                    Segmented(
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
                    Segmented(
                        listOf(false to t("campusPrint.screen.portrait"), true to t("campusPrint.screen.landscape")),
                        landscape,
                    ) { landscape = it }
                }
            }
            OptionRow(t("campusPrint.window.sides")) {
                Segmented(
                    listOf(
                        CampusPrintSides.ONE_SIDED to t("campusPrint.window.oneSided"),
                        CampusPrintSides.LONG_EDGE to t("campusPrint.window.longEdge"),
                        CampusPrintSides.SHORT_EDGE to t("campusPrint.window.shortEdge"),
                    ),
                    sides,
                ) { sides = it }
            }
            OptionRow(t("campusPrint.window.color"), last = document.isPdf) {
                Segmented(
                    listOf(CampusPrintColor.MONO to t("campusPrint.window.blackAndWhite"), CampusPrintColor.COLOR to t("campusPrint.window.inColor")),
                    color,
                ) { color = it }
            }
            // A PDF prints on the paper its pages are made for; only an
            // image is laid out on the paper chosen here.
            if (!document.isPdf) {
                OptionRow(t("campusPrint.screen.paper"), last = true) {
                    Segmented(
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
            fontSize = 12.sp,
            lineHeight = 18.sp,
            color = Theme.colors.muted,
        )
    }

    // Larger than Core takes: refused here, before anything is read.
    val tooLarge = remember(document.file) { document.isPdf && document.file.length() > maxDocumentBytes() }
    val blocked = pagesBad || tooLarge || check is PrinterCheck.Problem || check is PrinterCheck.Checking
    BottomBar(
        summary = if (tooLarge) tooLargeText() else if (pagesBad || document.isPdf && total == 0) "" else t("campusPrint.screen.summary", "pages" to count, "sheets" to sheets, "copies" to copies),
    ) {
        PrimaryButton(t("campusPrint.window.print"), Icons.Rounded.Print, enabled = !blocked) {
            val job = CampusPrintJob(
                title = document.name,
                copies = copies.toUInt(),
                sides = sides,
                color = color,
                pages = selection.pages ?: return@PrimaryButton,
            )
            val layout = ImageLayout(paper, landscape, turn)
            document.retain()
            CampusPrintRun.start(app, job, release = document::release) { documentBytes(document, layout, margin) }
        }
    }
}

@Composable
private fun StatusLine(check: PrinterCheck, onCheckAgain: () -> Unit) {
    when (check) {
        PrinterCheck.Checking -> Pill(Theme.colors.surface, Theme.colors.muted) {
            CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 2.dp, color = Theme.colors.muted)
            Text(t("campusPrint.screen.checking"), fontSize = 13.sp, color = Theme.colors.muted)
        }
        is PrinterCheck.Ready -> Pill(Theme.colors.okSoft, Theme.colors.ok) {
            Box(Modifier.size(8.dp).clip(CircleShape).background(Theme.colors.ok))
            Text(
                t("tools.campusPrinter.readyToPrint") + " · " + t("tools.campusPrinter.billedTo", "id" to check.studentId),
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                color = Theme.colors.ok,
            )
        }
        is PrinterCheck.Problem -> Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Theme.radiusSurface))
                .background(Theme.colors.warnSoft)
                .padding(Theme.space8),
            verticalArrangement = Arrangement.spacedBy(Theme.space5),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space5)) {
                Icon(Icons.Rounded.ErrorOutline, contentDescription = null, tint = Theme.colors.warn)
                Text(check.message, fontSize = 14.sp, lineHeight = 21.sp, color = Theme.colors.ink, modifier = Modifier.weight(1f))
            }
            Row(
                Modifier
                    .clip(RoundedCornerShape(Theme.radiusControl))
                    .clickable(role = Role.Button, onClick = onCheckAgain)
                    .background(Theme.colors.surface)
                    .padding(horizontal = Theme.space7, vertical = Theme.space5),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.space3),
            ) {
                Icon(Icons.Rounded.Refresh, contentDescription = null, tint = Theme.colors.accent, modifier = Modifier.size(18.dp))
                Text(t("tools.checkAgain"), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = Theme.colors.accent)
            }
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
                .shadow(2.dp, RoundedCornerShape(4.dp))
                .clip(RoundedCornerShape(4.dp))
                .background(Color.White)
                .border(1.dp, Theme.colors.line, RoundedCornerShape(4.dp))
                .padding(margin),
            contentAlignment = Alignment.Center,
        ) {
            picture?.let { Image(it, contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize()) }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Theme.space2)) {
            RoundIcon(Icons.Rounded.RotateRight, onTurn, t("campusPrint.screen.rotate"))
            Text(t("campusPrint.screen.rotate"), fontSize = 12.sp, color = Theme.colors.muted)
        }
    }
}

@Composable
private fun PageStrip(document: PrintDocument, chosen: Set<Int>?, enabled: Boolean, onToggle: (Int) -> Unit) {
    val thumbnails = remember(document.file) { Thumbnails(document) }
    DisposableEffect(thumbnails) { onDispose { thumbnails.close() } }
    val widthPx = with(LocalDensity.current) { THUMB_WIDTH.roundToPx() }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        items((1..max(document.pages, 1)).toList(), key = { it }) { number ->
            val picture by produceState<ImageBitmap?>(null, number) { value = thumbnails.page(number - 1, widthPx) }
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
                    val shape = RoundedCornerShape(6.dp)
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
                    fontSize = 11.sp,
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
        Panel {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space6)) {
                CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 3.dp, color = Theme.colors.accent)
                Text(t("campusPrint.window.sending"), fontSize = 17.sp, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
            }
            Text(title, fontSize = 14.sp, color = Theme.colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        Text(
            t("campusPrint.screen.leaveNote"),
            modifier = Modifier.padding(horizontal = Theme.space2),
            fontSize = 13.sp,
            lineHeight = 19.sp,
            color = Theme.colors.muted,
        )
    }
    BottomBar(summary = "") {
        SecondaryButton(t("campusPrint.screen.inBackground"), onClose)
    }
}

@Composable
private fun ColumnScope.EndedView(ended: CampusPrintProgress.Ended, onClose: () -> Unit, onAgain: () -> Unit) {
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
        Text(text(ended.report.message), fontSize = 18.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold, color = Theme.colors.ink, textAlign = TextAlign.Center)
        Text(ended.title, fontSize = 14.sp, color = Theme.colors.muted, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
    BottomBar(summary = "", plain = true) {
        PrimaryButton(t("common.done"), null, enabled = true, onClick = onClose)
        SecondaryButton(t("campusPrint.screen.printAgain"), onAgain)
    }
}

@Composable
private fun Message(icon: ImageVector, message: String, tint: Color) {
    Column(
        Modifier
            .fillMaxSize()
            .padding(Theme.space11),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Theme.space8, Alignment.CenterVertically),
    ) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(44.dp))
        Text(message, fontSize = 15.sp, lineHeight = 22.sp, color = Theme.colors.ink, textAlign = TextAlign.Center)
    }
}

// ---- Pieces ----

@Composable
private fun Panel(padding: Dp = 16.dp, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusSurface))
            .background(Theme.colors.surface)
            .padding(horizontal = Theme.space8, vertical = padding),
        verticalArrangement = Arrangement.spacedBy(Theme.space6),
        content = content,
    )
}

@Composable
private fun Pill(background: Color, ink: Color, content: @Composable () -> Unit) {
    Row(
        Modifier
            .clip(RoundedCornerShape(Theme.radiusControl))
            .background(background)
            .padding(horizontal = Theme.space6, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space4),
    ) {
        content()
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
                Text(label, modifier = Modifier.weight(1f), fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                Column { content() }
            }
        } else {
            Column(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = Theme.space6),
                verticalArrangement = Arrangement.spacedBy(Theme.space5),
            ) {
                Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = Theme.colors.ink)
                content()
            }
        }
        if (!last) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(Theme.colors.line),
            )
        }
    }
}

@Composable
private fun <T> Segmented(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit) {
    val track = RoundedCornerShape(Theme.radiusControl)
    Row(
        Modifier
            .fillMaxWidth()
            .clip(track)
            .background(Theme.colors.line)
            .padding(Theme.space1)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(Theme.space1),
    ) {
        options.forEach { (value, label) ->
            val on = value == selected
            Box(
                Modifier
                    .weight(1f)
                    .height(44.dp)
                    .then(if (on) Modifier.shadow(1.dp, track) else Modifier)
                    .clip(track)
                    .background(if (on) Theme.colors.surface else Color.Transparent)
                    .selectable(selected = on, role = Role.RadioButton) { onSelect(value) },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    label,
                    fontSize = 14.sp,
                    fontWeight = if (on) FontWeight.Bold else FontWeight.Medium,
                    color = if (on) Theme.colors.ink else Theme.colors.muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = Theme.space3),
                )
            }
        }
    }
}

@Composable
private fun Stepper(value: Int, onLess: () -> Unit, onMore: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space2)) {
        RoundIcon(Icons.Rounded.Remove, onLess)
        Text(
            "$value",
            modifier = Modifier.widthIn(min = 36.dp),
            textAlign = TextAlign.Center,
            fontSize = 17.sp,
            fontWeight = FontWeight.Bold,
            color = Theme.colors.ink,
        )
        RoundIcon(Icons.Rounded.Add, onMore)
    }
}

@Composable
private fun RoundIcon(icon: ImageVector, onClick: () -> Unit, label: String? = null) {
    Box(
        Modifier
            .size(44.dp)
            .clip(CircleShape)
            .background(Theme.colors.surface2)
            .border(1.dp, Theme.colors.line, CircleShape)
            .clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = label, tint = Theme.colors.ink, modifier = Modifier.size(20.dp))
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
            Text(summary, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center, fontSize = 13.sp, color = Theme.colors.muted)
        }
        content()
    }
}

@Composable
private fun PrimaryButton(label: String, icon: ImageVector?, enabled: Boolean, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .height(52.dp)
            .clip(RoundedCornerShape(Theme.radiusControl))
            .background(if (enabled) Theme.colors.accent else Theme.colors.line)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val ink = if (enabled) Theme.colors.accentInk else Theme.colors.muted
        if (icon != null) {
            Icon(icon, contentDescription = null, tint = ink, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(label, fontSize = 16.sp, fontWeight = FontWeight.Bold, color = ink)
    }
}

@Composable
private fun SecondaryButton(label: String, onClick: () -> Unit) {
    Box(
        Modifier
            .fillMaxWidth()
            .height(52.dp)
            .clip(RoundedCornerShape(Theme.radiusControl))
            .background(Theme.colors.surface)
            .border(1.dp, Theme.colors.line, RoundedCornerShape(Theme.radiusControl))
            .clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Theme.colors.ink)
    }
}

private val THUMB_WIDTH = 52.dp
private val THUMB_HEIGHT = 72.dp
private val BADGE = 18.dp
private const val PREVIEW_SIDE = 800
