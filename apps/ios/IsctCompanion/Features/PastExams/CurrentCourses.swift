import IsctCore
import SwiftUI

/// This quarter's enrolled courses, read from the device; each pushes its
/// subject, which Core resolves only when opened. The screen reads `courses`; a
/// `Section` inside a `List` would run a `.task` for each of its rows.
struct CurrentCoursesSection: View {
    let courses: CoreRead<ExamCourseList>

    var body: some View {
        Section(t("examShare.currentCourses")) {
            ReadFailure(courses)
            if let list = courses.value {
                if list.courses.isEmpty {
                    Text(t("examShare.noCurrentCourses")).foregroundStyle(Theme.muted)
                }
                ForEach(list.courses, id: \.courseId) { course in
                    if course.subjectCodes.isEmpty {
                        ExamListRow(title: course.title, meta: [t("examShare.noSubjectCode")])
                            .opacity(0.6)
                    } else {
                        NavigationLink(value: ExamSubjectRoute(source: .course(id: course.courseId), title: course.title)) {
                            ExamListRow(title: course.title, meta: [
                                course.subjectCodes.joined(separator: " / "), course.instructor,
                            ])
                        }
                    }
                }
            } else if courses.loading {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
    }
}
