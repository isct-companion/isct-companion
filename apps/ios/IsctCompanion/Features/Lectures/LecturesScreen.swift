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
    @State private var lectures: LectureList?
    @State private var board: AssignmentBoard?

    var body: some View {
        VStack(spacing: 0) {
        PageHeader(t("common.courses"))
        List(selection: selection) {
            // The picker section's own clear background still wins.
            Group {
                Section {
                    TermPicker(term: term, terms: lectures?.allTerms ?? []) { navigator.showLectures(of: $0) }
                    Picker(t("lectures.show"), selection: Binding(
                        get: { navigator.lectureMode }, set: { navigator.showLectures($0) }
                    )) {
                        Text(t("common.courses")).tag(LectureMode.courses)
                        Text(t("common.assignments")).tag(LectureMode.assignments)
                    }
                    .pickerStyle(.segmented)
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets(top: Theme.space2, leading: 0, bottom: Theme.space2, trailing: 0))
                .listRowSeparator(.hidden)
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
                                    .listRowBackground(selected == id ? Theme.accentSoft : Theme.surface)
                            } else {
                                NavigationLink(value: CourseRoute(id: id, zoom: "lecture-\(id)")) { row(course) }
                                    .courseZoomSource("lecture-\(id)")
                            }
                        }
                    }
                case .assignments:
                    if let record = board?.record {
                        RecordSections(record: record, selectable: selects, selected: selected)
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
        .task(id: "\(term ?? "")-\(model.contentRevision)") {
            guard let term else { return }
            async let courses = model.lectureList(term)
            async let assignments = model.board(term: term)
            (lectures, board) = await (courses, assignments)
        }
    }

    /// The quarter shown: the one picked, or this quarter.
    private var term: String? { navigator.lectureTerm ?? model.today?.term }

    /// On the workstation, the course or the assignment open beside the list.
    private var selected: String? {
        switch navigator.first(in: .lectures) {
        case let route as CourseRoute: route.id
        case let route as AssignmentRoute: route.id
        default: nil
        }
    }

    private var selection: Binding<String?>? {
        guard selects else { return nil }
        return Binding(get: { selected }, set: { id in
            // The list clears it when the row leaves; the page stays.
            guard let id, id != selected else { return }
            switch navigator.lectureMode {
            case .courses: navigator.show(CourseRoute(id: id), in: .lectures)
            case .assignments: navigator.show(AssignmentRoute(id: id), in: .lectures)
            }
        })
    }

    /// The quarter is known but Core has not answered for it yet.
    private var loading: Bool {
        guard term != nil else { return false }
        return switch navigator.lectureMode {
        case .courses: lectures == nil
        case .assignments: board == nil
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
