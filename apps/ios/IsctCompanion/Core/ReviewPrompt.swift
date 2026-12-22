import Foundation
import Observation

/// When to ask for an App Store rating: back on 今日 after a print or a
/// hand-in upload went through, in a calm stretch of the quarter. Only this
/// shell has the store's prompt, so the rule and its record stay here, on
/// this device, and not in Core. The system may still show nothing (its own
/// limit, the person's setting, TestFlight) and does not say so: a request
/// counts as made either way.
@MainActor
@Observable
final class ReviewPrompt {
    static let shared = ReviewPrompt()
    /// The store's page for writing a review.
    static let page = URL(string: "https://apps.apple.com/app/id6821631471?action=write-review")

    /// Month and day in Tokyo, both ends included: outside the holidays, the
    /// exam weeks and each quarter's first two weeks. Fixed on purpose; the
    /// school's dates move by a few days a year.
    private static let calmPeriods: [ClosedRange<String>] = [
        "04-21"..."05-25", "06-24"..."07-25", "10-15"..."11-20", "12-17"..."12-24", "01-08"..."01-25",
    ]
    private static let day: TimeInterval = 24 * 60 * 60
    private static let firstOpenedKey = "review.firstOpened"
    private static let lastDayKey = "review.lastDay"
    private static let daysKey = "review.days"
    private static let askedKey = "review.asked"

    /// Something the person set out to do went through since the app came
    /// to the front.
    private(set) var accomplished = false
    private let defaults = UserDefaults.standard

    private init() {}

    /// Counts the days the app was opened on, from the first version that asks.
    func opened() {
        let now = AppClock.now
        let today = AppModel.civil(now)
        if defaults.object(forKey: Self.firstOpenedKey) == nil { defaults.set(now, forKey: Self.firstOpenedKey) }
        guard defaults.string(forKey: Self.lastDayKey) != today else { return }
        defaults.set(today, forKey: Self.lastDayKey)
        defaults.set(defaults.integer(forKey: Self.daysKey) + 1, forKey: Self.daysKey)
    }

    func accomplish() { accomplished = true }

    /// Leaving the app ends the moment: the next opening does not start with
    /// a request.
    func left() { accomplished = false }

    /// Uses up the moment. Whether to ask now, recorded as asked if so.
    func take() -> Bool {
        guard accomplished else { return false }
        accomplished = false
        let now = AppClock.now
        guard let first = defaults.object(forKey: Self.firstOpenedKey) as? Date,
              now.timeIntervalSince(first) >= 14 * Self.day,
              defaults.integer(forKey: Self.daysKey) >= 7
        else { return false }
        let asked = (defaults.array(forKey: Self.askedKey) as? [Date] ?? [])
            .filter { now.timeIntervalSince($0) < 365 * Self.day }
        guard asked.count < 2, asked.allSatisfy({ now.timeIntervalSince($0) >= 60 * Self.day }) else { return false }
        let monthDay = String(AppModel.civil(now).suffix(5))
        guard Self.calmPeriods.contains(where: { $0.contains(monthDay) }) else { return false }
        defaults.set(asked + [now], forKey: Self.askedKey)
        return true
    }
}
