package app.isctcompanion.features.today

import app.isctcompanion.design.PageRelease
import androidx.compose.foundation.gestures.AnchoredDraggableState
import androidx.compose.foundation.gestures.DraggableAnchors
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.anchoredDraggable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.overscroll
import androidx.compose.foundation.rememberOverscrollEffect
import kotlin.math.abs
import app.isctcompanion.design.t
import app.isctcompanion.core.OccurrenceKind
import androidx.compose.ui.zIndex
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.TodayClass
import app.isctcompanion.design.Card
import app.isctcompanion.design.Format
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.features.map.RoomMapButton
import app.isctcompanion.design.Tag
import app.isctcompanion.design.Theme
import app.isctcompanion.design.courseColor
import app.isctcompanion.design.courseZoomSource
import app.isctcompanion.design.nowTint
import app.isctcompanion.design.tabular
import java.time.Instant

private val stackCardHeight = 150.dp
/** How far each card behind shows below the one in front. */
private val stackStep = 16.dp
/** How much narrower each card behind is. */
private const val stackShrink = 0.07f
/** How far a pull brings the next card all the way forward. */
private val stackTurn = 60.dp

/** The next class and up to two after it (Core's `upcoming`), stacked like
 * grouped notifications: swipe up for the next card, down to go back. The
 * stack keeps one height, so the page never moves while it turns, and it
 * takes every vertical drag that starts on it: past either end the stack
 * only stretches (the platform's overscroll), so the drag never reaches the
 * list's scrolling or its pull to refresh. */
@Composable
internal fun ClassStack(items: List<TodayClass>, now: Instant) {
    if (items.isEmpty()) return
    val turn = with(LocalDensity.current) { stackTurn.toPx() }
    // Card `i` rests at offset -i × turn: pulling up brings later cards. Only
    // the cards beside the one at rest are anchors, so a drag turns one card,
    // as on iOS.
    fun beside(card: Int) = DraggableAnchors {
        for (i in (card - 1).coerceAtLeast(0)..(card + 1).coerceAtMost(items.lastIndex)) i at -i * turn
    }
    // The card in front survives leaving 今日 for the map or a course, as on
    // iOS, where the page stays under them; other classes start at the first.
    var front by rememberSaveable(items.firstOrNull()?.startsAt, items.size) { mutableIntStateOf(0) }
    val stack = remember(items.firstOrNull()?.startsAt, items.size, turn) {
        val start = front.coerceIn(0, items.lastIndex)
        AnchoredDraggableState(start, beside(start))
    }
    LaunchedEffect(stack, stack.settledValue) {
        stack.updateAnchors(beside(stack.settledValue))
        front = stack.settledValue
    }
    val interactions = remember { MutableInteractionSource() }
    val index = stack.targetValue.coerceAtMost(items.lastIndex)
    // Where the stack stands, in cards: whole at rest, between two while a
    // drag brings the next or previous card in.
    val position = -stack.offset / turn
    val overscroll = rememberOverscrollEffect()
    PageRelease.Ticks(stack, interactions)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { SectionLabel(stackTitle(items[index], index == 0, now)) }
        if (items.size > 1) {
            Text(
                "${index + 1} / ${items.size}", style = MaterialTheme.typography.bodySmall.tabular(),
                color = Theme.colors.muted, modifier = Modifier.padding(end = Theme.space2),
            )
        }
    }
    Box(
        Modifier
            .fillMaxWidth()
            .height(stackCardHeight + stackStep * minOf(items.size - 1, 2))
            .overscroll(overscroll)
            .anchoredDraggable(
                stack, Orientation.Vertical,
                interactionSource = interactions,
                overscrollEffect = overscroll,
                // A tap while a card still settles reaches the card or its
                // map button; by default it would only stop the settle, and
                // quick taps kept restarting it. A drag still catches it.
                startDragImmediately = false,
                flingBehavior = PageRelease.flingBehavior(stack),
            ),
    ) {
        val height = with(LocalDensity.current) { stackCardHeight.toPx() }
        val step = with(LocalDensity.current) { stackStep.toPx() }
        items.forEachIndexed { at, item ->
            val depth = at - position
            Box(
                Modifier
                    .zIndex(items.size - abs(depth))
                    .graphicsLayer {
                        translationY = when {
                            depth < 0 -> depth * height / 3
                            else -> depth * step
                        }
                        val scale = if (depth <= 0) 1f else 1f - depth * stackShrink
                        scaleX = scale
                        scaleY = scale
                        transformOrigin = TransformOrigin(0.5f, 0f)
                        alpha = when {
                            depth <= -1 -> 0f
                            depth < 0 -> 1 + depth
                            else -> 1f
                        }
                    },
            ) {
                StackCard(item, now, leads = at == 0, enabled = at == index, zoom = "stack-$at")
                if (depth > 0) {
                    // Cards behind dim a little per level, so the stack reads as layers.
                    Box(
                        Modifier
                            .matchParentSize()
                            .clip(RoundedCornerShape(Theme.radiusPanel))
                            .background(Color.Black.copy(alpha = (0.04f * depth).coerceAtMost(0.1f))),
                    )
                }
            }
        }
    }
}

/** The card's day, said once above the stack: 次の授業 for the first class
 * still to come today, then today, tomorrow or the date. */
@Composable
private fun stackTitle(item: TodayClass, first: Boolean, now: Instant): String {
    val exam = item.occurrence.kind == OccurrenceKind.EXAM
    val date = Format.civilDate(item.occurrence.date)
    val today = Format.today(now)
    return when (date) {
        today -> if (first) t(if (exam) "today.nextExam" else "today.nextClass") else t("today.laterToday")
        today.plusDays(1) -> t(if (exam) "today.tomorrowsExam" else "today.tomorrowsClass")
        else -> Format.dayTitle(item.occurrence.date)
    }
}

/** One class in the stack: periods, start time and room in large figures, and
 * how long until it starts while that is today. */
@Composable
private fun StackCard(item: TodayClass, now: Instant, leads: Boolean, enabled: Boolean, zoom: String) {
    val tint = courseColor(item.occurrence.color)
    val navigator = LocalNavigator.current
    val id = item.occurrence.courseId
    val exam = item.occurrence.kind == OccurrenceKind.EXAM
    val quiz = exam && item.occurrence.quiz == true
    val starts = Format.date(item.startsAt)
    val today = starts?.let { Format.tokyo(it).toLocalDate() == Format.today(now) } == true
    Box(
        Modifier
            .fillMaxWidth()
            .height(stackCardHeight)
            .courseZoomSource(zoom.takeIf { enabled && id != null })
            .shadow(6.dp, RoundedCornerShape(Theme.radiusPanel))
            .clip(RoundedCornerShape(Theme.radiusPanel))
            .background(Theme.colors.surface),
    ) {
        Hero(
            Modifier.fillMaxHeight().nowTint(tint, Theme.colors, RoundedCornerShape(Theme.radiusPanel)),
            onClick = id?.takeIf { enabled }?.let { { navigator.openCourse(it, zoom) } },
        ) {
            HeroLine(listOfNotNull(if (quiz) t("common.quiz") else if (exam) t("common.exam") else null, Format.periods(item.periods)).joinToString(" · "), if (exam) Theme.colors.warn else tint) {
                if (leads && today) {
                    val minutes = maxOf(Format.minutes(starts, now), 0)
                    Tag(
                        if (minutes < 60) t("today.countMinLeft", "count" to minutes) else Format.time(starts),
                        color = if (exam) Theme.colors.warn else tint, soft = Theme.colors.surface, counting = true,
                    )
                }
            }
            // The map button sits over the card here, beside the room.
            Row(
                Modifier.padding(end = 44.dp),
                verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(Theme.space6),
            ) {
                Text(
                    item.occurrence.startTime, fontWeight = FontWeight.Bold,
                    style = MaterialTheme.typography.displaySmall.tabular(), color = Theme.colors.ink, maxLines = 1,
                )
                Text(
                    item.occurrence.roomLabel, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold,
                    color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(bottom = Theme.space2),
                )
            }
            Text(
                item.occurrence.title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold,
                color = Theme.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        // Over the card, not inside it: a button cannot sit inside the
        // button that opens the course. Only the front card's is live, and
        // nothing shows until Core can place the room.
        if (enabled) {
            RoomMapButton(
                item.occurrence.room,
                Modifier.align(Alignment.CenterEnd).padding(end = Theme.space3).size(44.dp).clip(CircleShape),
            ) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Box(Modifier.size(36.dp).clip(CircleShape).background(Theme.colors.surface), contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Map, null, tint = Theme.colors.accent, modifier = Modifier.size(18.dp))
                    }
                }
            }
        }
    }
}
