import IsctCore
import SwiftUI

/// 今日's 課題: what is left to do this quarter, in the groups of Core's task
/// timeline (`AssignmentBoard.today`), as sections of 今日's list so the rows
/// keep the system swipes: right pins, left hides. Every assignment,
/// submitted and hidden included, sits behind すべて.
struct TodayAssignmentSections: View {
    let now: Date
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push

    var body: some View {
        if let board = model.board {
            Section {
                if board.today.isOpenEmpty {
                    Text(t("assignments.noUnsubmittedAssignments"))
                        .foregroundStyle(Theme.muted)
                        .listRowBackground(Color.clear)
                }
            } header: {
                // One line on the narrowest phone: the title never wraps, the
                // quarter note gives way first.
                HStack(alignment: .firstTextBaseline, spacing: Theme.space4) {
                    Text(t("common.assignments")).font(.title3.bold()).foregroundStyle(Theme.ink)
                        .lineLimit(1)
                        .fixedSize()
                    Text(t("assignments.quarterUnsubmittedOnly", ["quarter": Format.quarter(board.term)]))
                        .font(.footnote)
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                    Spacer(minLength: Theme.space2)
                    Button {
                        push(AssignmentRecordRoute())
                    } label: {
                        Text(t("assignments.seeAll")).font(.subheadline.weight(.semibold))
                    }
                    .fixedSize()
                }
                .textCase(nil)
                .padding(.top, Theme.space4)
            }
            group(t("common.pinned"), board.today.pinned)
            group(t("common.thisWeek"), board.today.dueThisWeek)
            group(t("assignments.nextWeekAndLater"), board.today.later)
            group(t("common.overdue"), board.today.pastRecent)
        }
    }

    @ViewBuilder
    private func group(_ title: String, _ items: [DeadlineItem]) -> some View {
        if !items.isEmpty {
            Section {
                ForEach(items, id: \.assignmentId) { item in
                    AssignmentListRow(item: item) {
                        DeadlineRow(item: item, now: now)
                    }
                }
            } header: {
                Text(title)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Theme.muted)
                    .textCase(nil)
            }
        }
    }
}

struct AssignmentListScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        List { TodayAssignmentSections(now: AppClock.now) }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.bg)
            .navigationTitle(t("widget.assignments"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.visible, for: .navigationBar)
            .onAppear { model.syncHint(.open(view: .assignments)) }
    }
}

extension DeadlineGroups {
    /// Nothing left to do among the groups 今日 shows.
    var isOpenEmpty: Bool {
        pinned.isEmpty && dueThisWeek.isEmpty && later.isEmpty && undated.isEmpty && pastRecent.isEmpty
    }

    /// The quarter's row for one assignment, in whichever group Core put it.
    func item(_ id: String) -> DeadlineItem? {
        [pinned, dueThisWeek, later, undated, pastRecent, pastEarlier, hidden].lazy
            .compactMap { $0.first { $0.assignmentId == id } }.first
    }
}

/// Every assignment of a quarter whatever its state (`AssignmentBoard.record`),
/// this quarter's at first; the toolbar turns back to any quarter that has
/// work (`recordTerms`). Older past work stays folded, hidden work comes back
/// from here.
struct RecordScreen: View {
    @Environment(AppModel.self) private var model
    /// The quarter picked; none is this quarter's.
    @State private var term: String?
    @State private var picked: AssignmentBoard?

    var body: some View {
        List {
            if let board = shown {
                RecordSections(record: board.record)
                    .id(board.term)
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Theme.bg)
        .navigationTitle(t("common.allAssignments"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbar {
            if let board = model.board {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu {
                        Picker(t("common.quarter"), selection: Binding(
                            get: { term ?? board.term },
                            set: { term = $0 }
                        )) {
                            ForEach(board.recordTerms, id: \.self) { Text(Self.label($0)).tag($0) }
                        }
                    } label: {
                        Text(Self.label(term ?? board.term)).font(.subheadline.weight(.semibold))
                    }
                }
            }
        }
        .task(id: "\(term ?? "")-\(model.contentRevision)") {
            guard let term else { picked = nil; return }
            picked = await model.board(term: term)
        }
        .onAppear { model.syncHint(.open(view: .assignments)) }
    }

    /// This quarter's board, or the picked quarter's once Core gives it.
    private var shown: AssignmentBoard? {
        guard let term, term != model.board?.term else { return model.board }
        return picked
    }

    /// `2026-3Q` as `2026年度 3Q`.
    private static func label(_ term: String) -> String {
        let year = term.split(separator: "-").first.map(String.init) ?? term
        return "\(t("timetable.academicYear", ["year": year])) \(Format.quarter(term))"
    }
}

/// A quarter's record as list sections, for すべての課題 and 授業's 課題. With
/// `selectable`, rows are tags of the list's selection, which opens them
/// beside it, instead of buttons that push.
struct RecordSections: View {
    let record: DeadlineGroups
    var selectable = false
    @State private var unfolded = false

    var body: some View {
        group(t("common.pinned"), record.pinned)
        group(t("common.thisWeek"), record.dueThisWeek)
        group(t("assignments.nextWeekAndLater"), record.later)
        group(t("common.noDeadline"), record.undated)
        group(t("common.past"), record.pastRecent)
        if !record.pastEarlier.isEmpty {
            if unfolded {
                group(t("common.earlier"), record.pastEarlier)
            } else {
                Section {
                    Button(t("assignments.showCountEarlier", ["count": record.pastEarlier.count])) { unfolded = true }
                }
            }
        }
        group(t("assignments.hidden"), record.hidden, hidden: true)
    }

    @ViewBuilder
    private func group(_ title: String, _ items: [DeadlineItem], hidden: Bool = false) -> some View {
        if !items.isEmpty {
            Section(title) {
                ForEach(items, id: \.assignmentId) { item in
                    if selectable {
                        DeadlineRow(item: item, now: AppClock.now)
                            .handInTarget(item)
                            .tag(item.assignmentId)
                    } else {
                        AssignmentListRow(item: item, hidden: hidden) { DeadlineRow(item: item, now: AppClock.now) }
                    }
                }
            }
        }
    }
}

/// One assignment in a 課題 list (今日 or the record). A plain button rather than a NavigationLink,
/// so List draws no disclosure chevron, and with the system row highlight
/// rather than `PressableStyle`, whose dip on touch-down fights the swipe.
/// Swipe right pins (full swipe allowed); swipe left hides, never by a long
/// pull alone. A hidden row offers only 戻す.
struct AssignmentListRow<Content: View>: View {
    let item: DeadlineItem
    var hidden = false
    @ViewBuilder var label: Content
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    /// Bumped by every pin or hide, so each one answers with a tap.
    @State private var acted = 0

    var body: some View {
        Button {
            push(AssignmentRoute(id: item.assignmentId))
        } label: {
            label
        }
        .listRowInsets(EdgeInsets())
        .contextMenu {
            if let course = item.courseId {
                Button(t("common.openCourse"), systemImage: "book") { push(CourseRoute(id: course)) }
            }
            if let url = item.sourceUrl {
                Button(t("common.submitInLMS"), systemImage: "arrow.up.forward.square") {
                    push(WebRouter.PushedPage(site: .scienceLms, target: url, title: item.title))
                }
            }
            AssignmentMarkButtons(item: item, hidden: hidden) { acted += 1 }
        }
        .swipeActions(edge: .leading) {
            if !hidden {
                Button {
                    togglePin()
                } label: {
                    Label(item.pinned ? t("common.unpin") : t("common.pin"), systemImage: item.pinned ? "pin.slash" : "pin")
                }
                .tint(Theme.accent)
            }
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: hidden) {
            if hidden {
                Button { setHidden(false) } label: { Label(t("common.restore"), systemImage: "eye") }
                    .tint(Theme.accent)
            } else {
                Button { setHidden(true) } label: { Label(t("common.hide"), systemImage: "eye.slash") }
                    .tint(Theme.muted)
            }
        }
        .sensoryFeedback(.impact(weight: .light), trigger: acted)
        .handInTarget(item)
    }

    private func togglePin() {
        acted += 1
        Task { await model.setPinned(item, !item.pinned) }
    }

    private func setHidden(_ hide: Bool) {
        acted += 1
        Task { await model.setHidden(item, hide) }
    }
}

/// Pin and hide (or restore) as menu items: a row's context menu and the
/// assignment page's menu, the way to them without the swipes.
struct AssignmentMarkButtons: View {
    let item: DeadlineItem
    var hidden: Bool
    /// Runs with each choice, for the caller's tap feedback.
    var acted: () -> Void = {}
    @Environment(AppModel.self) private var model

    var body: some View {
        if hidden {
            Button(t("common.restore"), systemImage: "eye") { setHidden(false) }
        } else {
            Button(item.pinned ? t("common.unpin") : t("common.pin"), systemImage: "pin") {
                acted()
                Task { await model.setPinned(item, !item.pinned) }
            }
            Button(t("common.hide"), systemImage: "eye.slash", role: .destructive) { setHidden(true) }
        }
    }

    private func setHidden(_ hide: Bool) {
        acted()
        Task { await model.setHidden(item, hide) }
    }
}
