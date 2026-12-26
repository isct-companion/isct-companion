import SwiftUI

/// The 授業情報 tab's two halves.
enum CourseInfoSection: Hashable, CaseIterable {
    case pastExams, reviews

    var label: String {
        switch self {
        case .reviews: t("courseInfo.reviews")
        case .pastExams: t("courseInfo.pastExams")
        }
    }
}

/// 授業情報: past exams and course reviews, switched at the top. Each half
/// keeps its own page; the switch picks which one shows.
struct CourseInfoScreen: View {
    @State private var section = CourseInfoSection.pastExams

    var body: some View {
        switch section {
        case .reviews: ReviewsScreen(section: $section)
        case .pastExams: PastExamsScreen(section: $section)
        }
    }
}

/// The tab's title at the content's gutter, as the other tabs draw theirs,
/// with the Past exams / Reviews switch under it and the half's content
/// below.
struct CourseInfoPage<Content: View, Trailing: View>: View {
    @Binding var section: CourseInfoSection
    @ViewBuilder var content: Content
    @ViewBuilder var trailing: Trailing

    var body: some View {
        VStack(spacing: 0) {
            PageHeader(title: t("courseInfo.title")) { trailing }
            Picker(t("courseInfo.title"), selection: $section) {
                ForEach(CourseInfoSection.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, Theme.gutter)
            .padding(.bottom, Theme.space4)
            content
        }
        .background(Theme.bg)
        // Names the back button of the pages it pushes; the bar itself is hidden.
        .navigationTitle(t("courseInfo.title"))
        .toolbar(.hidden, for: .navigationBar)
    }
}

extension CourseInfoPage where Trailing == EmptyView {
    init(section: Binding<CourseInfoSection>, @ViewBuilder content: () -> Content) {
        self.init(section: section, content: content) { EmptyView() }
    }
}
