import IsctCore
import SwiftUI

struct RecordScreen: View {
    private enum Scope: Hashable {
        case quarter(String)
        case all
    }

    @Environment(AppModel.self) private var model
    @State private var selection: Scope?

    @State private var quarter = CoreRead<AssignmentBoard>()

    private var scope: Scope? { selection ?? model.currentTerm.map(Scope.quarter) }

    private var record: DeadlineGroups? {
        switch scope {
        case .quarter: quarter.value?.record
        case .all: model.board?.record
        case nil: nil
        }
    }

    var body: some View {
        List {
            if case .quarter = scope {
                ReadFailure(quarter)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
            }
            if let record {
                if record.isOpenEmpty && record.pastEarlier.isEmpty && record.hidden.isEmpty {
                    Text(t("lectures.noAssignments"))
                        .foregroundStyle(Theme.muted)
                        .listRowBackground(Color.clear)
                } else {
                    RecordSections(record: record).id(scope)
                }
            } else if quarter.failure == nil {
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
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    Picker(t("common.quarter"), selection: Binding(get: { scope }, set: { selection = $0 })) {
                        Text(t("lectures.allQuarters")).tag(Optional(Scope.all))
                        ForEach(model.allTerms.reversed(), id: \.self) { term in
                            Text(verbatim: term).tag(Optional(Scope.quarter(term)))
                        }
                    }
                } label: {
                    switch scope {
                    case let .quarter(term): Text(verbatim: term)
                    case .all: Text(t("lectures.allQuarters"))
                    case nil: Text(t("common.quarter"))
                    }
                }
            }
        }
        .onAppear { model.syncHint(.open(view: .assignments)) }
        .reading(quarter, of: quarterTerm, enabled: quarterTerm != nil) { try await $0.board(term: quarterTerm ?? "") }
    }

    private var quarterTerm: String? {
        if case let .quarter(term) = scope { term } else { nil }
    }
}
