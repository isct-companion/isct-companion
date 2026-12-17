import IsctCore
import SwiftUI

/// 今日's 締切: what is left to do across quarters under 課題, in the groups of
/// Core's task timeline (`AssignmentBoard.today`), then under その他 the
/// person's own deadlines of no course (`AssignmentBoard.other`) while there
/// is one, as sections of 今日's list so the rows keep the system swipes:
/// right pins, left hides. Every assignment, submitted and hidden included,
/// sits behind すべて.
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

/// The groups 今日 shows of what is left to do, rows that pin and hide by
/// swiping.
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
    @State private var hiddenOpen = false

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
        .contextMenu {
            if let course = item.courseId, !item.other {
                Button(t("common.openCourse"), systemImage: "book") { push(CourseRoute(id: course)) }
            }
            if let url = item.sourceUrl {
                Button(t(item.custom ? "assignments.openLink" : "common.submitInLMS"), systemImage: "arrow.up.forward.square") {
                    push(WebRouter.PushedPage(site: .scienceLms, target: url, title: item.title))
                }
            }
            if item.custom {
                CustomDeadlineButtons(item: item) { editing = true }
            }
            // その他 neither pins nor hides: completing deletes it.
            if !item.other {
                AssignmentMarkButtons(item: item, hidden: hidden) { acted += 1 }
            }
            if item.custom {
                Button(t("common.delete"), systemImage: "trash", role: .destructive) { deleting = true }
            }
        }
        .sheet(isPresented: $editing) { CustomDeadlineEditor(existing: item.customValue) }
        .modifier(CustomDeadlineDeletion(isPresented: $deleting, title: item.title, assignmentId: item.assignmentId))
        .swipeActions(edge: .leading) {
            if !hidden && !item.other && item.pinOffered {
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
            } else if !item.other {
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

/// Done (or not done again) and edit, for a deadline the person added: a
/// row's context menu and the assignment page's menu.
struct CustomDeadlineButtons: View {
    let item: DeadlineItem
    let edit: () -> Void
    @Environment(AppModel.self) private var model

    var body: some View {
        Button(t(item.submitted ? "assignments.reopen" : "common.done"), systemImage: "checkmark.circle") {
            Task { await model.setCustomDeadlineDone(item.assignmentId, !item.submitted) }
        }
        Button(t("common.edit"), systemImage: "pencil", action: edit)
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
