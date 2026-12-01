package app.isctcompanion.design

import androidx.compose.animation.core.SpringSpec
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.AnchoredDraggableDefaults
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.TargetedFlingBehavior
import androidx.compose.foundation.pager.PagerDefaults
import androidx.compose.foundation.pager.PagerSnapDistance
import androidx.compose.foundation.pager.PagerState
import androidx.compose.runtime.Composable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.Density
import app.isct.design.IsctTokens
import kotlin.math.PI
import kotlin.math.abs
import kotlinx.coroutines.launch

/** How every page drag on the phone ends: the timetable's weeks, a course's
 * lessons and 今日's class stack turn by one rule, settle with one spring and
 * tick as a page turns, as `PageRelease` in the iOS app does (slotledger
 * njpakq). Compose's own `HorizontalPager` and `anchoredDraggable` follow the
 * finger, take the fling and let a new drag catch a settling page; this only
 * gives them the shared values. Compose fixes the flick that turns a page
 * (400 dp/s for a pager, 125 dp/s for anchors), so the iOS app takes the
 * pager's as its token. */
object PageRelease {
    /** The settle: a spring of the slow length that springs a little past
     * its place before it rests (`motion.gesture.settle-bounce`), as SwiftUI's
     * `interpolatingSpring(duration:bounce:)` on iOS. */
    fun <T> spring(): SpringSpec<T> =
        spring(dampingRatio = 1f - IsctTokens.motionGestureSettleBounce.toFloat(), stiffness = omega * omega)

    /** One page per fling, turning past the turn distance (half the page when
     * that is shorter). */
    @Composable
    fun flingBehavior(state: PagerState): TargetedFlingBehavior {
        val turn = with(LocalDensity.current) { IsctTokens.motionGestureTurnDistance.toPx() }
        // Read through derivedStateOf: the layout info changes every frame.
        val page by remember(state) { derivedStateOf { state.layoutInfo.pageSize } }
        return PagerDefaults.flingBehavior(
            state = state,
            pagerSnapDistance = PagerSnapDistance.atMost(1),
            snapAnimationSpec = spring(),
            snapPositionalThreshold = if (page == 0) 0.5f else (turn / page).coerceAtMost(0.5f),
        )
    }

    @Composable
    fun <T> flingBehavior(state: AnchoredDraggableState<T>): TargetedFlingBehavior {
        val turn = with(LocalDensity.current) { IsctTokens.motionGestureTurnDistance.toPx() }
        return AnchoredDraggableDefaults.flingBehavior(
            state = state,
            positionalThreshold = { distance -> minOf(turn, distance / 2) },
            animationSpec = spring(),
        )
    }

    /** A light tick each time the page a drag heads for changes, while the
     * finger moves and as its fling settles. A button or an accessibility
     * action ticks through [tick]; a tap on a chip or a jump (今日, the
     * picker) does not, as on iOS. */
    @Composable
    fun Ticks(pager: PagerState) =
        Ticks(pager, pager.interactionSource, { pager.isScrollInProgress }) { pager.targetPage }

    @Composable
    fun Ticks(state: AnchoredDraggableState<Int>, interactions: InteractionSource) =
        Ticks(state, interactions, { state.isAnimationRunning }) { state.targetValue }

    @Composable
    private fun Ticks(key: Any, interactions: InteractionSource, moving: () -> Boolean, target: () -> Int) {
        val haptics = LocalHapticFeedback.current
        LaunchedEffect(key) {
            // From the finger's touch until the page it threw rests. Snapshot
            // state, so the end of a drag that leaves nothing moving is seen.
            val dragging = mutableStateOf(false)
            var turning = false
            launch {
                interactions.interactions.collect {
                    dragging.value = it is DragInteraction.Start
                    if (dragging.value) turning = true
                }
            }
            var last = target()
            snapshotFlow { Triple(target(), moving(), dragging.value) }.collect { (page, inMotion, held) ->
                if (turning && page != last) tick(haptics)
                if (!held && !inMotion) turning = false
                last = page
            }
        }
    }

    /** The tick of a page turn. */
    fun tick(haptics: HapticFeedback) = haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)

    /** Where a release goes when the page does not follow the finger (Reduce
     * Motion): 1 to the next page, -1 back, 0 to stay. [travel] and
     * [velocity] (px/s) run along the drag, negative toward the next page. */
    fun step(travel: Float, velocity: Float, page: Float, density: Density): Int = with(density) {
        if (travel == 0f) return 0
        val along = if (travel < 0) -velocity else velocity
        val far = abs(travel) > minOf(IsctTokens.motionGestureTurnDistance.toPx(), page / 2)
        val flick = IsctTokens.motionGestureFlickVelocity.toPx()
        if (along <= -flick || !(far || along > flick)) 0 else if (travel < 0) 1 else -1
    }

    /** The natural frequency of a spring of the slow length. */
    private val omega = 2 * PI.toFloat() / (IsctTokens.motionDurationSlow / 1000f)
}
