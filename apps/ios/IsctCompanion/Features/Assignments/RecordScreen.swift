import IsctCore
import SwiftUI

struct RecordScreen: View {
    private enum Scope: Hashable {
        case quarter(String)
        case all
    }

    @Environment(AppModel.self) private var model
    @State private var selection: Scope?

    @State private var loaded: (term: String, record: DeadlineGroups)?

    private var scope: Scope? { selection ?? model.currentTerm.map(Scope.quarter) }

    private var record: DeadlineGroups? {
        switch scope {
        case let .quarter(term): loaded?.term == term ? loaded?.record : nil
        case .all: model.board?.record
        case nil: nil
        }
    }

    var body: some View {
        List {
            if let record {
                if record.isOpenEmpty && record.pastEarlier.isEmpty && record.hidden.isEmpty {
                    Text(t("lectures.noAssignments"))
                        .foregroundStyle(Theme.muted)
                        .listRowBackground(Color.clear)
                } else {
                    RecordSections(record: record).id(scope)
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
        .task(id: ReadKey(scope: scope, revision: model.contentRevision)) {
            guard case let .quarter(term) = scope else { return }
            let board = await model.board(term: term)
            guard !Task.isCancelled else { return }
            loaded = board.map { (term, $0.record) }
        }
    }

    private struct ReadKey: Equatable {
        let scope: Scope?
        let revision: Int
    }
}
