import IsctCore
import SwiftUI

/// One subject's reviews as Core lays them out: a block for each teacher or
/// group in its order, then the comments.
struct ReviewSubjectScreen: View {
    let route: ReviewSubjectRoute
    @Environment(AppModel.self) private var model
    @State private var page = ReviewPage()
    @State private var subject: SubjectReviews?
    @State private var failed = false
    @State private var texts: ReviewTexts?
    @State private var hidden: Set<String> = []
    @State private var reporting: ReviewText?

    var body: some View {
        List {
            Group {
                if let subject {
                    header(subject)
                    if subject.needsIdentity {
                        NeedIdentityNotice()
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(Color.clear)
                    }
                    if subject.blocks.isEmpty && !subject.needsIdentity {
                        Text(t("courseReviews.none")).foregroundStyle(Theme.muted)
                    }
                    ReviewTeacherBlocks(blocks: subject.blocks)
                    textsSection(subject)
                } else if failed {
                    Button(t("common.retry")) { Task { await load() } }
                }
            }
            .themedRows()
        }
        .themedList()
        .overlay { if subject == nil && !failed { ProgressView() } }
        .navigationTitle(subject?.title ?? route.title ?? t("courseInfo.reviews"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let subject {
                ToolbarItem(placement: .topBarTrailing) {
                    NavigationLink(value: ReviewFormRoute(subject: subject.subject, courseId: route.courseId)) {
                        Label(t("courseReviews.write"), systemImage: "square.and.pencil")
                    }
                    .disabled(subject.needsIdentity)
                }
            }
        }
        .refreshable { await load() }
        // Back from Settings, an identity may be there.
        .task { if subject?.needsIdentity != false { await load() } }
        .confirmationDialog(t("courseReviews.report"), isPresented: Binding(
            get: { reporting != nil }, set: { if !$0 { reporting = nil } }
        ), titleVisibility: .visible, presenting: reporting) { text in
            ForEach(ReviewLabels.reportReasons, id: \.self) { reason in
                Button(ReviewLabels.reason(reason)) { Task { await report(text, reason) } }
            }
            Button(t("common.cancel"), role: .cancel) {}
        }
        .reviewPageFeedback(page)
    }

    @ViewBuilder
    private func header(_ subject: SubjectReviews) -> some View {
        let facts = [
            subject.codes.joined(separator: " / "),
            subject.classTeachers.isEmpty ? nil : ReviewLabels.teachers(subject.classTeachers),
            subject.fileDay.map { t("courseReviews.fileDay", ["day": $0]) },
        ].compactMap { $0 }.filter { !$0.isEmpty }
        if !facts.isEmpty {
            Section {
                VStack(alignment: .leading, spacing: Theme.space1) {
                    ForEach(facts, id: \.self) { Text($0) }
                }
                .font(.footnote)
                .foregroundStyle(Theme.muted)
                .listRowBackground(Color.clear)
            }
        }
    }

    // MARK: Texts

    @ViewBuilder
    private func textsSection(_ subject: SubjectReviews) -> some View {
        if subject.texts > 0 {
            Section {
                if let texts {
                    ForEach(texts.texts.filter { !hidden.contains($0.id) }, id: \.id) { text in
                        ReviewTextRow(text: text) {
                            reporting = text
                        } hide: {
                            Task { await hide(text) }
                        }
                    }
                } else {
                    HStack {
                        Text(t("courseReviews.texts", ["count": Int(subject.texts)]))
                        Spacer()
                        Button(t("courseReviews.showTexts")) { showTexts(subject) }
                            .fontWeight(.semibold)
                            .buttonStyle(.borderless)
                            .disabled(subject.needsIdentity || page.busy)
                    }
                }
            } header: {
                if texts != nil { Text(t("courseReviews.texts", ["count": Int(subject.texts)])) }
            } footer: {
                if let left = texts?.readsLeft {
                    Text(t("courseReviews.readsLeft", ["count": Int(left)]))
                }
            }
        }
    }

    /// The first read of the day counts against the day's subjects, so it
    /// is said before; a subject already read today opens at once.
    private func showTexts(_ subject: SubjectReviews) {
        if subject.textsRead {
            Task { await loadTexts(subject.subject) }
        } else {
            model.notices.confirm(title: t("courseReviews.texts", ["count": Int(subject.texts)]),
                                  message: t("courseReviews.textsCount", ["limit": Int(subject.readLimit)]),
                                  action: t("courseReviews.showTexts")) {
                Task { await loadTexts(subject.subject) }
            }
        }
    }

    // MARK: Loading

    private func load() async {
        failed = false
        let subjectId = subject?.subject ?? route.subject
        if case let .subject(value)? = await page.call(model, .subject(subject: subjectId, courseId: route.courseId)) {
            subject = value
            // Texts read today are kept on this device; showing them again
            // counts nothing.
            if value.textsRead && value.texts > 0 { await loadTexts(value.subject) }
        } else {
            failed = subject == nil
        }
    }

    private func loadTexts(_ subject: String) async {
        if case let .texts(value)? = await page.call(model, .texts(subject: subject)) {
            texts = value
        }
    }

    private func report(_ text: ReviewText, _ reason: ReportReason) async {
        reporting = nil
        if case .done? = await page.call(model, .report(id: text.id, reason: reason)) {
            model.notices.show(t("courseReviews.reported"))
        }
    }

    private func hide(_ text: ReviewText) async {
        if case .done? = await page.call(model, .hide(id: text.id)) {
            hidden.insert(text.id)
        }
    }
}

/// One comment, anonymous: its text, and Report or Hide.
private struct ReviewTextRow: View {
    let text: ReviewText
    let report: () -> Void
    let hide: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space3) {
            HStack {
                Text(t("courseReviews.anonymous")).font(.footnote.weight(.semibold)).foregroundStyle(Theme.muted)
                Spacer()
                Menu {
                    Button(t("courseReviews.report"), systemImage: "flag", role: .destructive, action: report)
                    Button(t("courseReviews.hide"), systemImage: "eye.slash", action: hide)
                } label: {
                    Image(systemName: "ellipsis").foregroundStyle(Theme.muted)
                }
                .buttonStyle(.borderless)
            }
            Text(text.body)
                .foregroundStyle(Theme.ink)
                .textSelection(.enabled)
        }
        .padding(.vertical, Theme.space2)
    }
}
