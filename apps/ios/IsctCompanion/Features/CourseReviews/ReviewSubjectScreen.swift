import IsctCore
import SwiftUI

/// One subject's reviews as Core lays them out: teacher blocks in its
/// order, each source apart, every row's tags side by side with their counts
/// (never a share or a verdict), the self-reported grades and the comments.
struct ReviewSubjectScreen: View {
    let route: ReviewSubjectRoute
    @Environment(AppModel.self) private var model
    @State private var page = ReviewPage()
    @State private var subject: SubjectReviews?
    @State private var failed = false
    /// The list's teacher filter; a class's page has its own teachers.
    @State private var teacher: String?
    @State private var othersOpen = false
    @State private var texts: ReviewTexts?
    @State private var hidden: Set<String> = []
    @State private var reporting: ReviewText?

    private var ready: Bool { model.identityStatus?.isReady == true }

    var body: some View {
        List {
            Group {
                if let subject {
                    header(subject)
                    if !ready {
                        NeedIdentityNotice()
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(Color.clear)
                    }
                    if route.courseId == nil && !subject.teachers.isEmpty {
                        Section {
                            Picker(t("courseReviews.teachers"), selection: $teacher) {
                                Text(t("courseReviews.group.all")).tag(nil as String?)
                                ForEach(subject.teachers, id: \.self) { Text($0).tag(Optional($0)) }
                            }
                            .pickerStyle(.menu)
                        }
                    }
                    if subject.blocks.isEmpty {
                        Text(t("courseReviews.none")).foregroundStyle(Theme.muted)
                    }
                    ForEach(Array(subject.blocks.enumerated()), id: \.offset) { _, block in
                        teacherBlock(block)
                    }
                    if Self.sourcesApart(subject) {
                        Section {} footer: { Text(t("courseReviews.sourcesApart")) }
                    }
                    if let grades = subject.grades {
                        Section {
                            GradeBars(grades: grades)
                        } header: {
                            Text(t("courseReviews.grades"))
                        } footer: {
                            VStack(alignment: .leading, spacing: Theme.space2) {
                                Text(t("courseReviews.gradesVoluntary"))
                                if grades.few { Text(t("courseReviews.gradesFew", ["count": Int(grades.total)])) }
                            }
                        }
                    }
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
                    .disabled(!ready)
                }
            }
        }
        .refreshable { await load() }
        .task {
            if model.identityStatus == nil { _ = try? await model.identity(.status) }
            if subject == nil { await load() }
        }
        .onChange(of: teacher) { Task { await load() } }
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

    // MARK: Tags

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

    @ViewBuilder
    private func teacherBlock(_ block: TeacherBlock) -> some View {
        let title = ([ReviewLabels.group(block.group)] + (block.teachers.isEmpty ? [] : [ReviewLabels.teachers(block.teachers)]))
            .joined(separator: " · ")
        if block.group == .otherTeachers {
            Section {
                DisclosureGroup(title, isExpanded: $othersOpen) {
                    sources(block.sources)
                }
            }
        } else {
            Section(title) { sources(block.sources) }
        }
    }

    @ViewBuilder
    private func sources(_ sources: [SourceBlock]) -> some View {
        ForEach(Array(sources.enumerated()), id: \.offset) { _, source in
            ReviewSourceView(source: source)
        }
    }

    /// Whether any block shows earlier years' tags and the app's own side
    /// by side, which the page says once.
    private static func sourcesApart(_ subject: SubjectReviews) -> Bool {
        subject.blocks.contains { block in
            block.sources.contains { $0.source == .app } && block.sources.contains { $0.source != .app }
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
                            .disabled(!ready || page.busy)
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
        let action: ReviewAction = .subject(
            subject: subjectId, courseId: route.courseId, teacher: route.courseId == nil ? teacher : nil)
        if case let .subject(value)? = await page.call(model, action) {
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

/// One source's tags: its label, how many people and which years, then each
/// row with its tags and counts.
private struct ReviewSourceView: View {
    let source: SourceBlock

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space4) {
            VStack(alignment: .leading, spacing: Theme.space1) {
                Text(ReviewLabels.source(source.source)).font(.section).foregroundStyle(Theme.ink)
                let people = source.source == .app
                    ? t("courseReviews.people", ["count": Int(source.people)])
                    : t("courseReviews.atLeastPeople", ["count": Int(source.people)])
                Text([people, ReviewLabels.years(source.firstYear, source.lastYear)].compactMap { $0 }.joined(separator: " · "))
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
                if source.source == .pastEarly {
                    Text(t("courseReviews.source.pastEarlyNote")).font(.footnote).foregroundStyle(Theme.muted)
                }
            }
            ForEach(source.rows, id: \.row) { row in
                VStack(alignment: .leading, spacing: Theme.space2) {
                    Text(ReviewLabels.row(row.row)).font(.footnote).foregroundStyle(Theme.muted)
                    FlowLayout {
                        ForEach(row.tags, id: \.tag) { TagCountChip(tag: $0) }
                    }
                }
            }
            if source.viewsHeldBack {
                Text(t("courseReviews.viewsHeldBack")).font(.footnote).foregroundStyle(Theme.muted)
            }
        }
        .padding(.vertical, Theme.space2)
    }
}

/// The self-reported grades: seven bars of equal width, each with its count.
private struct GradeBars: View {
    let grades: GradeBands
    @ScaledMetric(relativeTo: .caption2) private var height: CGFloat = 96

    var body: some View {
        let top = max(grades.counts.max() ?? 0, 1)
        HStack(alignment: .bottom, spacing: Theme.space2) {
            ForEach(Array(grades.labels.enumerated()), id: \.offset) { index, band in
                let count = index < grades.counts.count ? grades.counts[index] : 0
                VStack(spacing: Theme.space1) {
                    Text(verbatim: String(count)).font(.caption2.monospacedDigit()).foregroundStyle(Theme.muted)
                    RoundedRectangle(cornerRadius: Theme.radiusChip, style: .continuous)
                        .fill(Theme.accent)
                        .frame(height: max(height * CGFloat(count) / CGFloat(top), 1))
                    Text(verbatim: band).font(.caption2).foregroundStyle(Theme.muted)
                        .lineLimit(1).minimumScaleFactor(0.7)
                }
                .frame(maxWidth: .infinity)
                .accessibilityElement(children: .combine)
            }
        }
        .padding(.vertical, Theme.space3)
    }
}

/// One comment, anonymous: its text, the machine translation into the
/// interface language when there is one, and Report or Hide.
private struct ReviewTextRow: View {
    let text: ReviewText
    let report: () -> Void
    let hide: () -> Void
    @State private var original = false

    private var translation: String? {
        let language = Localizer.shared.language
        return text.lang == language ? nil : text.translations[language]
    }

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
            Text(translation.map { original ? text.body : $0 } ?? text.body)
                .foregroundStyle(Theme.ink)
                .textSelection(.enabled)
            if translation != nil {
                Button(t(original ? "courseReviews.machineTranslation" : "courseReviews.showOriginal")) { original.toggle() }
                    .font(.footnote)
                    .buttonStyle(.borderless)
                if !original {
                    Text(t("courseReviews.machineTranslation")).font(.caption2).foregroundStyle(Theme.muted)
                }
            }
        }
        .padding(.vertical, Theme.space2)
    }
}
