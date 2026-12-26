import Foundation

/// A validated message from the page to the native `mahcodeMac` bridge.
/// Pure parsing/validation, independent of WebKit, so it is unit testable.
enum BridgeRequest: Equatable {
    case storageGet(key: String)
    case storageSet(key: String, value: String)
    case storageRemove(key: String)
    case openExternal(URL)
    /// Returns (and clears) pairing links received before the page listened.
    case drainLinks

    static let keyPrefix = "mahcode."
    static let maxKeyLength = 256
    static let maxValueLength = 64 * 1024

    enum ParseError: Error, Equatable, CustomStringConvertible {
        case malformed
        case unknownOp(String)
        case invalidKey
        case invalidValue
        case invalidURL

        var description: String {
            switch self {
            case .malformed: return "malformed bridge message"
            case let .unknownOp(op): return "unknown bridge op: \(op)"
            case .invalidKey: return "invalid storage key"
            case .invalidValue: return "invalid storage value"
            case .invalidURL: return "only http(s) URLs can be opened"
            }
        }
    }

    static func parse(_ body: Any) -> Result<BridgeRequest, ParseError> {
        guard let dict = body as? [String: Any], let op = dict["op"] as? String else { return .failure(.malformed) }
        switch op {
        case "storage.get":
            return key(dict).map { .storageGet(key: $0) }
        case "storage.remove":
            return key(dict).map { .storageRemove(key: $0) }
        case "storage.set":
            guard let value = dict["value"] as? String, value.utf8.count <= maxValueLength else { return .failure(.invalidValue) }
            return key(dict).map { .storageSet(key: $0, value: value) }
        case "openExternal":
            guard let raw = dict["url"] as? String, let url = externalURL(raw) else { return .failure(.invalidURL) }
            return .success(.openExternal(url))
        case "links.drain":
            return .success(.drainLinks)
        default:
            return .failure(.unknownOp(op))
        }
    }

    private static func key(_ dict: [String: Any]) -> Result<String, ParseError> {
        guard let key = dict["key"] as? String,
              key.hasPrefix(keyPrefix),
              key.count <= maxKeyLength,
              key.unicodeScalars.allSatisfy({ $0.value > 0x20 && $0.value < 0x7f })
        else { return .failure(.invalidKey) }
        return .success(key)
    }

    /// Absolute http(s) URL with a host, or nil.
    static func externalURL(_ raw: String) -> URL? {
        guard let url = URL(string: raw.trimmingCharacters(in: .whitespaces)),
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = url.host, !host.isEmpty
        else { return nil }
        return url
    }

    private static let safeExternalSchemes: Set<String> = [
        "mailto", "tel", "sms", "facetime", "facetime-audio",
    ]

    /// External URLs safe to hand off to NSWorkspace from navigation/window
    /// delegates: http(s) with a host, or safe communication schemes.
    static func openableExternalURL(_ raw: String) -> URL? {
        if let http = externalURL(raw) { return http }
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        guard let url = URL(string: trimmed),
              let scheme = url.scheme?.lowercased(),
              safeExternalSchemes.contains(scheme),
              !trimmed.dropFirst(scheme.count + 1).isEmpty
        else { return nil }
        return url
    }

    /// True for deep links the page handles (`mahcode://pair...`).
    static func isPairingURL(_ url: URL) -> Bool {
        let raw = url.absoluteString
        guard raw.lowercased().hasPrefix("mahcode://pair") else { return false }
        let rest = raw.dropFirst("mahcode://pair".count)
        return rest.isEmpty || rest.first == "/" || rest.first == "?"
    }
}
