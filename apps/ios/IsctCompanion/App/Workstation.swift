import IsctCore
import SwiftUI

// The wide container (slotledger `approach/ipad-landscape-workstation`): desktop's
// rail and status bar around the same pages the tab bar switches, with 今日 and
// 授業 beside what they opened.

/// Desktop's page rail: the pages, then 設定 at its foot. ⌘1–4 and ⌘, switch
/// pages from a keyboard, as on desktop.
struct PageRail<Menu: View>: View {
    @Binding var selection: AppTab
    /// A row's context menu: the site picker on ウェブ.
    @ViewBuilder var menu: (AppTab) -> Menu

    var body: some View {
        VStack(spacing: Theme.space2) {
            ForEach(Array(Layout.rail.enumerated()), id: \.element) { index, tab in
                item(tab)
                    .keyboardShortcut(KeyEquivalent(Character("\(index + 1)")), modifiers: .command)
            }
            Spacer(minLength: Theme.space4)
            item(.settings).keyboardShortcut(",", modifiers: .command)
        }
        .padding(.horizontal, Theme.space4)
        .padding(.vertical, Theme.space7)
        .frame(width: 72)
        .background(Theme.surface.opacity(0.7).ignoresSafeArea())
    }

    private func item(_ tab: AppTab) -> some View {
        let selected = selection == tab
        return Button {
            selection = tab
        } label: {
            VStack(spacing: Theme.space2) {
                Image(systemName: tab.symbol)
                    .font(.title3)
                    .frame(height: 24)
                Text(tab.title)
                    .font(.caption2.weight(.semibold))
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, Theme.space4)
            .foregroundStyle(selected ? Theme.accent : Theme.muted)
            .background(selected ? Theme.accentSoft : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusControl, style: .continuous))
            .contentShape(RoundedRectangle(cornerRadius: Theme.radiusControl, style: .continuous))
        }
        .buttonStyle(.plain)
        .hoverEffect(.highlight)
        .contextMenu { menu(tab) }
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// 今日 or 授業: a list and what it opened. Stacked, the opened page is pushed
/// over the list; when wide it is beside it. It is the same stack either way,
/// so a turn moves the open pages without building them again.
struct SplitPage<List: View>: View {
    /// What the pane says with nothing open.
    struct Empty {
        let text: String
        let symbol: String
    }

    let tab: AppTab
    let wide: Bool
    /// Nil gives the list the whole width while nothing is open.
    var empty: Empty?
    /// The list, told whether a page is open.
    @ViewBuilder let list: (_ open: Bool) -> List
    @Environment(Navigator.self) private var navigator

    var body: some View {
        let open = navigator.paths[tab]?.isEmpty == false
        let pane = open || empty != nil
        HStack(spacing: 0) {
            if wide {
                NavigationStack { list(open) }
                    .frame(maxWidth: pane ? 360 : .infinity)
                    .transition(.identity)
                if pane { Divider().ignoresSafeArea(edges: .top) }
            }
            if !wide || pane {
                PageStack(tab: tab) {
                    // One root for the destinations, whichever it shows.
                    Group {
                        if !wide {
                            list(open)
                        } else if let empty {
                            ContentUnavailableView(empty.text, systemImage: empty.symbol)
                        } else {
                            Theme.bg.ignoresSafeArea()
                        }
                    }
                }
                .transition(wide ? .move(edge: .trailing).combined(with: .opacity) : .identity)
            }
        }
        .frame(maxWidth: .infinity)
        .background(Theme.bg)
        .animation(.smooth(duration: Theme.motionSlow), value: wide && open)
    }
}

/// Desktop's status bar under the page: whether each school source's account
/// is connected, and the sync ring. When it last updated stays in the sheet,
/// which tapping the bar opens.
struct SchoolStatusBar: View {
    @Environment(AppModel.self) private var model
    @State private var showsSheet = false

    var body: some View {
        HStack(spacing: Theme.space9) {
            Button {
                showsSheet = true
            } label: {
                HStack(spacing: Theme.space9) {
                    ForEach(sources, id: \.source) { source in
                        HStack(spacing: Theme.space4) {
                            Circle().fill(color(source)).frame(width: 8, height: 8)
                            VStack(alignment: .leading, spacing: 0) {
                                Text(SyncText.source(source.source))
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(Theme.ink)
                                Text(state(source))
                                    .font(.caption2)
                                    .foregroundStyle(Theme.muted)
                            }
                        }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(t("common.schoolConnection"))
            SyncRingButton()
        }
        .padding(.horizontal, Theme.space8)
        .frame(minHeight: 48)
        .background(Theme.surface.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) { Rectangle().fill(Theme.line).frame(height: 0.5) }
        .sheet(isPresented: $showsSheet) { SyncStatusSheet() }
    }

    /// The school sites, which have a sign-in; reference data and the catalog
    /// stay in the sheet.
    private var sources: [SourceView] {
        model.syncSnapshot?.sources.filter { $0.session != nil } ?? []
    }

    /// The account's sign-in line: LMS signs in with Science Tokyo, 教務Web
    /// with Tokyo Tech.
    private func state(_ source: SourceView) -> String {
        model.profileSession(source.source == "lms" ? .science : .tokyoTech)
            .map { SchoolSessionText.line($0) } ?? t("common.notConnected")
    }

    private func color(_ source: SourceView) -> Color {
        if source.failure != nil { return Theme.danger }
        if source.maintenance != nil { return Theme.warn }
        return source.session == .notConfigured ? Theme.muted : Theme.ok
    }
}
