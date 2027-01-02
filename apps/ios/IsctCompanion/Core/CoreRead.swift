import IsctCore
import Observation
import SwiftUI

/// One of Core's answers as a screen shows it: loading, a value or a failure.
/// The value stays while it is read again and after a read that failed, so a
/// page can show both what it had and why it is not newer.
@MainActor @Observable
final class CoreRead<Value: Sendable> {
    private(set) var value: Value?
    /// Why the last read failed, in words to show.
    private(set) var failure: String?
    private(set) var attempt = 0
    @ObservationIgnored private var subject: AnyHashable?

    var loading: Bool { value == nil && failure == nil }

    func readAgain() {
        failure = nil
        attempt += 1
    }

    fileprivate func load(_ subject: AnyHashable, _ read: () async throws -> Value) async {
        if self.subject != subject {
            self.subject = subject
            value = nil
            failure = nil
        }
        do {
            let answer = try await read()
            // The screen asks for something else by now.
            guard !Task.isCancelled else { return }
            value = answer
            failure = nil
        } catch {
            guard !Task.isCancelled, !(error is CancellationError) else { return }
            failure = AppModel.describe(error)
        }
    }
}

extension View {
    /// Keeps `read` current for as long as this view is shown, asking again
    /// whenever a commit may have changed the answer. `subject` is everything
    /// `ask` asks about: another subject starts from nothing, and the answer
    /// to the former one is dropped. A change of `follows` alone asks again and
    /// keeps the value meanwhile, as results do while more of a search is
    /// typed. Nothing is read until `enabled`.
    func reading<Value: Sendable>(
        _ read: CoreRead<Value>, of subject: AnyHashable = 0, follows: AnyHashable = 0, enabled: Bool = true,
        _ ask: @escaping @MainActor (AppModel) async throws -> Value
    ) -> some View {
        modifier(Reading(read: read, subject: subject, follows: follows, enabled: enabled, ask: ask))
    }
}

private struct Reading<Value: Sendable>: ViewModifier {
    let read: CoreRead<Value>
    let subject: AnyHashable
    let follows: AnyHashable
    let enabled: Bool
    let ask: @MainActor (AppModel) async throws -> Value
    @Environment(AppModel.self) private var model

    private struct Key: Equatable {
        let subject, follows: AnyHashable
        let enabled: Bool
        let revision, attempt: Int
    }

    func body(content: Content) -> some View {
        content.task(id: Key(
            subject: subject, follows: follows, enabled: enabled,
            revision: model.contentRevision, attempt: read.attempt)
        ) {
            guard enabled else { return }
            await read.load(subject) { try await ask(model) }
        }
    }
}

/// Why part of a page could not be read, with Retry (slotledger
/// `approach/loading-skeleton`). Nothing while the read went well.
struct ReadFailure<Value: Sendable>: View {
    let read: CoreRead<Value>

    init(_ read: CoreRead<Value>) { self.read = read }

    var body: some View {
        if let reason = read.failure {
            ProblemBanner(text: reason, retry: read.readAgain)
        }
    }
}
