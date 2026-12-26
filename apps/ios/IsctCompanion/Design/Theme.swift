import SwiftUI
import IsctWidgets
import UIKit

/// Adaptive roles over the generated light/dark tokens (design/tokens). System
/// chrome (tab bar, navigation, sheets, controls) stays the platform's.
enum Theme {
    /// The neutrals follow the background theme (slotledger
    /// `approach/neutral-themes`); accent, status and course colours do not.
    static let bg = neutral(\.bg)
    static let surface = neutral(\.surface)
    static let surface2 = neutral(\.surface2)
    static let ink = neutral(\.ink)
    static let muted = neutral(\.muted)
    static let line = neutral(\.line)
    static let accent = adaptive(IsctTokens.colorAccent, IsctTokensDark.colorAccent)
    static let accentSoft = adaptive(IsctTokens.colorAccentSoft, IsctTokensDark.colorAccentSoft)
    /// Text on the accent fill (a primary button, today's date).
    static let accentInk = adaptive(IsctTokens.colorAccentInk, IsctTokensDark.colorAccentInk)
    /// Text on the solid course colour (an exam tag).
    static let onSolid = IsctTokens.courseOnSolid
    static let danger = adaptive(IsctTokens.colorDanger, IsctTokensDark.colorDanger)
    static let dangerSoft = adaptive(IsctTokens.colorDangerSoft, IsctTokensDark.colorDangerSoft)
    static let warn = adaptive(IsctTokens.colorWarn, IsctTokensDark.colorWarn)
    static let warnSoft = adaptive(IsctTokens.colorWarnSoft, IsctTokensDark.colorWarnSoft)
    static let ok = adaptive(IsctTokens.colorOk, IsctTokensDark.colorOk)
    static let okSoft = adaptive(IsctTokens.colorOkSoft, IsctTokensDark.colorOkSoft)

    /// Fills of opposed answers on one bar, with ink on them.
    static let sideLeft = adaptive(IsctTokens.colorSideLeft, IsctTokensDark.colorSideLeft)
    static let sideMiddle = adaptive(IsctTokens.colorSideMiddle, IsctTokensDark.colorSideMiddle)
    static let sideRight = adaptive(IsctTokens.colorSideRight, IsctTokensDark.colorSideRight)

    static let radiusSurface = IsctTokens.radiusSurface
    static let radiusPanel = IsctTokens.radiusPanel
    static let radiusControl = IsctTokens.radiusControl
    static let radiusChip = IsctTokens.radiusChip
    static let radiusBlock = IsctTokens.radiusBlock
    static let radiusCourseMarker = IsctTokens.radiusCourseMarker
    static let radiusColumn = IsctTokens.radiusColumn

    /// Page side margin, list row padding and gap, card padding.
    static let gutter = IsctTokens.spaceGutter
    static let rowX = IsctTokens.spaceRowX
    static let rowY = IsctTokens.spaceRowY
    static let rowGap = IsctTokens.spaceRowGap
    static let cardPadding = IsctTokens.spaceCard

    static let space1 = IsctTokens.space1
    static let space2 = IsctTokens.space2
    static let space3 = IsctTokens.space3
    static let space4 = IsctTokens.space4
    static let space5 = IsctTokens.space5
    static let space6 = IsctTokens.space6
    static let space7 = IsctTokens.space7
    static let space8 = IsctTokens.space8
    static let space9 = IsctTokens.space9
    static let space10 = IsctTokens.space10

    /// Course colour strength of a block that occupies time, a quiz's
    /// included; an exam's deeper fill; text on a fill.
    static let tintFill = IsctTokens.courseTintFill
    static let tintExam = IsctTokens.courseTintExam
    static let tintInk = IsctTokens.courseTintInk

    /// Motion lengths (design/tokens `motion`); springs of about these
    /// durations never overshoot.
    static let motionFast = IsctTokens.motionDurationFast
    static let motionBase = IsctTokens.motionDurationBase
    static let motionSlow = IsctTokens.motionDurationSlow
    static let motionGuideTap = IsctTokens.motionDurationGuideTap
    /// Page drag thresholds (design/tokens `motion.gesture`): a release this
    /// far along, or this fast (pt/s) the way it was pulled, turns the page.
    static let pageTurnDistance = IsctTokens.motionGestureTurnDistance
    static let pageFlickVelocity = IsctTokens.motionGestureFlickVelocity
    /// How far a page springs past its place before it rests.
    static let pageSettleBounce = IsctTokens.motionGestureSettleBounce

    /// The course colour mixed into `base` as a solid colour, as desktop's
    /// `color-mix`, so rules and bands under a block never show through.
    static func mix(_ course: Color, _ share: Double, into base: Color) -> Color {
        base.mix(with: course, by: share, in: .device)
    }

    /// Text on a course fill: the course colour mixed into ink.
    static func courseInk(_ course: Color) -> Color { mix(course, tintInk, into: ink) }

    /// Background themes in Settings order; `warm` is the default.
    static let themes = ["warm", "cool", "paper", "mist", "moss"]

    private static func neutral(_ pick: @escaping (IsctNeutrals) -> Color) -> Color {
        let sets = IsctThemes.all.mapValues { (light: UIColor(pick($0.light)), dark: UIColor(pick($0.dark))) }
        return Color(UIColor { traits in
            guard let set = sets[traits[IsctThemeTrait.self]] ?? sets["warm"] else { return .clear }
            return traits.userInterfaceStyle == .dark ? set.dark : set.light
        })
    }

    private static func adaptive(_ light: Color, _ dark: Color) -> Color {
        let light = UIColor(light)
        let dark = UIColor(dark)
        return Color(UIColor { $0.userInterfaceStyle == .dark ? dark : light })
    }
}

/// The background theme as a UIKit trait, so the dynamic neutrals above
/// re-resolve the moment Settings changes it; SwiftUI sets it through
/// `.environment(\.isctTheme, …)` at the root.
struct IsctThemeTrait: UITraitDefinition {
    static let defaultValue = "warm"
    static let affectsColorAppearance = true
}

private struct IsctThemeKey: EnvironmentKey {
    static let defaultValue = "warm"
}

extension IsctThemeKey: UITraitBridgedEnvironmentKey {
    static func read(from traitCollection: UITraitCollection) -> String { traitCollection[IsctThemeTrait.self] }
    static func write(to mutableTraits: inout UIMutableTraits, value: String) { mutableTraits[IsctThemeTrait.self] = value }
}

extension EnvironmentValues {
    var isctTheme: String {
        get { self[IsctThemeKey.self] }
        set { self[IsctThemeKey.self] = newValue }
    }
}

extension Color {
    /// Course colours arrive from Core as `#rrggbb`.
    init(hex: String?) {
        let digits = (hex ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else {
            self = Theme.muted
            return
        }
        self.init(
            red: Double((value >> 16) & 0xff) / 255,
            green: Double((value >> 8) & 0xff) / 255,
            blue: Double(value & 0xff) / 255
        )
    }
}

/// White rounded card on the warm background, the phone's one container.
struct Card<Content: View>: View {
    var padding: CGFloat = 0
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusSurface, style: .continuous))
    }
}

/// The three button levels (slotledger `approach/button-hierarchy`): one
/// solid accent button per screen, accent-soft for standing actions, plain
/// accent text for the rest; danger replaces the accent for destructive ones.
/// The style pads its label and keeps the 44pt touch target, so callers set
/// only the font and, for a full-width button, `.frame(maxWidth: .infinity)`.
struct CapsuleButtonStyle: ButtonStyle {
    enum Level { case primary, secondary, danger }
    var level: Level = .primary
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, Theme.space8)
            .padding(.vertical, Theme.space3)
            .frame(minHeight: 44)
            .contentShape(Capsule())
            .foregroundStyle(level == .secondary ? Theme.accent : Theme.accentInk)
            .background(fill, in: Capsule())
            .opacity(configuration.isPressed && reduceMotion ? 0.85 : 1)
            .scaleEffect(configuration.isPressed && !reduceMotion ? 0.97 : 1)
            .animation(.smooth(duration: Theme.motionFast), value: configuration.isPressed)
    }

    private var fill: Color {
        switch level {
        case .primary: Theme.accent
        case .secondary: Theme.accentSoft
        case .danger: Theme.danger
        }
    }
}

/// Text roles (design/tokens `type`), mapped to system styles so Dynamic
/// Type applies.
extension Font {
    /// Hero figures; the desktop's 40.
    static var display: Font {
        .system(size: UIFontMetrics(forTextStyle: .largeTitle).scaledValue(for: 40), weight: .bold)
    }
    static let pageTitle = Font.largeTitle.bold()
    static let section = Font.subheadline.weight(.semibold)
    static let rowTitle = Font.body
    static let note = Font.footnote
    /// Timetable block text and tags.
    static let block = Font.caption2.weight(.semibold)
    /// Time ticks beside the timetable.
    static let tick = Font.caption2
}

/// Small grey caption above a card.
struct SectionLabel: View {
    let text: String
    init(_ text: String) { self.text = text }
    var body: some View {
        Text(text)
            .font(.section)
            .foregroundStyle(Theme.muted)
            .padding(.horizontal, Theme.rowX)
            .padding(.top, Theme.space4)
    }
}

/// "Belongs to this course" in lists.
struct CourseSquare: View {
    let color: String?
    var body: some View {
        RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous)
            .fill(Color(hex: color))
            .frame(width: 10, height: 10)
    }
}

/// The disclosure chevron a row that pushes draws itself (a card row, a
/// swipeable list row), the size and grey of the system's, scaled with
/// Dynamic Type.
struct RowChevron: View {
    var body: some View {
        Image(systemName: "chevron.forward")
            .font(.footnote.weight(.semibold))
            .foregroundStyle(Color(uiColor: .tertiaryLabel))
            .accessibilityHidden(true)
    }
}

/// A row inside a `Card` that pushes `route`. In a List a nested
/// NavigationLink gets its disclosure chevron drawn outside the card, so the
/// row is a button that draws the chevron itself, 20pt from the card's edge as
/// a Settings row has it.
struct CardLink<Route: Hashable, Content: View>: View {
    let route: Route?
    /// Runs as the row opens.
    var opened: (() -> Void)?
    @ViewBuilder var content: Content
    @Environment(\.push) private var push

    var body: some View {
        if let route {
            Button {
                opened?()
                push(route)
            } label: {
                HStack(spacing: Theme.rowGap) {
                    content
                    RowChevron()
                }
                .padding(.leading, Theme.rowX)
                .padding(.trailing, Theme.space9)
                .padding(.vertical, Theme.rowY)
                .contentShape(Rectangle())
            }
            .buttonStyle(PressableStyle())
        } else {
            content
                .padding(.horizontal, Theme.rowX)
                .padding(.vertical, Theme.rowY)
        }
    }
}

/// Thin divider inset past the leading marker, as in grouped lists.
struct RowDivider: View {
    var inset: CGFloat = 40
    var body: some View {
        Rectangle().fill(Theme.line).frame(height: 0.5).padding(.leading, inset)
    }
}
