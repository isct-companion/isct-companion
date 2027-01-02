import IsctCore
import SwiftUI

/// 学習プロフィール: department, admission year and degree programme, the
/// desktop's Study settings. The department is `settings.departmentId`; the
/// year and programme go through Core's `setStudyProfile`, as on desktop. Each
/// choice saves at once; a programme picked before the year waits for it.
struct StudyProfileScreen: View {
    @Environment(AppModel.self) private var model
    @State private var departments = CoreRead<[DepartmentView]>()
    @State private var currentYear = CoreRead<Int32>()
    @State private var reading = CoreRead<AppModel.StudyProfile>()
    /// A choice stays until it is stored: what is read meanwhile does not take
    /// its place. A programme picked before the year waits for it.
    @State private var choice: Choice?
    @State private var saving = false
    @State private var error: String?

    private struct Choice {
        let year: Int32?
        let stage: StudyStage
    }

    private var stored: AppModel.StudyProfile? { reading.value }
    private var editable: Bool { stored != nil && reading.failure == nil && !saving }
    private var year: Int32? { choice.map(\.year) ?? stored?.admissionYear }
    private var stage: StudyStage { choice?.stage ?? stored?.enrollments.last?.stage ?? .unknown }

    private static var stages: [(StudyStage, String)] {
        [
            (.unknown, t("settings.studyProfile.notSet")), (.undergraduate, t("settings.studyProfile.undergraduate")), (.master, t("settings.studyProfile.master")),
            (.professional, t("settings.studyProfile.professionalDegree")), (.doctoral, t("settings.studyProfile.doctoral")),
        ]
    }

    var body: some View {
        Form {
            Group {
                ReadFailure(reading)
                ReadFailure(departments)
                ReadFailure(currentYear)
                Section {
                    Picker(t("settings.main.department"), selection: departmentBinding) {
                        Text(t("settings.studyProfile.notSet")).tag("")
                        ForEach(departments.value ?? [], id: \.id) { department in
                            Text(department.name).tag(department.id)
                        }
                    }
                    .disabled(departments.value == nil || departments.failure != nil)
                    Picker(t("settings.main.admissionYear"), selection: Binding(get: { year }, set: { choose(year: $0, stage: stage) })) {
                        Text(t("settings.studyProfile.notSet")).tag(Int32?.none)
                        ForEach(years, id: \.self) { Text(t("settings.main.enteredYear", ["year": String($0)])).tag(Int32?.some($0)) }
                    }
                    .disabled(!editable)
                    Picker(t("settings.main.degreeStage"), selection: Binding(get: { stage }, set: { choose(year: year, stage: $0) })) {
                        ForEach(Self.stages, id: \.0) { Text($0.1).tag($0.0) }
                    }
                    .disabled(!editable)
                } footer: {
                    if let error {
                        Text(error).foregroundStyle(Theme.danger)
                    } else {
                        Text(t("settings.main.usedForCourseSuggestionsAnd"))
                    }
                }
                // What counts as an exam is about one's studies, not about
                // reminders: it decides Today's upcoming exams too (as on
                // desktop and Android, under the study settings).
                Section {
                    Toggle(isOn: Binding(
                        get: { model.preferences?.notifications.quizzes == true },
                        set: { on in model.setPreference(.quizzes(on: on)) })
                    ) {
                        Text(t("settings.main.countQuizzesAsExams"))
                        Text(t("settings.main.quizzesAppearInUpcomingExams"))
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("settings.main.studyProfile"))
        .navigationBarTitleDisplayMode(.inline)
        .reading(departments) { try await $0.departments() }
        .reading(currentYear) { try await $0.academicYear(of: AppClock.now) }
        .reading(reading) { try await $0.studyProfile() }
    }

    /// Core stores only ids of its department table, so the stored id is a
    /// picker value as it is.
    private var departmentId: String {
        model.preferences?.departmentId ?? ""
    }

    private var departmentBinding: Binding<String> {
        Binding(
            get: { departmentId },
            set: { id in
                model.setPreference(.departmentId(id: id.isEmpty ? nil : id))
            })
    }

    /// The desktop's choices: the ten years up to next year, plus a stored one.
    private var years: [Int32] {
        let now = currentYear.value ?? Int32(Calendar.tokyo.component(.year, from: AppClock.now))
        var list = (0..<10).map { now + 1 - Int32($0) }
        if let year, !list.contains(year) { list.append(year) }
        return list.sorted(by: >)
    }

    /// Builds the profile the desktop's save would: the programme replaces the
    /// latest enrollment's stage, and enrollments without a term start in the
    /// admission year's 1Q.
    private func choose(year: Int32?, stage: StudyStage) {
        guard editable, let stored else { return }
        choice = Choice(year: year, stage: stage)
        error = nil
        var enrollments = stored.enrollments
        if enrollments.isEmpty {
            if stage != .unknown {
                enrollments.append(StudyEnrollment(stage: stage, entryKind: .unknown, entryGrade: nil, admittedTerm: ""))
            }
        } else {
            enrollments[enrollments.count - 1].stage = stage
        }
        if enrollments.contains(where: { $0.admittedTerm.isEmpty }) {
            guard let year else {
                error = t("settings.studyProfile.chooseAnAdmissionYear")
                return
            }
            for index in enrollments.indices where enrollments[index].admittedTerm.isEmpty {
                enrollments[index].admittedTerm = "\(year)-1Q"
            }
        }
        enrollments.sort { $0.admittedTerm < $1.admittedTerm }
        let profile = AppModel.StudyProfile(admissionYear: year, enrollments: enrollments)
        saving = true
        Task {
            defer { saving = false }
            do {
                try await model.setStudyProfile(profile)
            } catch {
                self.error = AppModel.describe(error)
            }
            choice = nil
        }
    }
}
