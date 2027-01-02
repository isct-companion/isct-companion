package app.isctcompanion.features.tools

import app.isctcompanion.design.Motion
import app.isctcompanion.design.LocalReducedMotion
import androidx.compose.animation.scaleOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.fadeIn
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.fillMaxSize
import androidx.activity.compose.BackHandler
import androidx.compose.runtime.SideEffect
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.MapRoute
import app.isctcompanion.PrintGuideRoute
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import app.isctcompanion.features.settings.SchoolOtpCodeRow

private const val COLUMNS = 4

/** The bar's tools and the panel that shows all of them. */
@Stable
internal class ToolBarState(private val navigate: (Any) -> Unit, private val showCode: () -> Unit) {
    internal var wifi by mutableStateOf<CampusWifiSignIn?>(null)
    var open by mutableStateOf(false)
        private set
    var editing by mutableStateOf(false)
        private set

    fun toggleOpen() {
        open = !open
        editing = false
    }

    fun toggleEditing() {
        editing = !editing
    }

    fun isBusy(tool: Tool) = tool == Tool.Wifi && wifi?.busy == true

    fun use(tool: Tool) {
        // The sign-in's steps show on its tile; anything else covers the page.
        if (open && tool != Tool.Wifi) toggleOpen()
        when (tool) {
            Tool.Map -> navigate(MapRoute())
            Tool.Print -> navigate(PrintGuideRoute)
            Tool.Wifi -> wifi?.takeIf { !it.busy }?.start?.invoke()
            Tool.Code -> showCode()
        }
    }
}

@Composable
internal fun rememberToolBar(): ToolBarState {
    val navigator = LocalNavigator.current
    val wifi = rememberCampusWifiSignIn()
    var showsCode by remember { mutableStateOf(false) }
    if (showsCode) CodeDialog { showsCode = false }
    val bar = remember(navigator) { ToolBarState(navigator::open) { showsCode = true } }
    SideEffect { bar.wifi = wifi }
    return bar
}

/** The tools kept in the bar, then the way to all of them. A large text size
 * leaves the title room by showing one fewer. */
@Composable
internal fun ToolButtons(bar: ToolBarState) {
    val fits = if (LocalDensity.current.fontScale > 1.3f) PinnedTools.LIMIT - 1 else PinnedTools.LIMIT
    for (tool in PinnedTools.tools.take(fits)) {
        IconButton(onClick = { bar.use(tool) }, modifier = Modifier.size(44.dp)) {
            if (bar.isBusy(tool)) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            else Icon(tool.icon, t(tool.label), tint = Theme.colors.accent)
        }
    }
    IconButton(onClick = bar::toggleOpen, modifier = Modifier.size(44.dp)) {
        Icon(
            if (bar.open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
            t(if (bar.open) "toolbar.hide" else "toolbar.show"), tint = Theme.colors.muted,
        )
    }
}

/** Every tool by name, and which of them the bar keeps. Floats over the page,
 * which stays where it is; a tap beside it or Back closes it. */
@Composable
internal fun ToolPanel(bar: ToolBarState) {
    BackHandler(bar.open) { bar.toggleOpen() }
    if (bar.open) {
        Box(Modifier.fillMaxSize().pointerInput(bar) { detectTapGestures { bar.toggleOpen() } })
    }
    val reduced = LocalReducedMotion.current
    val corner = TransformOrigin(1f, 0f)
    AnimatedVisibility(
        bar.open,
        enter = if (reduced) fadeIn(Motion.fast()) else scaleIn(Motion.baseSpring(), 0.9f, corner) + fadeIn(Motion.fast()),
        exit = if (reduced) fadeOut(Motion.fast()) else scaleOut(Motion.baseSpring(), 0.9f, corner) + fadeOut(Motion.fast()),
    ) {
        Surface(
            shape = RoundedCornerShape(Theme.radiusSurface),
            color = Theme.colors.surface,
            shadowElevation = 12.dp,
            // Room for its shadow, which the animation's bounds would cut.
            modifier = Modifier.fillMaxWidth().padding(start = Theme.gutter, end = Theme.gutter, bottom = Theme.space10),
        ) {
            Column(
                Modifier.padding(start = Theme.space6, end = Theme.space6, top = Theme.space6, bottom = Theme.space2),
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
            ) {
                for (row in Tool.entries.chunked(COLUMNS)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                        for (tool in row) ToolTile(tool, bar, Modifier.weight(1f))
                        repeat(COLUMNS - row.size) { Box(Modifier.weight(1f)) }
                    }
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        if (bar.editing) {
                            Text(
                                t("toolbar.pinHint", "count" to PinnedTools.LIMIT),
                                style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted,
                            )
                        }
                    }
                    TextButton(onClick = bar::toggleEditing) { Text(t(if (bar.editing) "common.done" else "common.edit")) }
                }
            }
        }
    }
}

/** Opens its tool; while the bar is edited, puts it there or takes it out. */
@Composable
private fun ToolTile(tool: Tool, bar: ToolBarState, modifier: Modifier = Modifier) {
    val pinned = tool in PinnedTools.tools
    Surface(
        onClick = { if (bar.editing) PinnedTools.toggle(tool) else bar.use(tool) },
        shape = RoundedCornerShape(Theme.radiusBlock),
        color = if (bar.editing && pinned) Theme.colors.accentSoft else Theme.colors.surface2,
        border = if (bar.editing) BorderStroke(1.dp, if (pinned) Theme.colors.accent else Theme.colors.line) else null,
        modifier = if (bar.editing) modifier.semantics { selected = pinned } else modifier,
    ) {
        Column(
            Modifier.padding(vertical = Theme.space6, horizontal = Theme.space2),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Theme.space3),
        ) {
            if (bar.isBusy(tool)) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
            else Icon(if (bar.editing && pinned) Icons.Rounded.CheckCircle else tool.icon, null, tint = Theme.colors.accent)
            Text(
                t(tool.label), style = MaterialTheme.typography.labelMedium, color = Theme.colors.ink,
                textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** The school's sign-in code, to read or copy. */
@Composable
private fun CodeDialog(dismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(t("toolbar.code")) },
        text = { SchoolOtpCodeRow() },
        confirmButton = { TextButton(onClick = dismiss) { Text(t("common.done")) } },
    )
}
