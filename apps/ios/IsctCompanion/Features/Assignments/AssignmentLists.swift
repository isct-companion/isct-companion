import IsctCore
import SwiftUI

/// 今日's 締切: what is left to do across quarters under 課題, in the groups of
/// Core's task timeline (`AssignmentBoard.today`), then under その他 the
/// person's own deadlines of no course (`AssignmentBoard.other`) while there
/// is one, as sections of 今日's list so the rows keep the system swipe
/// actions. Every assignment, submitted and hidden included, sits behind
/// すべて.
struct TodayAssignmentSections: View {
    let now: Date
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    @State private var adding = false

    var body: some View {
        if let board = model.board {
            Section {
                if board.today.isOpenEmpty {
                    Text(t("assignments.noUnsubmittedAssignments"))
                        .foregroundStyle(Theme.muted)
                        .listRowBackground(Color.clear)
                }
            } header: {
                // 締切 and 課題 in one header, so no section gap parts them.
                VStack(alignment: .leading, spacing: Theme.space4) {
                    HStack(alignment: .firstTextBaseline, spacing: Theme.space4) {
                        Text(t("today.deadlines")).font(.title3.bold()).foregroundStyle(Theme.ink)
                            .lineLimit(1)
                        Spacer(minLength: Theme.space2)
                        Button {
                            adding = true
                        } label: {
                            Text(t("assignments.addDeadline")).font(.subheadline.weight(.semibold))
                        }
                        .fixedSize()
                        .sheet(isPresented: $adding) { CustomDeadlineEditor(existing: nil) }
                    }
                    KindHeading(title: t("common.assignments"), note: t("assignments.unsubmittedOnly")) {
                        Button {
                            push(AssignmentRecordRoute())
                        } label: {
                            Text(t("assignments.seeAll")).font(.subheadline.weight(.semibold))
                        }
                        .fixedSize()
                    }
                }
                .textCase(nil)
                .padding(.top, Theme.space4)
            }
            OpenDeadlineSections(groups: board.today, now: now)
            if !board.other.isOpenEmpty {
                Section {
                    EmptyView()
                } header: {
                    KindHeading(title: t("today.otherDeadlines")) { EmptyView() }
                }
                OpenDeadlineSections(groups: board.other, now: now)
            }
        }
    }
}

/// The heading of one part of 今日's 締切, with a note on what it lists and its
/// action on the right. One line on the narrowest phone: the title never
/// wraps, the note gives way first.
private struct KindHeading<Action: View>: View {
    let title: String
    var note = ""
    @ViewBuilder var action: Action

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.space4) {
            Text(title).font(.headline).foregroundStyle(Theme.ink)
                .lineLimit(1)
                .fixedSize()
            Text(note).font(.footnote).foregroundStyle(Theme.muted)
                .lineLimit(1)
            Spacer(minLength: Theme.space2)
            action
        }
        .textCase(nil)
    }
}

/// The groups 今日 shows of what is left to do.
private struct OpenDeadlineSections: View {
    let groups: DeadlineGroups
    let now: Date

    var body: some View {
        group(t("common.pinned"), groups.pinned)
        ForEach(groups.upcoming) { group($0.title, $0.items) }
        group(t("common.noDeadline"), groups.undated)
        group(t("common.overdue"), groups.pastRecent)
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

/// Rows an unfolded list adds each time the page reaches its end.
let foldPage = 30

/// The end of an unfolded list's page. A row of its own, so the list makes it
/// appear only when it is reached.
struct FoldEnd: View {
    let reached: () -> Void

    var body: some View {
        Color.clear
            .frame(height: 1)
            .listRowBackground(Color.clear)
            .onAppear(perform: reached)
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
    /// How much of the older work is unfolded; none until asked.
    @State private var earlierShown = 0
    @State private var hiddenOpen = false

    var body: some View {
        group(t("common.pinned"), record.pinned)
        ForEach(record.upcoming) { group($0.title, $0.items) }
        group(t("common.noDeadline"), record.undated)
        group(t("common.past"), record.pastRecent)
        if !record.pastEarlier.isEmpty {
            if earlierShown > 0 {
                Section(t("common.earlier")) {
                    rows(Array(record.pastEarlier.prefix(earlierShown)))
                    // Reaching the end adds a page, as 今日's 新着 does.
                    if earlierShown < record.pastEarlier.count {
                        FoldEnd { earlierShown += foldPage }
                    }
                }
            } else {
                Section {
                    Button(t("assignments.showCountEarlier", ["count": record.pastEarlier.count])) { earlierShown = foldPage }
                }
            }
        }
        // Hidden work stays folded, as on the desktop: hiding a row means not
        // seeing it until asked.
        if !record.hidden.isEmpty {
            Section {
                DisclosureGroup("\(t("assignments.hiddenAssignments")) · \(record.hidden.count)", isExpanded: $hiddenOpen) {
                    rows(record.hidden, hidden: true)
                }
            }
        }
    }

    @ViewBuilder
    private func group(_ title: String, _ items: [DeadlineItem]) -> some View {
        if !items.isEmpty {
            Section(title) { rows(items) }
        }
    }

    private func rows(_ items: [DeadlineItem], hidden: Bool = false) -> some View {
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

/// One assignment in a 課題 list (今日 or the record). A plain button rather than a NavigationLink,
/// with the system row highlight rather than `PressableStyle`, whose dip on
/// touch-down fights the swipe. It draws the same chevron as 今日's card rows
/// (`CardLink`), so every assignment row that pushes looks the same.
/// A tap opens it, and its page leads on to the course and the LMS or link; a
/// swipe left shows what changes the row and rests there. No swipe acts by
/// itself.
struct AssignmentListRow<Content: View>: View {
    let item: DeadlineItem
    var hidden = false
    @ViewBuilder var label: Content
    @Environment(AppModel.self) private var model
    @Environment(\.push) private var push
    /// Bumped by every pin or hide, so each one answers with a tap.
    @State private var acted = 0
    @State private var editing = false
    @State private var deleting = false

    var body: some View {
        Button {
            // その他 has no assignment page: its link opens, or its editor.
            if !item.other {
                push(AssignmentRoute(id: item.assignmentId))
            } else if let url = item.sourceUrl {
                push(WebRouter.PushedPage(site: .scienceLms, target: url, title: item.title))
            } else {
                editing = true
            }
        } label: {
            HStack(spacing: 0) {
                label
                RowChevron().padding(.trailing, Theme.space9)
            }
        }
        .listRowInsets(EdgeInsets())
        // The first button sits at the trailing edge, so this reads from the
        // right: the same order on screen as Android's `AssignmentRow`.
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            if item.custom {
                // No destructive role: it takes the row out before the person
                // confirms.
                action(t("common.delete"), "trash", Theme.danger) { deleting = true }
            }
            // その他 neither pins nor hides: completing deletes it.
            if !item.other {
                if hidden {
                    action(t("common.restore"), "eye", Theme.muted) { setHidden(false) }
                } else {
                    action(t("common.hide"), "eye.slash", Theme.muted) { setHidden(true) }
                    if item.pinOffered {
                        action(t(item.pinned ? "common.unpin" : "common.pin"), item.pinned ? "pin.slash" : "pin", Theme.accent) {
                            togglePin()
                        }
                    }
                }
            }
            if item.custom {
                action(t("common.edit"), "pencil", Theme.warn) { editing = true }
                action(t(item.submitted ? "assignments.reopen" : "common.done"), "checkmark.circle", Theme.ok) {
                    Task { await model.setCustomDeadlineDone(item.assignmentId, !item.submitted) }
                }
            }
        }
        .sheet(isPresented: $editing) { CustomDeadlineEditor(existing: item.customValue) }
        .modifier(CustomDeadlineDeletion(isPresented: $deleting, title: item.title, assignmentId: item.assignmentId))
        .sensoryFeedback(.impact(weight: .light), trigger: acted)
        .handInTarget(item)
    }

    private func action(_ title: String, _ icon: String, _ tint: Color, run: @escaping () -> Void) -> some View {
        Button(action: run) { Label(title, systemImage: icon) }.tint(tint)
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

/// Pin and hide (or restore) as menu items: 今日's card of the class in
/// progress and the assignment page's menu.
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
            if item.pinOffered {
                Button(item.pinned ? t("common.unpin") : t("common.pin"), systemImage: "pin") {
                    acted()
                    Task { await model.setPinned(item, !item.pinned) }
                }
            }
            Button(t("common.hide"), systemImage: "eye.slash", role: .destructive) { setHidden(true) }
        }
    }

    private func setHidden(_ hide: Bool) {
        acted()
        Task { await model.setHidden(item, hide) }
    }
}
