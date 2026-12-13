import IsctCore
import SwiftUI

/// The text of a Core label `key` that names a moment: Core says how the key
/// takes it (`TimeForm`) and from when it reads as relative
/// (`LabelTime.relativeFrom`); this only compares that with the display clock
/// and counts down (sign-in-copy-final.md, "Time").
enum TimedText {
    static func text(
        _ key: String, _ form: TimeForm, _ time: LabelTime?,
        _ values: [String: Any] = [:], now: Date = AppClock.now
    ) -> String {
        guard let time, let at = Format.date(time.at), form != .none else { return t(key, values) }
        let left = at.timeIntervalSince(now)
        var values = values
        switch form {
        case .seconds:
            values["seconds"] = max(0, Int(left.rounded(.up)))
            return t(key, values)
        case .moment:
            let relative = Format.date(time.relativeFrom).map { now >= $0 } ?? false
            let form = relative ? "in" : "at"
            values[form] = relative ? Self.relative(left) : clock(at, now: now)
            let full = variant(key, form)
            return t(full, values)
        case .none:
            return t(key, values)
        }
    }

    /// The key's `.in` or `.at` form.
    private static func variant(_ key: String, _ form: String) -> String {
        [key, form].joined(separator: ".")
    }

    private static func relative(_ left: TimeInterval) -> String {
        left < 60
            ? t("common.time.inSeconds", ["count": max(0, Int(left.rounded(.up)))])
            : t("common.time.inMinutes", ["count": Int((left / 60).rounded(.up))])
    }

    private static func clock(_ at: Date, now: Date) -> String {
        Calendar.tokyo.isDate(at, inSameDayAs: now)
            ? t("common.time.today", ["clock": Format.time(at)])
            : t("common.time.onDay", ["day": Format.dayTitle(at), "clock": Format.time(at)])
    }
}

/// Redraws `content` every second while it shows a Core time, so its
/// countdown moves; without one it draws once.
struct LabelClock<Content: View>: View {
    let time: LabelTime?
    @ViewBuilder let content: (Date) -> Content

    var body: some View {
        if time != nil {
            TimelineView(.periodic(from: .now, by: 1)) { context in
                content(AppClock.at(context.date))
            }
        } else {
            content(AppClock.now)
        }
    }
}
