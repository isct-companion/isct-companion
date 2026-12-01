package app.isctcompanion.widgets

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.longPreferencesKey
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.GlanceTheme
import androidx.glance.LocalSize
import androidx.glance.currentState
import androidx.glance.action.Action
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.components.Scaffold
import androidx.glance.appwidget.provideContent
import androidx.glance.appwidget.state.updateAppWidgetState
import androidx.glance.color.ColorProvider
import androidx.glance.state.PreferencesGlanceStateDefinition
import androidx.glance.layout.Column
import androidx.glance.ColorFilter
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.background
import androidx.glance.appwidget.cornerRadius
import androidx.glance.layout.Alignment
import androidx.glance.layout.Row
import androidx.glance.layout.size
import androidx.glance.layout.width
import app.isctcompanion.R
import app.isctcompanion.design.courseMix
import app.isctcompanion.design.parseCourseColor
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import app.isct.design.IsctTokens
import app.isct.design.IsctTokensDark
import app.isctcompanion.MainActivity
import app.isctcompanion.design.MessageCatalog
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

class ClassesWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = ClassesWidget
}

class AssignmentsWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = AssignmentsWidget
}

private object ClassesWidget : SchoolWidget(Purpose.Courses)
private object AssignmentsWidget : SchoolWidget(Purpose.Assignments)

internal suspend fun refreshWidgets(context: Context, courses: Boolean, assignments: Boolean) {
    if (courses) ClassesWidget.refresh(context)
    if (assignments) AssignmentsWidget.refresh(context)
}

// Glance text consumes sizes directly, so use the standard Material type roles.
private val typography = Typography()

private val refreshKey = longPreferencesKey("snapshot-refresh")

private abstract class SchoolWidget(private val purpose: Purpose) : GlanceAppWidget() {
    override val sizeMode = SizeMode.Exact
    override val stateDefinition = PreferencesGlanceStateDefinition

    suspend fun refresh(context: Context) {
        for (id in GlanceAppWidgetManager(context).getGlanceIds(javaClass)) {
            updateAppWidgetState(context, id) { state ->
                state[refreshKey] = (state[refreshKey] ?: 0L) + 1L
            }
            update(context, id)
        }
    }

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        // This path can run in a process that has never opened Rust or Core.
        provideContent {
            val version = currentState<Preferences>()[refreshKey]
            val display = remember(version) { WidgetFile.read(context, purpose, Instant.now()) }
            val language = display.locale ?: context.resources.configuration.locales[0].language
            val catalog = remember(language) { MessageCatalog(context, language) }
            GlanceTheme {
                WidgetContent(context, display, catalog, purpose)
            }
        }
    }
}

// Drawn as iOS draws the same snapshot (bindings/apple-widgets,
// WidgetPresentation.swift), with the widget's size standing in for the iOS
// families: small shows the first class or assignment alone; medium (wide)
// links each row and adds the next classes or assignments; large lists the
// whole day.
@Composable
private fun WidgetContent(context: Context, display: WidgetDisplay, catalog: MessageCatalog, purpose: Purpose) {
    val size = LocalSize.current
    val large = size.height >= 240.dp
    val links = large || size.width >= 250.dp
    Scaffold(
        modifier = GlanceModifier.clickable(open(context, display.destination)),
        backgroundColor = GlanceTheme.colors.widgetBackground,
    ) {
        Column(modifier = GlanceModifier.fillMaxWidth().padding(vertical = IsctTokens.space5)) {
            val primary = display.primary
            when {
                primary == null -> {
                    val icon = when {
                        display.stale -> R.drawable.widget_refresh
                        purpose == Purpose.Courses -> R.drawable.widget_calendar
                        else -> R.drawable.widget_checklist
                    }
                    Status(catalog.string(display.message ?: "widget.openToUpdate"), icon)
                    if (!display.stale) Freshness(display, catalog)
                }
                purpose == Purpose.Courses -> {
                    Heading(catalog.string("widget.phase.${display.phase}"))
                    ClassRow(context, primary, display.zone, hero = true, link = links)
                    Freshness(display, catalog)
                    if (links) {
                        val rows = if (large) display.today.take(5) else display.upcoming.take(2)
                        for (row in rows) {
                            Spacer(GlanceModifier.height(IsctTokens.space3))
                            ClassRow(context, row, display.zone, hero = false, link = true)
                        }
                    }
                }
                else -> {
                    Heading(catalog.string(purpose.label))
                    val count = if (large) 6 else if (links) 3 else 1
                    (listOf(primary) + display.upcoming).take(count).forEachIndexed { index, row ->
                        if (index > 0) Spacer(GlanceModifier.height(IsctTokens.space3))
                        AssignmentRow(context, row, display.zone, catalog, hero = index == 0, link = links)
                    }
                    Freshness(display, catalog)
                }
            }
        }
    }
}

@Composable
private fun Heading(text: String) {
    Text(
        text,
        style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = typography.labelMedium.fontSize, fontWeight = FontWeight.Medium),
        maxLines = 1,
    )
    Spacer(GlanceModifier.height(IsctTokens.space1))
}

@Composable
private fun Status(text: String, icon: Int) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Image(
            ImageProvider(icon), null,
            modifier = GlanceModifier.size(16.dp),
            colorFilter = ColorFilter.tint(GlanceTheme.colors.onSurfaceVariant),
        )
        Spacer(GlanceModifier.width(IsctTokens.space3))
        Text(text, style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = typography.bodyMedium.fontSize, fontWeight = FontWeight.Medium))
    }
}

/** When the snapshot is not fresh, how old it is. */
@Composable
private fun Freshness(display: WidgetDisplay, catalog: MessageCatalog) {
    val at = display.updated ?: return
    Spacer(GlanceModifier.height(IsctTokens.space1))
    Text(
        catalog.string("widget.updated", "time" to formatted(at, display.zone, true)),
        style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = typography.labelSmall.fontSize),
        maxLines = 1,
    )
}

/** A class on its course colour's soft tint: the first with its room on a
 * line of its own, later ones with room and time on one line. */
@Composable
private fun ClassRow(context: Context, row: WidgetRow, zone: ZoneId, hero: Boolean, link: Boolean) {
    val tint = parseCourseColor(row.color)?.let { ColorProvider(it.copy(alpha = IsctTokens.courseTintSoft.toFloat())) }
    var modifier = GlanceModifier.fillMaxWidth()
    if (tint != null) modifier = modifier.background(tint).cornerRadius(IsctTokens.radiusBlock)
    modifier = modifier.padding(horizontal = IsctTokens.space3, vertical = IsctTokens.space1)
    if (link) modifier = modifier.clickable(open(context, row.destination))
    val muted = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = typography.labelMedium.fontSize)
    val interval = listOfNotNull(row.starts?.let { formatted(it, zone, row.dated) }, row.ends?.let { formatted(it, zone, false) })
        .joinToString("–")
    Column(modifier = modifier) {
        Text(
            row.title,
            style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = if (hero) typography.titleMedium.fontSize else typography.labelMedium.fontSize, fontWeight = FontWeight.Bold),
            maxLines = if (hero) 2 else 1,
        )
        if (hero) {
            row.detail?.let {
                Text(it, style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = typography.bodyMedium.fontSize, fontWeight = FontWeight.Medium), maxLines = 1)
            }
            Text(interval, style = muted, maxLines = 1)
        } else {
            Text(listOfNotNull(row.detail, interval.ifEmpty { null }).joinToString(" · "), style = muted, maxLines = 1)
        }
    }
}

/** An assignment: its course in the course colour mixed into the ink, and
 * when it is due, or since when it is overdue. */
@Composable
private fun AssignmentRow(context: Context, row: WidgetRow, zone: ZoneId, catalog: MessageCatalog, hero: Boolean, link: Boolean) {
    val modifier = GlanceModifier.fillMaxWidth()
    Column(modifier = if (link) modifier.clickable(open(context, row.destination)) else modifier) {
        Text(
            row.title,
            style = TextStyle(color = GlanceTheme.colors.onSurface, fontSize = if (hero) typography.titleMedium.fontSize else typography.labelMedium.fontSize, fontWeight = FontWeight.Bold),
            maxLines = if (hero) 2 else 1,
        )
        row.detail?.let {
            val ink = parseCourseColor(row.color)?.let { course ->
                ColorProvider(
                    day = courseMix(course, IsctTokens.courseTintInk.toFloat(), IsctTokens.colorInk),
                    night = courseMix(course, IsctTokens.courseTintInk.toFloat(), IsctTokensDark.colorInk),
                )
            } ?: GlanceTheme.colors.onSurfaceVariant
            Text(it, style = TextStyle(color = ink, fontSize = typography.labelMedium.fontSize), maxLines = 1)
        }
        row.starts?.let {
            val due = formatted(it, zone, true)
            Text(
                if (row.overdue) catalog.string("widget.overdue", "time" to due) else due,
                style = TextStyle(color = GlanceTheme.colors.onSurfaceVariant, fontSize = typography.labelMedium.fontSize),
                maxLines = 1,
            )
        }
    }
}

private fun formatted(at: Instant, zone: ZoneId, date: Boolean): String =
    // Slashes: a dash only ever joins a range.
    DateTimeFormatter.ofPattern(if (date) "uuuu/MM/dd HH:mm" else "HH:mm", Locale.ROOT).withZone(zone).format(at)

private fun open(context: Context, uri: Uri): Action =
    actionStartActivity(Intent(Intent.ACTION_VIEW, uri, context, MainActivity::class.java))
