import SwiftUI
import UIKit

/// Which way a page turn goes; callers pick the transition from it.
enum PageStep {
    case previous
    case next
}

/// How every page drag ends once the finger lifts: the timetable's weeks, a
/// course's lessons and 今日's class stack share one rule and one motion, as
/// `PageRelease` in the Android app does (slotledger njpakq).
enum PageRelease {
    /// Where a release goes, or nil to settle back. `travel` and `velocity`
    /// (pt/s) run along the drag's axis, negative toward the next page; `page`
    /// is how far one page lies. A drag past the turn distance (half the page
    /// when that is shorter), or a flick the way it was pulled, turns; a throw
    /// back the other way settles. Whether a page lies that way is the
    /// caller's to say.
    static func step(travel: CGFloat, velocity: CGFloat, page: CGFloat) -> PageStep? {
        guard travel != 0 else { return nil }
        let along = travel < 0 ? -velocity : velocity
        let far = abs(travel) > min(Theme.pageTurnDistance, page / 2)
        let flick = Theme.pageFlickVelocity
        guard along > -flick, far || along > flick else { return nil }
        return travel < 0 ? .next : .previous
    }

    /// The motion from where the finger let go (`from`) to where the page
    /// rests (`to`), carrying on at the finger's `velocity` instead of
    /// starting from still: a spring of the slow length that springs a little
    /// past its place before it rests, as Compose's pager settles on Android.
    /// Its start is capped where a faster throw would only fling it further
    /// past. Swap what is drawn only once the animation is `.removed`: at
    /// `.logicallyComplete` the spring is still on its way, and the swap
    /// jumps it.
    static func settle(from: CGFloat, to: CGFloat, velocity: CGFloat) -> Animation {
        let distance = to - from
        let relative = distance == 0 ? 0 : min(max(velocity / distance, 0), omega)
        return .interpolatingSpring(duration: Theme.motionSlow, bounce: Theme.pageSettleBounce, initialVelocity: relative)
    }

    /// A page turned by a tap, a button or an accessibility action.
    static var turn: Animation { settle(from: 0, to: 1, velocity: 0) }

    /// The spring's natural frequency.
    private static let omega = 2 * .pi / Theme.motionSlow
}

/// The light tick each time the page a drag or a turn heads for changes, as
/// Android ticks on its pager's target page. Callers count it into
/// `.sensoryFeedback(.selection, trigger: ticks.count)`.
struct PageTicks {
    private(set) var count = 0
    private var heading: PageStep?

    /// While the finger moves: the page a release there would turn to without
    /// a flick, if a page lies that way.
    mutating func follow(_ travel: CGFloat, page: CGFloat, open: Bool = true) {
        aim(open ? PageRelease.step(travel: travel, velocity: 0, page: page) : nil)
    }

    /// Where the release, or a button, sends the page.
    mutating func land(_ step: PageStep?) {
        aim(step)
        heading = nil
    }

    private mutating func aim(_ step: PageStep?) {
        guard step != heading else { return }
        heading = step
        count += 1
    }
}

/// Horizontal drags over content turn pages: the content follows the finger
/// one to one up to a third of its width, then with rubber-band damping, and
/// a release turns the page as `PageRelease` decides. With no page in that
/// direction there is only the rubber band.
///
/// The drag is `PagePan`, so edge starts, vertical drags and taps behave as
/// it describes. The course page uses it for lessons; the timetable drives
/// `PagePan` itself for its own week motion.
struct HorizontalPager: ViewModifier {
    let canGoPrevious: Bool
    let canGoNext: Bool
    let turn: (PageStep) -> Void

    @State private var offset: CGFloat = 0
    @State private var width: CGFloat = 0
    @State private var ticks = PageTicks()

    func body(content: Content) -> some View {
        content
            .offset(x: offset)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            .gesture(
                PagePan(
                    moved: { dx in
                        offset = follow(dx)
                        ticks.follow(dx, page: width, open: dx < 0 ? canGoNext : canGoPrevious)
                    },
                    ended: { dx, velocity in finish(dx, velocity: velocity) }))
            .sensoryFeedback(.selection, trigger: ticks.count)
    }

    private func finish(_ dx: CGFloat, velocity: CGFloat) {
        let step = PageRelease.step(travel: dx, velocity: velocity, page: width)
            .flatMap { ($0 == .next ? canGoNext : canGoPrevious) ? $0 : nil }
        ticks.land(step)
        if let step { turn(step) }
        // Inside the rubber band the content moves at a third of the finger.
        let carried = offset == dx ? velocity : velocity / 3
        withAnimation(PageRelease.settle(from: offset, to: 0, velocity: carried)) { offset = 0 }
    }

    /// One to one up to a third of the width, then a third of the rest; only
    /// the damped pull toward an end with no page.
    private func follow(_ dx: CGFloat) -> CGFloat {
        let open = dx < 0 ? canGoNext : canGoPrevious
        guard open else { return dx / 3 }
        let limit = width / 3
        guard abs(dx) > limit else { return dx }
        let sign: CGFloat = dx < 0 ? -1 : 1
        return sign * (limit + (abs(dx) - limit) / 3)
    }
}

extension View {
    /// Turns horizontal drags into previous/next pages (`HorizontalPager`).
    func horizontalPager(canGoPrevious: Bool, canGoNext: Bool, turn: @escaping (PageStep) -> Void) -> some View {
        modifier(HorizontalPager(canGoPrevious: canGoPrevious, canGoNext: canGoNext, turn: turn))
    }
}

/// A page drag along one axis, as a UIKit pan. A SwiftUI `DragGesture`
/// cannot hold off the system's own horizontal pans (iOS 26's back swipe from
/// anywhere on the content, the zoom transition's interactive dismiss), which
/// would pop the page on every right swipe, and as a simultaneous gesture it
/// leaves a button under the finger to fire on release. Every other pan under
/// the finger, the scroll view around the pages included, waits for this one:
/// it declines drags along the other axis (and, sideways, edge starts), which
/// then go to the scroll view and the back gesture as usual, and a drag it
/// takes moves the pages only, never the scroll view with them. Once it
/// begins, taps, presses and long presses under the finger are cancelled, as
/// a scroll view cancels its content's touches; a tap that never moves far
/// enough to start it fires on release with no delay.
struct PagePan: UIGestureRecognizerRepresentable {
    enum Axis {
        case horizontal
        case vertical

        func along(_ point: CGPoint) -> CGFloat {
            self == .horizontal ? point.x : point.y
        }
    }

    /// Sideways drags starting this close to the leading screen edge belong
    /// to the navigation back swipe.
    static let edgeInset: CGFloat = 24

    var axis: Axis = .horizontal
    let moved: (CGFloat) -> Void
    let ended: (_ travel: CGFloat, _ velocity: CGFloat) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator(axis: axis) }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.delegate = context.coordinator
        return pan
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        let travel = axis.along(pan.translation(in: pan.view))
        switch pan.state {
        case .began, .changed: moved(travel)
        case .ended: ended(travel, axis.along(pan.velocity(in: pan.view)))
        case .cancelled, .failed: ended(0, 0)
        default: break
        }
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        let axis: Axis

        init(axis: Axis) {
            self.axis = axis
        }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return false }
            let translation = pan.translation(in: pan.view)
            switch axis {
            case .horizontal:
                let start = pan.location(in: nil).x - translation.x
                return start > PagePan.edgeInset && abs(translation.x) > abs(translation.y)
            case .vertical:
                return abs(translation.y) >= abs(translation.x)
            }
        }

        /// Other pans wait until the pager has declined: the system's
        /// content-wide pans, and the scroll view's, so a drag that turns the
        /// page never also scrolls it (or pulls its refresh). The screen-edge
        /// back swipe never competes: the pager declines edge starts, and a
        /// vertical pager declines sideways drags.
        func gestureRecognizer(
            _ recognizer: UIGestureRecognizer,
            shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            other is UIPanGestureRecognizer && !(other is UIScreenEdgePanGestureRecognizer)
        }
    }
}
