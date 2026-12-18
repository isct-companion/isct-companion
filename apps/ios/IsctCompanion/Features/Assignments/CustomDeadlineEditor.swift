import IsctCore
import SwiftUI

/// What a deadline the person added holds, to edit it.
struct CustomDeadlineValue {
    let assignmentId: String
    let title: String
    let dueAt: String?
    let course: DeadlineCourseChoice?
    let url: String?
}

/// The course a deadline names: one of the person's (`courseId`) or of the
/// school catalog (`code`), with the title it shows under.
struct DeadlineCourseChoice: Hashable {
    let courseId: String?
    let code: String?
    let title: String

    init(courseId: String?, code: String?, title: String) {
        self.courseId = courseId
        self.code = code
        self.title = title
    }

    /// One of the person's courses, else a catalog course, else none.
    init?(courseId: String?, title: String?, code: String?) {
        if let courseId {
            self.init(courseId: courseId, code: nil, title: title ?? "")
        } else if let code {
            self.init(courseId: nil, code: code, title: title ?? code)
        } else {
            return nil
        }
    }

    /// The picker's tag: the course id, or the catalog code marked as such.
    var key: String { courseId ?? "catalog:\(code ?? "")" }
}

extension DeadlineItem {
    var customValue: CustomDeadlineValue {
        CustomDeadlineValue(
            assignmentId: assignmentId, title: title, dueAt: dueAt,
            course: DeadlineCourseChoice(courseId: courseId, title: courseTitle, code: courseCode), url: sourceUrl
        )
    }
}

extension AssignmentDetail {
    var customValue: CustomDeadlineValue {
        CustomDeadlineValue(
            assignmentId: assignmentId, title: title, dueAt: dueAt,
            course: DeadlineCourseChoice(
                courseId: courseId.isEmpty ? nil : courseId, title: courseTitle, code: courseCode
            ),
            url: sourceUrl
        )
    }
}

/// Asks before deleting a deadline the person added; `deleted` runs once it
/// is gone.
struct CustomDeadlineDeletion: ViewModifier {
    @Binding var isPresented: Bool
    let title: String
    let assignmentId: String
    var deleted: () -> Void = {}
    @Environment(AppModel.self) private var model

    func body(content: Content) -> some View {
        content.confirmationDialog(
            t("courses.deleteTitle", ["title": title]), isPresented: $isPresented, titleVisibility: .visible
        ) {
            Button(t("common.delete"), role: .destructive) {
                Task { if await model.deleteCustomDeadline(assignmentId) { deleted() } }
            }
        } message: {
            Text(t("assignments.deleteDeadlineDetail"))
        }
    }
}

/// Adds (`existing` nil) or edits a deadline the person sets: due date and
/// time in Japan time (required), a name, an optional course and an optional
/// link. The course list is this quarter's (`AssignmentBoard.courseChoices`)
/// and the deadline's own; 其他… searches the person's other courses and the
/// school catalog. Core validates it; on a refusal the sheet stays open and
/// the reason shows as the app's problem notice.
struct CustomDeadlineEditor: View {
    let existing: CustomDeadlineValue?
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var due: Date
    @State private var title: String
    @State private var course: DeadlineCourseChoice?
    @State private var searching = false
    @State private var url: String
    @State private var busy = false

    /// `course` is the course a new one starts with: the course page's it is
    /// added on.
    init(existing: CustomDeadlineValue?, course: DeadlineCourseChoice? = nil) {
        self.existing = existing
        _due = State(initialValue: Format.date(existing?.dueAt) ?? Self.tonight())
        _title = State(initialValue: existing?.title ?? "")
        _course = State(initialValue: existing?.course ?? course)
        _url = State(initialValue: existing?.url ?? "")
    }

    /// 23:59 today in Japan, the default deadline.
    private static func tonight() -> Date {
        let now = AppClock.now
        return Calendar.tokyo.date(bySettingHour: 23, minute: 59, second: 0, of: now) ?? now
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    DatePicker(t("assignments.dueDate"), selection: $due, displayedComponents: [.date, .hourAndMinute])
                        .environment(\.timeZone, .tokyo)
                    TextField(t("assignments.deadlineName"), text: $title)
                    Picker(t("assignments.course"), selection: choice) {
                        Text(t("assignments.noCourse")).tag(Self.none)
                        ForEach(courses, id: \.key) { course in
                            Text(course.title).tag(course.key)
                        }
                        Text(t("assignments.otherCourse")).tag(Self.other)
                    }
                    TextField(t("assignments.deadlineLink"), text: $url, prompt: Text(verbatim: "https://"))
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                } footer: {
                    Text(t("assignments.deadlineCourseHint"))
                }
                if searching {
                    OtherCourseSearch { picked in
                        course = picked
                        searching = false
                    }
                }
            }
            .themedList()
            .navigationTitle(t(heading))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("common.cancel")) { dismiss() }.disabled(busy)
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("common.save")) { save() }
                        .disabled(busy || title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .interactiveDismissDisabled(busy)
        }
    }

    /// With a course it is that course's assignment.
    private var heading: String {
        if course == nil { return existing == nil ? "assignments.newDeadline" : "assignments.editDeadline" }
        return existing == nil ? "assignments.newAssignment" : "assignments.editAssignment"
    }

    private static let none = "none"
    private static let other = "other"

    /// This quarter's courses, and the chosen one first when it is not among
    /// them: the deadline's own, or one found through 其他….
    private var courses: [DeadlineCourseChoice] {
        let choices = (model.board?.courseChoices ?? []).map {
            DeadlineCourseChoice(courseId: $0.courseId, code: nil, title: $0.title)
        }
        guard let course, !choices.contains(where: { $0.key == course.key }) else { return choices }
        // Core names the course of an existing one, of any quarter.
        return [course] + choices
    }

    private var choice: Binding<String> {
        Binding(
            get: { searching ? Self.other : course?.key ?? Self.none },
            set: { key in
                searching = key == Self.other
                guard !searching else { return }
                course = courses.first { $0.key == key }
            }
        )
    }

    private func save() {
        busy = true
        let stamp = ISO8601DateFormatter()
        stamp.timeZone = .tokyo
        let link = url.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            let saved = await model.saveCustomDeadline(
                title: title.trimmingCharacters(in: .whitespacesAndNewlines),
                dueAt: stamp.string(from: due),
                courseId: course?.courseId,
                courseCode: course?.courseId == nil ? course?.code : nil,
                courseTitle: course?.courseId == nil ? course?.title : nil,
                url: link.isEmpty ? nil : link,
                existingId: existing?.assignmentId
            )
            busy = false
            if saved { dismiss() }
        }
    }
}

/// 其他…: the person's courses of any quarter, then the school catalog's for
/// a class they sit in on, as Core finds them for the typed words.
private struct OtherCourseSearch: View {
    let pick: (DeadlineCourseChoice) -> Void
    @Environment(AppModel.self) private var model
    @State private var input = ""
    @State private var found: DeadlineCourseSearch?
    @FocusState private var focused: Bool

    var body: some View {
        Section {
            TextField(t("assignments.searchCourses"), text: $input)
                .focused($focused)
                .autocorrectionDisabled()
                .onAppear { focused = true }
            if !input.trimmingCharacters(in: .whitespaces).isEmpty,
               found?.own.isEmpty != false, found?.catalog.isEmpty != false {
                Text(t("courses.notFound")).foregroundStyle(Theme.muted)
            }
        }
        .task(id: input) { found = await model.deadlineCourses(input) }
        options(t("assignments.myCourses"), found?.own ?? [])
        options(t("assignments.schoolCatalog"), found?.catalog ?? [])
    }

    @ViewBuilder
    private func options(_ heading: String, _ options: [DeadlineCourseOption]) -> some View {
        if !options.isEmpty {
            Section(heading) {
                // A course retaken in another year repeats its code.
                ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                    Button {
                        pick(DeadlineCourseChoice(
                            courseId: option.courseId, code: option.courseId == nil ? option.code : nil,
                            title: option.title
                        ))
                    } label: {
                        VStack(alignment: .leading, spacing: Theme.space1) {
                            Text(option.title).foregroundStyle(Theme.ink)
                            Text([option.code, option.term].filter { !$0.isEmpty }.joined(separator: " · "))
                                .font(.subheadline)
                                .foregroundStyle(Theme.muted)
                        }
                    }
                }
            }
        }
    }
}
