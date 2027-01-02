package app.isctcompanion.features.print

import app.isctcompanion.core.resultOf
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.RotateRight
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.isctcompanion.core.CampusPrintImageLayout
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberPdfPages
import app.isctcompanion.design.t
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The image's page as it will print: the paper the way it lies, the
 * printer's margin, the image fitted inside; and a button to turn it. */
@Composable
internal fun ImagePage(document: PrintDocument, layout: CampusPrintImageLayout, turns: Int, onTurn: () -> Unit) {
    val picture by produceState<ImageBitmap?>(null, document.file, turns) {
        value = withContext(Dispatchers.IO) {
            runCatching { decodeUpright(document.file, PREVIEW_SIDE, turns * 90)?.asImageBitmap() }.getOrNull()
        }
    }
    val pageWidth = layout.pageWidth
    val pageHeight = layout.pageHeight
    val boxHeight = if (pageWidth > pageHeight) 150.dp else 210.dp
    val boxWidth = boxHeight * (pageWidth.toFloat() / pageHeight)
    val point = boxHeight / pageHeight.toFloat()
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
                .padding(horizontal = point * layout.insetX.toFloat(), vertical = point * layout.insetY.toFloat()),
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

/** The pages in small, tapped to choose; [chosen] is null when there is nothing to choose. */
@Composable
internal fun PageStrip(document: PrintDocument, chosen: Set<Int>?, onToggle: (Int) -> Unit) {
    val pdf = rememberPdfPages(document.file)?.getOrNull()
    val widthPx = with(LocalDensity.current) { THUMB_WIDTH.roundToPx() }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        items(document.pages) { index ->
            val number = index + 1
            val picture by produceState<ImageBitmap?>(null, pdf, index, widthPx) {
                value = resultOf { pdf?.render(index, widthPx)?.asImageBitmap() }.getOrNull()
            }
            val on = chosen == null || number in chosen
            val marked = chosen != null && number in chosen
            val label = t("campusPrint.screen.page", "number" to number)
            Column(
                Modifier
                    .alpha(if (on) 1f else 0.45f)
                    .toggleable(value = marked, enabled = chosen != null, role = Role.Checkbox) { onToggle(number) }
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

private val THUMB_WIDTH = 52.dp
private val THUMB_HEIGHT = 72.dp
private val BADGE = 18.dp
private const val PREVIEW_SIDE = 800
