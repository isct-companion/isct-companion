import SwiftUI

/// The academic year as a menu of the years `terms` has quarters for, and its
/// four quarters as a segmented control beside it.
struct TermPicker: View {
    let term: String?
    /// The quarters with something to show.
    let terms: [String]
    let pick: (String) -> Void

    var body: some View {
        let shown = term.flatMap(Self.parts)
        HStack(spacing: Theme.space5) {
            Menu {
                ForEach(years, id: \.self) { year in
                    Button(t("timetable.academicYear", ["year": String(year)])) {
                        pick(quarter(of: year, like: shown?.quarter ?? 1))
                    }
                }
            } label: {
                HStack(spacing: Theme.space2) {
                    Text(shown.map { t("timetable.academicYear", ["year": String($0.year)]) } ?? "")
                    Image(systemName: "chevron.up.chevron.down").font(.caption2.weight(.semibold))
                }
                .font(.subheadline.weight(.semibold))
                .fixedSize()
            }
            Picker(t("common.quarter"), selection: Binding(
                get: { shown?.quarter ?? 1 },
                set: { quarter in shown.map { pick("\($0.year)-\(quarter)Q") } }
            )) {
                ForEach(1...4, id: \.self) { Text(verbatim: "\($0)Q").tag($0) }
            }
            .pickerStyle(.segmented)
        }
    }

    /// The years of Core's quarters, and the shown one even before it has any.
    private var years: [Int] {
        var years = Set(terms.compactMap { Self.parts($0)?.year })
        if let year = term.flatMap(Self.parts)?.year { years.insert(year) }
        return years.sorted(by: >)
    }

    /// The same quarter of another year, or its last one with something to show.
    private func quarter(of year: Int, like quarter: Int) -> String {
        let same = "\(year)-\(quarter)Q"
        let inYear = terms.filter { Self.parts($0)?.year == year }
        return inYear.contains(same) ? same : inYear.max() ?? same
    }

    /// `2026-3Q` as (2026, 3).
    private static func parts(_ term: String) -> (year: Int, quarter: Int)? {
        let pieces = term.split(separator: "-")
        guard pieces.count == 2, let year = Int(pieces[0]), let quarter = Int(pieces[1].dropLast()) else { return nil }
        return (year, quarter)
    }
}

/// 授業 on the workstation: the list and the chosen course's or assignment's
/// page, the desktop LectureDesk's two panes.
struct LecturesSplit: View {
    @Environment(Navigator.self) private var navigator

    var body: some View {
        HStack(spacing: 0) {
            NavigationStack {
                LecturesScreen(selects: true)
            }
            .frame(width: 360)
            Divider()
            NavigationStack(path: Binding(
                get: { navigator.paths[.lectures] ?? NavigationPath() },
                set: { navigator.paths[.lectures] = $0 }
            )) {
                Group {
                    switch navigator.lectureMode {
                    case .courses:
                        if let id = navigator.lecture {
                            CourseDetailScreen(courseId: id).id(id)
                        } else {
                            ContentUnavailableView(t("common.chooseACourse"), systemImage: "books.vertical")
                        }
                    case .assignments:
                        if let id = navigator.lectureAssignment {
                            AssignmentScreen(assignmentId: id).id(id)
                        } else {
                            ContentUnavailableView(t("lectures.chooseAnAssignment"), systemImage: "checklist")
                        }
                    }
                }
                .appDestinations()
            }
        }
        .onChange(of: navigator.lecture) { navigator.paths[.lectures] = NavigationPath() }
        .onChange(of: navigator.lectureAssignment) { navigator.paths[.lectures] = NavigationPath() }
        .onChange(of: navigator.lectureMode) { navigator.paths[.lectures] = NavigationPath() }
    }
}
