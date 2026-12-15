import IsctCore
import SwiftUI

/// The current code in the settings form, always in view: the digits and the
/// button both copy it, and the ring counts down to the next one.
struct SchoolOtpCodeRow: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @State private var current: SchoolOtpCode?
    @State private var seconds = 0
    @State private var copied = false
    @State private var unavailable = false

    var body: some View {
        Group {
            if unavailable {
                Text(t("settings.otp.codeUnavailable")).foregroundStyle(Theme.muted)
            } else {
                HStack(spacing: Theme.space6) {
                    // Dots while a code loads and in the app switcher's picture.
                    let visible = scenePhase == .active && seconds > 0 ? current : nil
                    Button { if let visible { copy(visible) } } label: { OtpDigits(otp: visible?.otp ?? "······") }
                        .buttonStyle(.plain)
                        .accessibilityLabel(visible.map { "\(t("settings.otp.currentCode")) \($0.otp), \(t("settings.otp.copyCode"))" } ?? t("common.loading"))
                    if let visible {
                        OtpCountdown(
                            expiresAt: Date(timeIntervalSince1970: TimeInterval(visible.expiresAt)),
                            period: TimeInterval(visible.period),
                            seconds: seconds)
                    }
                    Spacer(minLength: 0)
                    SecretCopyButton(copied: copied) { if let visible { copy(visible) } }
                        .disabled(visible == nil)
                }
            }
        }
        .task(id: scenePhase) { await update() }
    }

    private func update() async {
        current = nil
        unavailable = false
        copied = false
        guard scenePhase == .active else { return }
        do {
            while !Task.isCancelled {
                if current.map({ remaining($0) <= 0 }) ?? true {
                    current = nil
                    copied = false
                    let next = try await model.schoolOtpCode()
                    try Task.checkCancellation()
                    guard let next else {
                        unavailable = true
                        return
                    }
                    current = next
                }
                seconds = current.map { Int(ceil(remaining($0))) } ?? 0
                let fraction = Date().timeIntervalSince1970.truncatingRemainder(dividingBy: 1)
                try await Task.sleep(for: .seconds(1 - fraction))
            }
        } catch {
            if !Task.isCancelled { unavailable = true }
        }
    }

    private func remaining(_ code: SchoolOtpCode) -> TimeInterval {
        TimeInterval(code.expiresAt) - Date().timeIntervalSince1970
    }

    private func copy(_ code: SchoolOtpCode) {
        let expiry = Date(timeIntervalSince1970: TimeInterval(code.expiresAt))
        guard expiry > .now else { return }
        copySecret(code.otp, expiresAt: expiry)
        copied = true
    }
}

/// Grouped as authenticators show it: 123 456.
private struct OtpDigits: View {
    let otp: String

    var body: some View {
        let half = otp.index(otp.startIndex, offsetBy: otp.count / 2)
        HStack(spacing: Theme.space5) {
            Text(otp[..<half])
            Text(otp[half...])
        }
        .font(.system(.title2, design: .rounded, weight: .semibold).monospacedDigit())
        .foregroundStyle(Theme.ink)
        .lineLimit(1)
        .minimumScaleFactor(0.6)
        .privacySensitive()
    }
}

/// What is left of the time step: a ring that empties smoothly, the seconds
/// inside it, both in the danger colour for the last five seconds.
private struct OtpCountdown: View {
    let expiresAt: Date
    let period: TimeInterval
    let seconds: Int

    var body: some View {
        let tint = seconds <= 5 ? Theme.danger : Theme.accent
        TimelineView(.animation(minimumInterval: 1.0 / 30)) { context in
            let left = max(0, min(1, expiresAt.timeIntervalSince(context.date) / period))
            ZStack {
                Circle().stroke(Theme.line, lineWidth: 3)
                Circle()
                    .trim(from: 0, to: left)
                    .stroke(tint, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                Text("\(seconds)")
                    .font(.caption2.weight(.semibold).monospacedDigit())
                    .foregroundStyle(seconds <= 5 ? Theme.danger : Theme.muted)
            }
        }
        .frame(width: 28, height: 28)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(t("settings.otp.expiresIn", ["seconds": seconds]))
    }
}
