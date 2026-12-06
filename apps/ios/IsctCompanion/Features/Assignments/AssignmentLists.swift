import IsctCore
import SwiftUI

/// 今日's 課題: what is left to do across quarters, in the groups of Core's task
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
                // submission note gives way first.
                HStack(alignment: .firstTextBaseline, spacing: Theme.space4) {
                    Text(t("common.assignments")).font(.title3.bold()).foregroundStyle(Theme.ink)
                        .lineLimit(1)
                        .fixedSize()
                    Text(t("assignments.unsubmittedOnly"))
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
            ForEach(board.today.upcoming) { group($0.title, $0.items) }
            group(t("common.noDeadline"), board.today.undated)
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

/// One of Core's calendar groups of upcoming work, with its title.
struct UpcomingGroup: Identifiable {
    let id: String
    let title: String
    let items: [DeadlineItem]
}

extension DeadlineGroups {
    /// Upcoming work by calendar day in Japan, nearest first, as Core grouped it.
    var upcoming: [UpcomingGroup] {
        [
            UpcomingGroup(id: "today", title: t("common.today"), items: dueToday),
            UpcomingGroup(id: "tomorrow", title: t("common.tomorrow"), items: dueTomorrow),
            UpcomingGroup(id: "thisWeek", title: t("common.thisWeek"), items: dueThisWeek),
            UpcomingGroup(id: "nextWeek", title: t("common.nextWeek"), items: dueNextWeek),
            UpcomingGroup(id: "later", title: t("common.later"), items: later),
        ]
    }

    /// The rows 今日 shows, in its order.
    var openRows: [DeadlineItem] {
        pinned + dueToday + dueTomorrow + dueThisWeek + dueNextWeek + later + undated + pastRecent
    }

    /// Nothing left to do among the groups 今日 shows.
    var isOpenEmpty: Bool { openRows.isEmpty }

    /// The archive row for one assignment, in whichever group Core put it.
    func item(_ id: String) -> DeadlineItem? {
        (openRows + pastEarlier + hidden).first { $0.assignmentId == id }
    }
}

/// Every assignment across quarters whatever its state (`AssignmentBoard.record`);
/// older past work stays folded, hidden work comes back from here.
struct RecordScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        List {
            if let record = model.board?.record {
                if record.isOpenEmpty && record.pastEarlier.isEmpty && record.hidden.isEmpty {
                    Text(t("lectures.noAssignments"))
                        .foregroundStyle(Theme.muted)
                        .listRowBackground(Color.clear)
                } else {
                    RecordSections(record: record)
                }
            } else {
                // Core has not answered yet: rows shaped like the ones coming.
                SkeletonRows(rows: 4)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
            }
        }
        .listStyle(.insetGrouped)
        .scrollContentBackground(.hidden)
        .background(Theme.bg)
        .navigationTitle(t("common.allAssignments"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .onAppear { model.syncHint(.open(view: .assignments)) }
    }
}

/// An assignment archive as list sections, for すべての課題 and 授業's 課題. With
/// `selectable`, rows are tags of the list's selection, which opens them
/// beside it, instead of buttons that push.
struct RecordSections: View {
    let record: DeadlineGroups
    var selectable = false
    /// The selectable list's chosen row, drawn in the accent tint: a themed
    /// row background hides the system's selection.
    var selected: String? = nil
    @State private var unfolded = false

    var body: some View {
        group(t("common.pinned"), record.pinned)
        ForEach(record.upcoming) { group($0.title, $0.items) }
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
                            .listRowBackground(selected == item.assignmentId ? Theme.accentSoft : Theme.surface)
                    } else {
                        AssignmentListRow(item: item, hidden: hidden) { DeadlineRow(item: item, now: AppClock.now) }
                    }
                }
            }
        }
    }
}

/// One assignment in a 課題 list (今日 or the record). A plain button rather than a NavigationLink,
/// with the system row highlight rather than `PressableStyle`, whose dip on
/// touch-down fights the swipe. It draws the same chevron as 今日's card rows
/// (`CardLink`), so every assignment row that pushes looks the same.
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
            HStack(spacing: 0) {
                label
                RowChevron().padding(.trailing, Theme.space9)
            }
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
