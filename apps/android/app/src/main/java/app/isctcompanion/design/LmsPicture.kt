package app.isctcompanion.design

import app.isctcompanion.core.SchoolAuthProfile
import kotlinx.coroutines.CancellationException
import app.isctcompanion.core.LocalFile
import app.isctcompanion.core.AppModel
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.isct.design.IsctTokens
import app.isctcompanion.LocalModel
import app.isctcompanion.core.LessonItemKind
import app.isctcompanion.core.LmsBlock
import app.isctcompanion.core.Material
import app.isctcompanion.core.SchoolSessionState
import java.io.File
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

/** A picture in LMS text, loaded by Core like any course file and within its
 * automatic download limit. It is as wide as the text has room for, never
 * enlarged, and opens what the teacher linked it to, else itself. One that
 * cannot be loaded is a file row in its place, until the LMS account signs
 * in again. */
@Composable
fun LmsPicture(picture: LmsBlock.Picture, courseId: String) {
    val model = LocalModel.current
    val signedIn = model.accounts.session(SchoolAuthProfile.SCIENCE)?.state == SchoolSessionState.NORMAL
    var bitmap by remember(picture.source) { mutableStateOf<Bitmap?>(null) }
    var lost by remember(picture.source) { mutableStateOf(false) }
    LaunchedEffect(picture.source, signedIn) {
        if (bitmap != null || (lost && !signedIn)) return@LaunchedEffect
        lost = false
        val file = loadPicture(model, courseId, picture.source)
        // Wider than the widest text on a tablet, in its pixels.
        val loaded = file?.let { runCatching { readPicture(File(it.path), 2400) }.getOrNull() }
        currentCoroutineContext().ensureActive()
        bitmap = loaded
        lost = loaded == null
    }
    if (lost) return MaterialButton(picture.name, LessonItemKind.FILE, picture.opens, courseId)

    val opening = rememberMaterialOpening()
    val shape = RoundedCornerShape(Theme.radiusChip)
    val tap = Modifier
        .semantics { contentDescription = picture.name }
        .clickable(enabled = !opening.busy) { opening.open(courseId, picture.opens, picture.name) }
    val shown = bitmap
    val width = picture.width?.toInt()
    val height = picture.height?.toInt()
    when {
        shown != null -> Image(
            shown.asImageBitmap(), null,
            modifier = Modifier
                .widthIn(max = minOf(width ?: shown.width, shown.width).dp)
                .fillMaxWidth()
                .aspectRatio(shown.width.toFloat() / shown.height)
                .clip(shape)
                .background(IsctTokens.colorPaper)
                .then(tap),
        )
        // Until it is there: as tall as its size says, or a few lines.
        width != null && height != null -> Box(
            Modifier
                .widthIn(max = width.dp)
                .fillMaxWidth()
                .aspectRatio(width.toFloat() / height)
                .clip(shape)
                .background(Theme.colors.surface2)
                .then(tap),
        )
        else -> Box(Modifier.fillMaxWidth().height(100.dp).clip(shape).background(Theme.colors.surface2).then(tap))
    }
    opening.Banner()
}

/** The picture's file, or null for one that cannot be had now: its place in
 * the text then offers the file itself, which says why. */
private suspend fun loadPicture(model: AppModel, courseId: String, source: String): LocalFile? = try {
    (model.courses.loadPicture(courseId, source) as? Material.Ready)?.file
} catch (error: CancellationException) {
    throw error
} catch (error: Exception) {
    null
}
