import IsctCore
import SwiftUI

extension EnvironmentValues {
    /// Writes the shown quarter as an .ics and offers it in the share sheet;
    /// the root view owns the sheet the header's export menu opens.
    @Entry var exportCalendar = CalendarExportAction()
}

struct CalendarExportAction {
    var action: (_ term: String, CalendarExportPick) -> Void = { _, _ in }

    func callAsFunction(_ term: String, _ pick: CalendarExportPick) { action(term, pick) }
}

/// What 時間割's header export offers: the shown quarter as an .ics.
enum CalendarExportPick: Hashable {
    case courses, coursesAndEvents

    var scope: CalendarExportScope { self == .courses ? .courses : .coursesAndEvents }

    /// "ICSを書き出す · 2026 3Q", over the choices.
    static func title(_ term: String) -> String {
        t("common.exportICS") + " · " + term.replacingOccurrences(of: "-", with: " ")
    }
}

/// A quarter's calendar, written by Core as the desktop's ICSを書き出す, in a
/// temporary file for the share sheet (Files, AirDrop, Mail; opened from
/// Files it adds to Calendar).
struct QuarterCalendarFile: Identifiable {
    let url: URL
    var id: URL { url }

    static func write(model: AppModel, term: String, pick: CalendarExportPick) async throws -> Self {
        let text = try await model.quarterIcs(term: term, scope: pick.scope)
        let suffix = pick == .coursesAndEvents ? "-with-events" : ""
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("IsctCompanion-\(term)\(suffix).ics")
        try Data(text.utf8).write(to: url, options: .atomic)
        return Self(url: url)
    }
}
