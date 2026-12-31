import AppKit
import WebKit

/// `window.webkit.messageHandlers.mahcodeMac.postMessage({op, ...})` handler.
/// Exposes Keychain storage, opening http(s) links in the default browser,
/// draining buffered pairing deep links and push notifications. Only the app's own main frame
/// (`mahcode-app://app`) may call it.
final class Bridge: NSObject, WKScriptMessageHandlerWithReply {
    static let name = "mahcodeMac"

    private let keychain: Keychain
    private let links: DeepLinkQueue
    private let push: PushService
    private let queue = DispatchQueue(label: "dev.mahcode.app.keychain")

    init(keychain: Keychain, links: DeepLinkQueue, push: PushService) {
        self.keychain = keychain
        self.links = links
        self.push = push
    }

    func userContentController(
        _ controller: WKUserContentController,
        didReceive message: WKScriptMessage,
        replyHandler: @escaping (Any?, String?) -> Void
    ) {
        let origin = message.frameInfo.securityOrigin
        guard message.frameInfo.isMainFrame,
              origin.protocol == WebAssets.scheme,
              origin.host == WebAssets.host
        else {
            replyHandler(nil, "bridge not available for this frame")
            return
        }
        let request: BridgeRequest
        switch BridgeRequest.parse(message.body) {
        case let .success(parsed): request = parsed
        case let .failure(error):
            replyHandler(nil, error.description)
            return
        }
        switch request {
        case let .openExternal(url):
            NSWorkspace.shared.open(url)
            replyHandler(true, nil)
        case .drainLinks:
            replyHandler(links.drain(), nil)
        case .pushInfo:
            replyHandler(push.info(), nil)
        case .pushPermission:
            push.permission { replyHandler($0, nil) }
        case .pushRequestPermission:
            push.requestPermission { replyHandler($0, nil) }
        case .pushRegister:
            push.register()
            replyHandler(true, nil)
        case .pushUnregister:
            push.unregister()
            replyHandler(true, nil)
        case let .pushSetOpenSession(sessionId):
            push.openSession = sessionId
            replyHandler(true, nil)
        case .drainPush:
            replyHandler(push.queue.drain(), nil)
        case .storageGet, .storageSet, .storageRemove:
            // Keychain calls can block (e.g. an access prompt); keep them off main.
            queue.async { [keychain] in
                let outcome: (Any?, String?)
                do {
                    outcome = try Self.perform(request, keychain)
                } catch {
                    outcome = (nil, String(describing: error))
                }
                DispatchQueue.main.async { replyHandler(outcome.0, outcome.1) }
            }
        }
    }

    private static func perform(_ request: BridgeRequest, _ keychain: Keychain) throws -> (Any?, String?) {
        switch request {
        case let .storageGet(key):
            return (try keychain.get(key) ?? NSNull(), nil)
        case let .storageSet(key, value):
            try keychain.set(key, value)
            return (true, nil)
        case let .storageRemove(key):
            try keychain.remove(key)
            return (true, nil)
        default:
            return (nil, "unsupported")
        }
    }
}
