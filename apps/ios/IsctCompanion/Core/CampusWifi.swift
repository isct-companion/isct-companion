import Network

enum CampusWifi {
    /// Also sees Wi-Fi when cellular carries the default route before sign-in.
    static func interfaceName() async -> String? {
        let monitor = NWPathMonitor(requiredInterfaceType: .wifi)
        return await withCheckedContinuation { reply in
            monitor.pathUpdateHandler = { path in
                monitor.pathUpdateHandler = nil
                monitor.cancel()
                reply.resume(returning: path.availableInterfaces.first { $0.type == .wifi }?.name)
            }
            monitor.start(queue: DispatchQueue(label: "campus-wifi-interface"))
        }
    }
}
