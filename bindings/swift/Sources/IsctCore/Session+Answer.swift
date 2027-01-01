import Foundation

extension Session {
    /// What Core answers to `call`, for as long as the calling task wants it:
    /// cancelling the task ends the wait with `CancellationError`, which the
    /// generated methods do not hear of themselves. Core finishes what it
    /// admitted either way. Kotlin's own cancellation needs no such helper.
    @discardableResult
    public func answer<Value: Sendable>(
        _ call: @escaping @MainActor @Sendable (Session) async throws -> Value
    ) async throws -> Value {
        try Task.checkCancellation()
        let wait = Wait<Value>()
        Task { @MainActor in
            do {
                wait.end(.success(try await call(self)))
            } catch {
                wait.end(.failure(error))
            }
        }
        let value = try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { wait.begin($0) }
        } onCancel: {
            wait.end(.failure(CancellationError()))
        }
        try Task.checkCancellation()
        return value
    }
}

/// One wait, ended once: by the answer or by the cancellation, whichever comes
/// first, before or after the wait begins.
private final class Wait<Value: Sendable>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Value, any Error>?
    private var result: Result<Value, any Error>?

    func begin(_ continuation: CheckedContinuation<Value, any Error>) {
        lock.lock()
        let result = self.result
        if result == nil { self.continuation = continuation }
        lock.unlock()
        if let result { continuation.resume(with: result) }
    }

    func end(_ result: Result<Value, any Error>) {
        lock.lock()
        let first = self.result == nil
        if first { self.result = result }
        let continuation = first ? self.continuation : nil
        self.continuation = nil
        lock.unlock()
        continuation?.resume(with: result)
    }
}
