import Foundation

extension Operation {
    /// Swift task cancellation detaches this waiter and throws `CancellationError`.
    /// Detaching never aborts work already admitted by Core, including commits.
    public func value() async throws -> OperationResult {
        try Task.checkCancellation()
        return try await withTaskCancellationHandler {
            do {
                let result = try await self.awaitResult()
                try Task.checkCancellation()
                return result
            } catch {
                if Task.isCancelled {
                    throw CancellationError()
                }
                throw error
            }
        } onCancel: {
            try? self.detach()
        }
    }
}

extension Session {
    /// The owning task unregisters its deadline immediately when cancelled.
    public func awaitDeadline(_ deadline: Deadline, foregroundOnly: Bool = true) async -> Bool {
        guard !Task.isCancelled, let subscription = try? subscribeDeadline(deadline: deadline, foregroundOnly: foregroundOnly) else { return false }
        return await withTaskCancellationHandler {
            guard case .due? = try? await subscription.next() else { return false }
            return !Task.isCancelled
        } onCancel: { try? subscription.unsubscribe() }
    }
}
