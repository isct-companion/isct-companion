package app.isctcompanion.features.timetable

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.EditCalendar
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import app.isctcompanion.LocalModel
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.CalendarExportScope
import app.isctcompanion.design.Format
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The shown quarter as an .ics, written by Core as the desktop's ICSを書き出す,
 * handed to the share sheet (Calendar, Drive, Mail). */
@Composable
internal fun ExportButton(term: String?) {
    val model = LocalModel.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var menu by remember(term) { mutableStateOf(false) }
    var exporting by remember { mutableStateOf(false) }
    fun export(term: String, exportScope: CalendarExportScope) {
        if (exporting) return
        menu = false
        exporting = true
        scope.launch {
            try {
                share(context, term, exportScope, model.quarterIcs(term, exportScope))
            } catch (error: CancellationException) {
                throw error
            } catch (error: Exception) {
                model.notices.show(t("settings.main.exportFailedReason", "reason" to AppModel.describe(error)))
            } finally {
                exporting = false
            }
        }
    }
    Box {
        IconButton(
            onClick = { menu = true },
            enabled = term != null && !exporting,
            colors = IconButtonDefaults.iconButtonColors(contentColor = Theme.colors.accent),
        ) {
            Icon(Icons.Rounded.Share, t("common.exportICS"))
        }
        if (term != null) {
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                Text(
                    t("common.exportICS") + " · " + Format.term(term), style = MaterialTheme.typography.labelMedium,
                    color = Theme.colors.muted, modifier = Modifier.padding(horizontal = Theme.space6, vertical = Theme.space3),
                )
                DropdownMenuItem(
                    text = { Text(t("common.coursesOnly")) }, leadingIcon = { Icon(Icons.Rounded.CalendarMonth, null) },
                    onClick = { export(term, CalendarExportScope.COURSES) },
                )
                DropdownMenuItem(
                    text = { Text(t("common.coursesWeeklyEvents")) }, leadingIcon = { Icon(Icons.Rounded.EditCalendar, null) },
                    onClick = { export(term, CalendarExportScope.COURSES_AND_EVENTS) },
                )
            }
        }
    }
}

private suspend fun share(context: Context, term: String, scope: CalendarExportScope, text: String) {
    val suffix = if (scope == CalendarExportScope.COURSES_AND_EVENTS) "-with-events" else ""
    val file = withContext(Dispatchers.IO) {
        File(context.cacheDir, "exports").apply { mkdirs() }.resolve("IsctCompanion-$term$suffix.ics").apply { writeText(text) }
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val send = Intent(Intent.ACTION_SEND).setType("text/calendar").putExtra(Intent.EXTRA_STREAM, uri)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, file.name))
}
