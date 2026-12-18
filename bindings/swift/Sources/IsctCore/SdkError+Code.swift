extension SdkError {
    /// A failure this shell raises into Core. `detail` is for the log only;
    /// the person sees the copy of `code`.
    public init(_ code: ErrorCode, _ detail: String) {
        self = .Failed(failure: CoreFailure(code: code, params: [:], detail: detail))
    }

    /// What a call on a closed session ends with.
    public static var closed: SdkError { SdkError(.stopped, "The session is closed.") }

    public var failure: CoreFailure {
        switch self {
        case let .Failed(failure): failure
        }
    }

    public var code: ErrorCode { failure.code }
}

extension Error {
    /// The code of an SDK failure; nil for an error of another kind.
    public var sdkCode: ErrorCode? { (self as? SdkError)?.code }
}
