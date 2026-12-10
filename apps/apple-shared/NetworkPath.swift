import Network

extension NWPathMonitor {
    func observeChanges(_ receive: @escaping @Sendable (NWPath) -> Void) {
        pathUpdateHandler = receive
        start(queue: .global(qos: .utility))
    }
}
