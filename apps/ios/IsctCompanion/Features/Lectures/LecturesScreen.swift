import IsctCore
import SwiftUI

/// 授業 (iPad): a quarter's courses or its assignments, as desktop's
/// LectureDesk switches them, with the academic year and quarter picked above
/// the list. Courses are `LectureList.courses`, assignments the
/// quarter's `AssignmentBoard.record`. Stacked, a row pushes its page; on the
/// workstation it selects the page shown beside the list.
struct LecturesScreen: View {
    /// The workstation's list, whose rows select rather than push.
    var selects = false
    @Environment(AppModel.self) private var model
    @Environment(Navigator.self) private var navigator
    @State private var lectureRead = CoreRead<LectureList>()
    @State private var boardRead = CoreRead<AssignmentBoard>()

    private var lectures: LectureList? { lectureRead.value }
    private var board: AssignmentBoard? { boardRead.value }

    var body: some View {
        @Bindable var navigator = navigator
        VStack(spacing: 0) {
        PageHeader(t("common.courses"))
        List(selection: selection) {
            // The picker section's own clear background still wins.
            Group {
                Section {
                    TermPicker(term: term, terms: lectures?.allTerms ?? []) { navigator.lectureTerm = $0 }
                    Picker(t("lectures.show"), selection: $navigator.lectureMode) {
                        Text(t("common.courses")).tag(LectureMode.courses)
                        Text(t("common.assignments")).tag(LectureMode.assignments)
                    }
                    .pickerStyle(.segmented)
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: Theme.space2, leading: 0, bottom: Theme.space2, trailing: 0))
                .listRowSeparator(.hidden)
                Section {
                    switch navigator.lectureMode {
                    case .courses: ReadFailure(lectureRead)
                    case .assignments: ReadFailure(boardRead)
                    }
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
                switch navigator.lectureMode {
                case .courses:
                    Section {
                        ForEach(lectures?.courses ?? [], id: \.id) { course in
                            let id = course.id
                            if selects {
                                // A themed row background hides the system's
                                // selection, so the chosen row draws its own,
                                // as the workstation sidebar does.
                                row(course).tag(id)
                                    .listRowBackground(navigator.lecture == id ? Theme.accentSoft : Theme.surface)
                            } else {
                                NavigationLink(value: CourseRoute(id: id, zoom: "lecture-\(id)")) { row(course) }
                                    .courseZoomSource("lecture-\(id)")
                            }
                        }
                    }
                case .assignments:
                    if let record = board?.record {
                        RecordSections(record: record, selectable: selects, selected: navigator.lectureAssignment)
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .pageListMargins()
        .overlay {
            if isEmpty {
                ContentUnavailableView(
                    navigator.lectureMode == .courses ? t("lectures.noCoursesThisTermYet") : t("lectures.noAssignments"),
                    systemImage: navigator.lectureMode == .courses ? "books.vertical" : "checklist")
            } else if loading {
                ProgressView()
            }
        }
        }
        .background(Theme.bg)
        .toolbar(.hidden, for: .navigationBar)
        .reading(lectureRead, of: term, enabled: term != nil) { try await $0.lectureList(term ?? "") }
        .reading(boardRead, of: term, enabled: term != nil) { try await $0.board(term: term ?? "") }
        .onChange(of: term) {
            navigator.lecture = nil
            navigator.lectureAssignment = nil
        }
    }

    /// The quarter shown: the one picked, or this quarter.
    private var term: String? { navigator.lectureTerm ?? model.today?.term }

    /// On the workstation, the course or the assignment open beside the list.
    private var selection: Binding<String?>? {
        guard selects else { return nil }
        @Bindable var navigator = navigator
        return navigator.lectureMode == .courses ? $navigator.lecture : $navigator.lectureAssignment
    }

    /// The quarter is known but Core has not answered for it yet.
    private var loading: Bool {
        guard term != nil else { return false }
        return switch navigator.lectureMode {
        case .courses: lectureRead.loading
        case .assignments: boardRead.loading
        }
    }

    private var isEmpty: Bool {
        switch navigator.lectureMode {
        case .courses: lectures?.courses.isEmpty == true
        case .assignments: board.map { Self.isEmpty($0.record) } == true
        }
    }

    private static func isEmpty(_ record: DeadlineGroups) -> Bool {
        record.openRows.isEmpty && record.pastEarlier.isEmpty && record.hidden.isEmpty
    }

    private func row(_ course: LectureCourse) -> some View {
        let meeting = lectures?.nextByCourse[course.id]
        let timing = meeting.map {
            $0.inClass ? t("common.now") : "\(Format.dayTitle($0.date)) \($0.startTime)"
        }
        let detail = [course.code, timing, meeting?.room].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
        return HStack(spacing: Theme.rowGap) {
            RoundedRectangle(cornerRadius: Theme.radiusCourseMarker, style: .continuous)
                .fill(Color(hex: course.color))
                .frame(width: 6, height: 32)
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(course.title).font(.body.weight(.medium)).foregroundStyle(Theme.ink).lineLimit(2)
                if !detail.isEmpty {
                    Text(detail).font(.footnote.monospaced()).foregroundStyle(Theme.muted)
                }
            }
        }
        .padding(.vertical, Theme.space1)
    }
}

/// The academic year as a menu of the years Core has quarters for, and its
/// four quarters as a segmented control beside it.
private struct TermPicker: View {
    let term: String?
    /// Core's `allTerms`: every quarter with courses, exams or grades.
    let terms: [String]
    let pick: (String) -> Void

    var body: some View {
        let shown = term.flatMap(Self.parts)
        HStack(spacing: Theme.space5) {
            Menu {
                ForEach(years, id: \.self) { year in
                    Button(t("timetable.academicYear", ["year": String(year)])) {
                        pick("\(year)-\(shown?.quarter ?? 1)Q")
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
