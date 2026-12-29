import IsctCore
import SwiftUI

/// The Reviews half of 授業情報: every subject Core lists, searched and
/// filtered, a page at a time; each row pushes the subject's reviews.
struct ReviewsScreen: View {
    @Binding var section: CourseInfoSection
    @Environment(AppModel.self) private var model
    @State private var page = ReviewPage()
    @State private var query = ""
    @State private var department: String?
    @State private var quarter: UInt8?
    @State private var reviewed = false
    @State private var tags: [BrowseTag] = []
    @State private var list: Listing?
    @State private var departments: [FinderDepartment] = []

    private static let pageSize: UInt32 = 50

    /// What is listed and for which filter; a newer filter replaces it.
    private struct Listing {
        let filter: BrowseFilter
        var rows: [BrowseRow]
        var total: UInt32
        /// How many rows each filter would leave.
        let reviewed: UInt32
        let tags: [BrowseTagCount]
        var needsIdentity: Bool
    }

    private var filter: BrowseFilter {
        BrowseFilter(
            query: query.trimmingCharacters(in: .whitespacesAndNewlines), department: department,
            quarter: quarter, reviewed: reviewed, tags: tags
        )
    }

    var body: some View {
        CourseInfoPage(section: $section) {
            List {
                Group {
                    if list?.needsIdentity == true {
                        NeedIdentityNotice()
                            .listRowInsets(EdgeInsets())
                            .listRowBackground(Color.clear)
                    }
                    // Without an identity there is nothing of the person's to open.
                    if list?.needsIdentity != true {
                        Section {
                            NavigationLink(value: ReviewTakenRoute()) {
                                Label(t("courseReviews.reviewTaken"), systemImage: "square.and.pencil")
                            }
                            NavigationLink(value: MyReviewsRoute()) {
                                Label(t("courseReviews.mine"), systemImage: "person.text.rectangle")
                            }
                        }
                    }
                    Section {
                        SearchField(prompt: t("courseReviews.search"), text: $query)
                        filters
                            .listRowInsets(EdgeInsets(top: Theme.space3, leading: 0, bottom: Theme.space3, trailing: 0))
                    }
                    if let list {
                        Section {
                            ForEach(list.rows, id: \.subject) { row in
                                NavigationLink(value: ReviewSubjectRoute(subject: row.subject, courseId: row.classId, title: row.title)) {
                                    BrowseRowView(row: row)
                                }
                                .onAppear {
                                    if row.subject == list.rows.last?.subject { Task { await loadMore() } }
                                }
                            }
                        }
                        if list.rows.isEmpty {
                            Text(t("examShare.noSubjects")).foregroundStyle(Theme.muted)
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .pageListMargins()
            .overlay { if list == nil && page.busy { ProgressView() } }
            .refreshable { await load(filter) }
        }
        .task { departments = await model.departments() }
        // Results follow the typing, a moment after it stops.
        .task(id: filter) {
            let filter = filter
            if list != nil { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            await load(filter)
        }
        .reviewPageFeedback(page)
    }

    /// The department and quarter menus, then the toggles, in one
    /// row that scrolls sideways.
    private var filters: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Theme.space3) {
                Menu {
                    Picker(selection: $department) {
                        Text(t("courses.all")).tag(nil as String?)
                        ForEach(departments, id: \.unitCode) { Text($0.name).tag(Optional($0.unitCode)) }
                    } label: { EmptyView() }
                } label: {
                    ReviewChip(title: departments.first { $0.unitCode == department }?.name ?? t("courseReviews.filter.department"),
                               selected: department != nil, systemImage: "building.2")
                }
                Menu {
                    Picker(selection: $quarter) {
                        Text(t("lectures.allQuarters")).tag(nil as UInt8?)
                        ForEach(1...4, id: \.self) { Text(verbatim: "\($0)Q").tag(Optional(UInt8($0))) }
                    } label: { EmptyView() }
                } label: {
                    ReviewChip(title: quarter.map { "\($0)Q" } ?? t("courseReviews.filter.quarter"), selected: quarter != nil)
                }
                toggle(t("courseReviews.filter.reviewed"), list?.reviewed, $reviewed)
                ForEach(list?.tags ?? [], id: \.tag) { choice in
                    let tag = choice.tag
                    toggle(ReviewLabels.filter(tag), choice.count, Binding(
                        get: { tags.contains(tag) },
                        set: { on in
                            if on { tags.append(tag) } else { tags.removeAll { $0 == tag } }
                        }))
                }
            }
            .padding(.horizontal, Theme.rowX)
        }
        .buttonStyle(.borderless)
    }

    /// A filter, with how many subjects it would leave.
    private func toggle(_ title: String, _ count: UInt32?, _ on: Binding<Bool>) -> some View {
        Button { on.wrappedValue.toggle() } label: {
            ReviewChip(title: [title, count.map { String($0) }].compactMap { $0 }.joined(separator: " "), selected: on.wrappedValue)
        }
    }

    // MARK: Loading

    private func load(_ filter: BrowseFilter) async {
        guard case let .browse(found)? = await page.call(model, .browse(
            filter: filter, offset: 0, limit: Self.pageSize))
        else { return }
        guard filter == self.filter else { return }
        list = Listing(
            filter: filter, rows: found.rows, total: found.total, reviewed: found.reviewed, tags: found.tags,
            needsIdentity: found.needsIdentity
        )
    }

    /// The next page, once the last row shows.
    private func loadMore() async {
        guard let list, list.rows.count < Int(list.total), !page.busy else { return }
        let filter = list.filter
        guard case let .browse(found)? = await page.call(model, .browse(
            filter: filter, offset: UInt32(list.rows.count), limit: Self.pageSize))
        else { return }
        guard var current = self.list, current.filter == filter else { return }
        current.rows += found.rows
        current.total = found.total
        self.list = current
    }
}

/// A subject in the list: its title, teachers and how many reviewed it,
/// then up to three tags most people agree on, and whom the filter fits.
private struct BrowseRowView: View {
    let row: BrowseRow

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.space2) {
            Text(row.title).foregroundStyle(Theme.ink)
            let meta = [
                row.codes.first,
                row.people > 0 ? t("courseReviews.people", ["count": Int(row.people)]) : nil,
                // Last: of many teachers the lines lose the end.
                row.teachers.isEmpty ? nil : ReviewLabels.teachers(row.teachers),
            ].compactMap { $0 }.joined(separator: " · ")
            if !meta.isEmpty {
                Text(meta).font(.footnote).foregroundStyle(Theme.muted).lineLimit(2)
            }
            if !row.tags.isEmpty {
                FlowLayout {
                    ForEach(row.tags, id: \.self) { ReviewChip(title: ReviewLabels.tag($0)) }
                }
            }
            if !row.matchedTeachers.isEmpty {
                Text(t("courseReviews.matchedTeachers", ["teachers": row.matchedTeachers.joined(separator: " / ")]))
                    .font(.footnote).foregroundStyle(Theme.muted)
            }
        }
        .padding(.vertical, Theme.space1)
    }
}
