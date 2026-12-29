import SwiftUI
import IsctWidgets
import UIKit

// The finish the content components share (slotledger `approach/mobile-moment-first`). Built
// on SwiftUI's own animation APIs, so Reduce Motion and Dynamic Type apply.

/// The 'now' tint desktop draws on Today's current or next class and Android
/// on its hero card (design/README.md): the course hue at the theme's hero
/// lightness, chroma capped (design/tokens `hero`), fading slightly from top
/// to bottom. Mixing the raw course colour into the surface greyed muted
/// courses, and a corner gradient read as lopsided.
struct CourseTint: View {
    let tint: Color
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let dark = scheme == .dark
        let traits = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
        let top = OKLab(UIColor(tint).resolvedColor(with: traits)).hero(
            lightness: dark ? IsctTokensDark.heroLightness : IsctTokens.heroLightness,
            chroma: dark ? IsctTokensDark.heroChroma : IsctTokens.heroChroma
        )
        let surface = OKLab(UIColor(Theme.surface).resolvedColor(with: traits))
        let fade = dark ? IsctTokensDark.heroFade : IsctTokens.heroFade
        LinearGradient(
            colors: [top.color, surface.mix(top, fade).color],
            startPoint: .top, endPoint: .bottom
        )
    }
}

/// A colour in OKLab, for the hero tint and its fade (desktop uses CSS
/// `oklch(from …)` and `color-mix(in oklab)`, Android Compose's Oklab).
private struct OKLab {
    var l: Double, a: Double, b: Double

    init(l: Double, a: Double, b: Double) { (self.l, self.a, self.b) = (l, a, b) }

    init(_ color: UIColor) {
        var r: CGFloat = 0, g: CGFloat = 0, bl: CGFloat = 0, alpha: CGFloat = 0
        color.getRed(&r, green: &g, blue: &bl, alpha: &alpha)
        func linear(_ c: CGFloat) -> Double {
            let c = Double(c)
            return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        let (lr, lg, lb) = (linear(r), linear(g), linear(bl))
        let lc = cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
        let mc = cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
        let sc = cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
        self.init(
            l: 0.2104542553 * lc + 0.7936177850 * mc - 0.0040720468 * sc,
            a: 1.9779984951 * lc - 2.4285922050 * mc + 0.4505937099 * sc,
            b: 0.0259040371 * lc + 0.7827717662 * mc - 0.8086757660 * sc
        )
    }

    /// The same hue at `lightness`, its chroma no higher than `chroma`.
    func hero(lightness: Double, chroma: Double) -> OKLab {
        let current = (a * a + b * b).squareRoot()
        let scale = current > chroma ? chroma / current : 1
        return OKLab(l: lightness, a: a * scale, b: b * scale)
    }

    /// `share` of `other` mixed into this colour.
    func mix(_ other: OKLab, _ share: Double) -> OKLab {
        OKLab(l: l + (other.l - l) * share, a: a + (other.a - a) * share, b: b + (other.b - b) * share)
    }

    var color: Color {
        let lc = pow(l + 0.3963377774 * a + 0.2158037573 * b, 3)
        let mc = pow(l - 0.1055613458 * a - 0.0638541728 * b, 3)
        let sc = pow(l - 0.0894841775 * a - 1.2914855480 * b, 3)
        func clamp(_ v: Double) -> Double { min(max(v, 0), 1) }
        return Color(
            .sRGBLinear,
            red: clamp(4.0767416621 * lc - 3.3077115913 * mc + 0.2309699292 * sc),
            green: clamp(-1.2684380046 * lc + 2.6097574011 * mc - 0.3413193965 * sc),
            blue: clamp(-0.0041960863 * lc - 0.7034186147 * mc + 1.7076147010 * sc)
        )
    }
}

extension View {
    /// A List or Form on the background theme. The system's grouped greys
    /// ignore Settings → theme, so a page of them looked unchanged when a
    /// theme was picked on it.
    func themedList() -> some View {
        scrollContentBackground(.hidden).background(Theme.bg).tapDismissesKeyboard()
    }

    /// The rows inside a themed List or Form; a row's own
    /// `listRowBackground` (a clear one) still wins.
    func themedRows() -> some View {
        listRowBackground(Theme.surface)
    }

    /// A sheet as tall as the short Form it shows, with its bars, instead of
    /// a fixed detent that leaves most of the sheet empty.
    func fittedSheet() -> some View { modifier(FittedSheet()) }

    /// The hero card: course tint, continuous corners and a hairline in the tint.
    func heroCard(tint: Color) -> some View {
        let shape = RoundedRectangle(cornerRadius: Theme.radiusPanel, style: .continuous)
        return padding(Theme.cardPadding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background { CourseTint(tint: tint).clipShape(shape) }
            .overlay { shape.strokeBorder(tint.opacity(Theme.tintFill), lineWidth: 0.5) }
    }

    /// A pushed page's own title, drawn large in its content: reports when
    /// it has mostly scrolled out of sight, so the inline bar can take the
    /// title over then and stay empty while the content shows it.
    func titleScrolledAway(_ away: Binding<Bool>) -> some View {
        onScrollVisibilityChange(threshold: 0.5) { visible in away.wrappedValue = !visible }
    }

    /// Figures that count (minutes left, the ring's percentage) roll instead
    /// of jumping; with Reduce Motion they jump.
    func countingFigure<Value: Equatable>(_ value: Value, down: Bool = true) -> some View {
        modifier(CountingFigure(value: value, down: down))
    }
}

private struct CountingFigure<Value: Equatable>: ViewModifier {
    let value: Value
    let down: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        if reduceMotion {
            content
        } else {
            content
                .contentTransition(.numericText(countsDown: down))
                .animation(.smooth(duration: Theme.motionBase), value: value)
        }
    }
}

/// Motion that serves continuity (slotledger `approach/motion-*`): no
/// overshoot, the token lengths, and with Reduce Motion a cross-fade of the
/// fast length in place of any movement. Pages move at the slow length, as a
/// spring that carries on from the finger (`PageRelease`).
enum Motion {
    static func fast(_ reduce: Bool) -> Animation { reduce ? .easeInOut(duration: Theme.motionFast) : .smooth(duration: Theme.motionFast) }
    static func base(_ reduce: Bool) -> Animation { reduce ? .easeInOut(duration: Theme.motionFast) : .smooth(duration: Theme.motionBase) }
}

// MARK: Skeleton

/// Grey stand-ins shaped like the rows that are coming, shown only while a
/// screen has nothing to draw yet (slotledger `approach/loading-skeleton`).
struct SkeletonRows: View {
    var rows = 3

    var body: some View {
        Card(padding: Theme.cardPadding) {
            VStack(alignment: .leading, spacing: Theme.rowGap) {
                ForEach(0..<rows, id: \.self) { index in
                    HStack(spacing: Theme.rowGap) {
                        RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous).frame(width: 10, height: 10)
                        VStack(alignment: .leading, spacing: Theme.space3) {
                            Capsule().frame(width: index.isMultiple(of: 2) ? 180 : 140, height: 12)
                            Capsule().frame(width: 96, height: 9)
                        }
                    }
                }
            }
        }
        .foregroundStyle(Theme.surface2)
        .accessibilityHidden(true)
    }
}

// MARK: Zoom into a course

private struct CourseZoomKey: EnvironmentKey {
    static let defaultValue: Namespace.ID? = nil
}

extension EnvironmentValues {
    /// The root's namespace for zooming from a block, card or row into its course.
    var courseZoom: Namespace.ID? {
        get { self[CourseZoomKey.self] }
        set { self[CourseZoomKey.self] = newValue }
    }
}

private struct CourseZoomSource: ViewModifier {
    let id: String?
    @Environment(\.courseZoom) private var namespace

    func body(content: Content) -> some View {
        if let id, let namespace {
            content.matchedTransitionSource(id: id, in: namespace)
        } else {
            content
        }
    }
}

private struct CourseZoomDestination: ViewModifier {
    let id: String?
    @Environment(\.courseZoom) private var namespace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        // With Reduce Motion the course page arrives with the system's own
        // push, which the setting already tones down, not a zoom.
        if let id, let namespace, !reduceMotion {
            content.navigationTransition(.zoom(sourceID: id, in: namespace))
        } else {
            content
        }
    }
}

extension View {
    /// Marks where a `CourseRoute` with the same `zoom` id is opened from.
    func courseZoomSource(_ id: String?) -> some View { modifier(CourseZoomSource(id: id)) }
    func courseZoomDestination(_ id: String?) -> some View { modifier(CourseZoomDestination(id: id)) }
}

// MARK: Glass

extension View {
    /// Our own floating controls take Liquid Glass on iOS 26 and the thin
    /// material before it; system chrome is never drawn by us.
    @ViewBuilder
    func floatingGlass<S: Shape>(in shape: S) -> some View {
        if #available(iOS 26.0, *) {
            glassEffect(.regular, in: shape)
        } else {
            background(.thinMaterial, in: shape)
        }
    }
}

private struct FittedSheet: ViewModifier {
    @State private var height: CGFloat?

    func body(content: Content) -> some View {
        content
            // Without the bottom inset: the system adds the safe area below a
            // detent itself, and the inset grows by the keyboard, for which it
            // already lifts the sheet.
            .onScrollGeometryChange(for: CGFloat.self) { geometry in
                geometry.contentSize.height + geometry.contentInsets.top
            } action: { _, fitted in
                height = fitted
            }
            .presentationDetents(height.map { [.height($0)] } ?? [.medium])
    }
}
