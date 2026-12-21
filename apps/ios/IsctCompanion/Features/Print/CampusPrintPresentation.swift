import SwiftUI

/// Owns the print sheet independently of the reader or picker that opened it.
struct CampusPrintPresentation: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(InboxModel.self) private var inbox
    @Environment(\.scenePhase) private var phase
    @State private var request: CampusPrintRequest?
    private var run: CampusPrintRun { .shared }

    /// A handed-over file opens even while another print is sending: the
    /// sheet shows that send first, then the new file, as on Android. Only
    /// a finished print's result, shown as an alert, goes first.
    private var canReceive: Bool {
        if case .ended = run.state { return false }
        return phase == .active && model.status == .ready && request == nil && inbox.transfer == nil
    }

    private var receipt: (id: UInt64, title: String, message: String)? {
        guard request == nil, case let .ended(id, title, report) = run.state else { return nil }
        return (id, title, CampusPrintRun.text(report.message))
    }

    func body(content: Content) -> some View {
        content
            .environment(\.openCampusPrint) { request = $0 }
            .sheet(item: $request, onDismiss: takeNext) { CampusPrintScreen(request: $0) }
            .alert(receipt?.title ?? "", isPresented: Binding(get: { receipt != nil }, set: { _ in }),
                   presenting: receipt) { result in
                Button(t("common.done"), role: .cancel) { run.acknowledge(model, id: result.id) }
            } message: { result in
                Text(result.message)
            }
            .onChange(of: canReceive, initial: true) { _, ready in
                if ready { takeNext() }
            }
            .onReceive(NotificationCenter.default.publisher(for: CampusPrintRequest.handedOver)) { _ in
                takeNext()
            }
    }

    private func takeNext() {
        if canReceive { request = CampusPrintRequest.shared() }
    }
}
