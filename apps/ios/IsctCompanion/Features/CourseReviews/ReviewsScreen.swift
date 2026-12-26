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
    @State private var offeredThisYear = false
    @State private var quarter: UInt8?
    @State private var reviewed = false
    @State private var tags: [BrowseTag] = []
    @State private var sort = BrowseSort.reviews
    @State private var list: Listing?
    @State private var departments: [FinderDepartment] = []

    private static let pageSize: UInt32 = 50

    /// What is listed and for which request; a newer request replaces it.
    private struct Listing {
        let request: Request
        var rows: [BrowseRow]
        var total: UInt32
        var reviewedOnly: Bool
        var needsIdentity: Bool
    }

    private struct Request: Hashable {
        let filter: BrowseFilter
        let sort: BrowseSort
    }

    private var request: Request {
        Request(filter: BrowseFilter(
            query: query.trimmingCharacters(in: .whitespacesAndNewlines), department: department,
            offeredThisYear: offeredThisYear, quarter: quarter, reviewed: reviewed, tags: tags
        ), sort: sort)
    }

    /// The finder's departments by unit code, the value the filter matches.
    private var units: [FinderDepartment] {
        var seen = Set<String>()
        return departments.filter { seen.insert($0.unitCode).inserted }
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
                    Section {
                        NavigationLink(value: ReviewTakenRoute()) {
                            Label(t("courseReviews.reviewTaken"), systemImage: "square.and.pencil")
                        }
                        NavigationLink(value: MyReviewsRoute()) {
                            Label(t("courseReviews.mine"), systemImage: "person.text.rectangle")
                        }
                    }
                    Section {
                        searchField
                        filters
                            .listRowInsets(EdgeInsets(top: Theme.space3, leading: 0, bottom: Theme.space3, trailing: 0))
                    } footer: {
                        if list?.reviewedOnly == true { Text(t("courseReviews.reviewedOnly")) }
                    }
                    if let list {
                        Section {
                            ForEach(list.rows, id: \.subject) { row in
                                NavigationLink(value: ReviewSubjectRoute(subject: row.subject, title: row.title)) {
                                    BrowseRowView(row: row)
                                }
                                .onAppear {
                                    if row.subject == list.rows.last?.subject { Task { await loadMore() } }
                                }
                            }
                        }
                        if list.rows.isEmpty {
                            Text(t("courseReviews.none")).foregroundStyle(Theme.muted)
                        }
                    }
                }
                .themedRows()
            }
            .themedList()
            .pageListMargins()
            .overlay { if list == nil && page.busy { ProgressView() } }
            .refreshable { await load(request) }
        }
        .task { departments = await model.departments() }
        // Results follow the typing, a moment after it stops.
        .task(id: request) {
            let request = request
            if list != nil { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            await load(request)
        }
        .reviewPageFeedback(page)
    }

    private var searchField: some View {
        HStack(spacing: Theme.space4) {
            Image(systemName: "magnifyingglass").foregroundStyle(Theme.muted)
            TextField(t("courseReviews.search"), text: $query)
                .submitLabel(.search)
                .autocorrectionDisabled()
            if !query.isEmpty {
                Button { query = "" } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(Theme.muted)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(t("common.clear"))
            }
        }
    }

    /// The sort, the department and quarter menus, then the toggles, in one
    /// row that scrolls sideways.
    private var filters: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Theme.space3) {
                Menu {
                    Picker(selection: $sort) {
                        Text(t("courseReviews.sort.reviews")).tag(BrowseSort.reviews)
                        Text(t("courseReviews.sort.code")).tag(BrowseSort.code)
                    } label: { EmptyView() }
                } label: {
                    ReviewChip(title: t(sort == .reviews ? "courseReviews.sort.reviews" : "courseReviews.sort.code"),
                               systemImage: "arrow.up.arrow.down")
                }
                Menu {
                    Picker(selection: $department) {
                        Text(t("courses.all")).tag(nil as String?)
                        ForEach(units, id: \.unitCode) { Text($0.name).tag(Optional($0.unitCode)) }
                    } label: { EmptyView() }
                } label: {
                    ReviewChip(title: units.first { $0.unitCode == department }?.name ?? t("courseReviews.filter.department"),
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
                toggle(t("courseReviews.filter.offeredThisYear"), $offeredThisYear)
                toggle(t("courseReviews.filter.reviewed"), $reviewed)
                ForEach(ReviewLabels.browseTags, id: \.self) { tag in
                    toggle(ReviewLabels.filter(tag), Binding(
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

    private func toggle(_ title: String, _ on: Binding<Bool>) -> some View {
        Button { on.wrappedValue.toggle() } label: {
            ReviewChip(title: title, selected: on.wrappedValue)
        }
    }

    // MARK: Loading

    private func load(_ request: Request) async {
        guard case let .browse(found)? = await page.call(model, .browse(
            filter: request.filter, sort: request.sort, offset: 0, limit: Self.pageSize))
        else { return }
        guard request == self.request else { return }
        list = Listing(request: request, rows: found.rows, total: found.total, reviewedOnly: found.reviewedOnly,
                       needsIdentity: found.needsIdentity)
    }

    /// The next page, once the last row shows.
    private func loadMore() async {
        guard let list, list.rows.count < Int(list.total), !page.busy else { return }
        let request = list.request
        guard case let .browse(found)? = await page.call(model, .browse(
            filter: request.filter, sort: request.sort, offset: UInt32(list.rows.count), limit: Self.pageSize))
        else { return }
        guard var current = self.list, current.request == request else { return }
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
                row.teachers.isEmpty ? nil : ReviewLabels.teachers(row.teachers),
                row.people > 0 ? t("courseReviews.people", ["count": Int(row.people)]) : nil,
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
