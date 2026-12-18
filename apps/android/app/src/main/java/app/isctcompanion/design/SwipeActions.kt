package app.isctcompanion.design

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.DraggableAnchors
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.anchoredDraggable
import androidx.compose.foundation.gestures.animateTo
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import kotlinx.coroutines.launch

/** One thing a row offers once it is swiped aside: [ink] on [fill]. */
class RowAction(
    val label: String,
    val icon: ImageVector,
    val fill: Color,
    val ink: Color,
    val act: () -> Unit,
)

/** An action's width while the row has room for them all. */
private val actionWidth = 72.dp

/** The row that shows its actions: opening one closes the other. */
private var openRow by mutableStateOf<AnchoredDraggableState<Boolean>?>(null)

/** A row that swipes left to show [actions] at its right end and stays there,
 * as iOS's trailing `swipeActions` do; a tap on the row, a swipe back or an
 * action closes it. No swipe acts by itself. Material 3 has only
 * `SwipeToDismissBox`, which cannot rest half open, so this builds on
 * Compose's `anchoredDraggable`. TalkBack offers the actions on the row. */
@Composable
fun SwipeActionRow(actions: List<RowAction>, onClick: () -> Unit, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val state = remember { AnchoredDraggableState(false, DraggableAnchors { false at 0f }) }
    var width by remember { mutableIntStateOf(0) }
    val reveal = minOf(width.toFloat(), with(density) { actionWidth.toPx() } * actions.size)
    LaunchedEffect(reveal) {
        state.updateAnchors(
            DraggableAnchors {
                false at 0f
                if (reveal > 0f) true at -reveal
            },
        )
    }
    val opening = state.targetValue
    LaunchedEffect(opening) {
        if (opening) openRow = state else if (openRow === state) openRow = null
    }
    val other = openRow.let { it != null && it !== state }
    LaunchedEffect(other) { if (other && state.targetValue) state.animateTo(false, PageRelease.spring()) }
    DisposableEffect(state) { onDispose { if (openRow === state) openRow = null } }
    val aside by remember { derivedStateOf { state.offset < 0f } }
    val close = { scope.launch { state.animateTo(false, PageRelease.spring()) } }

    Box(
        Modifier
            .fillMaxWidth()
            .onSizeChanged { width = it.width }
            .anchoredDraggable(state, Orientation.Horizontal, flingBehavior = PageRelease.flingBehavior(state)),
    ) {
        if (aside) {
            Box(Modifier.matchParentSize(), contentAlignment = Alignment.CenterEnd) {
                Row(Modifier.width(with(density) { reveal.toDp() }).fillMaxHeight()) {
                    for (action in actions) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(Theme.space1, Alignment.CenterVertically),
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxHeight()
                                .background(action.fill)
                                .clickable {
                                    close()
                                    action.act()
                                }
                                .padding(horizontal = Theme.space1),
                        ) {
                            Icon(action.icon, null, tint = action.ink, modifier = Modifier.size(18.dp))
                            Text(
                                action.label, style = MaterialTheme.typography.labelSmall, color = action.ink,
                                textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
        Box(
            Modifier
                .offset { IntOffset(state.offset.roundToInt(), 0) }
                .background(Theme.colors.surface)
                .clickable { if (aside) close() else onClick() }
                .semantics {
                    customActions = actions.map { action ->
                        CustomAccessibilityAction(action.label) {
                            action.act()
                            true
                        }
                    }
                },
        ) { content() }
    }
}
