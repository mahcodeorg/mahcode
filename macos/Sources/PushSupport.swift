import Foundation

/// The parts of push notifications that need no AppKit, so they are unit
/// testable: the entitlement's value, a notification's fields and the queue
/// of what the page has not heard yet.
enum PushSupport {
    static let entitlement = "com.apple.developer.aps-environment"
    static let maxFieldLength = 128

    /// The daemon's name for the APNs environment the app is signed for, or nil
    /// when the signature carries no (known) push entitlement.
    static func environment(entitlementValue: Any?) -> String? {
        switch entitlementValue as? String {
        case "production": return "production"
        case "development": return "sandbox"
        default: return nil
        }
    }

    static func hexToken(_ data: Data) -> String {
        data.map { String(format: "%02x", $0) }.joined()
    }

    /// The custom fields of a notification; anything else in it is dropped.
    static func fields(_ userInfo: [AnyHashable: Any]) -> [String: String] {
        var fields: [String: String] = [:]
        for key in ["session_id", "kind", "machine_id"] {
            if let value = userInfo[key] as? String, value.utf8.count <= maxFieldLength {
                fields[key] = value
            }
        }
        return fields
    }

    /// No banner for the session the person is looking at.
    static func showsBanner(sessionId: String?, openSession: String?, appActive: Bool, windowVisible: Bool) -> Bool {
        guard appActive, windowVisible, let open = openSession, let session = sessionId else { return true }
        return open.caseInsensitiveCompare(session) != .orderedSame
    }
}

enum PushEvent: Equatable {
    case token(String)
    case error(String)
    case tap([String: String])

    /// Window event the page listens for.
    var name: String {
        switch self {
        case .token: return "mahcode:push-token"
        case .error: return "mahcode:push-error"
        case .tap: return "mahcode:push-tap"
        }
    }

    var detail: Any {
        switch self {
        case let .token(value), let .error(value): return value
        case let .tap(fields): return fields
        }
    }
}

/// Like `DeepLinkQueue`: buffers until the page drains, then delivers. A tap
/// that started the app waits here.
final class PushQueue {
    /// Most taps ever buffered; older ones are dropped first.
    static let capacity = 8

    private var token: String?
    private var error: String?
    private var taps: [[String: String]] = []
    private var ready = false
    /// Delivers one event to a ready page; set by the window controller.
    var deliver: ((PushEvent) -> Void)?

    func receive(_ event: PushEvent) {
        if ready, let deliver {
            deliver(event)
        } else {
            keep(event)
        }
    }

    /// Called by the page once it listens: returns what is buffered, marks ready.
    func drain() -> [String: Any] {
        ready = true
        var reply: [String: Any] = ["taps": taps]
        if let token { reply["token"] = token }
        if let error { reply["error"] = error }
        token = nil
        error = nil
        taps = []
        return reply
    }

    /// The page is navigating away/reloading; buffer until it drains again.
    func pageWillLoad() {
        ready = false
    }

    /// A delivery failed (page gone): keep the event for the next drain.
    func requeue(_ event: PushEvent) {
        ready = false
        keep(event)
    }

    private func keep(_ event: PushEvent) {
        switch event {
        case let .token(value):
            token = value
            error = nil
        case let .error(message):
            error = message
        case let .tap(fields):
            taps.append(fields)
            if taps.count > Self.capacity { taps.removeFirst(taps.count - Self.capacity) }
        }
    }
}
