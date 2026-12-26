import Foundation

/// Buffers `mahcode://pair...` links until the page has registered its
/// listener (signalled by the page draining the queue), then pushes new links
/// straight to the page. A page (re)load resets readiness so nothing is lost.
final class DeepLinkQueue {
    /// Most links ever buffered; older ones are dropped first.
    static let capacity = 8

    private var pending: [String] = []
    private var ready = false
    /// Delivers one link to a ready page; set by the window controller.
    var deliver: ((String) -> Void)?

    /// Accepts a URL from LaunchServices; ignores anything but pairing links.
    @discardableResult
    func receive(_ url: URL) -> Bool {
        guard BridgeRequest.isPairingURL(url) else { return false }
        let link = url.absoluteString
        if ready, let deliver {
            deliver(link)
        } else {
            enqueue(link)
        }
        return true
    }

    /// Called by the page once it listens: returns buffered links, marks ready.
    func drain() -> [String] {
        ready = true
        defer { pending.removeAll() }
        return pending
    }

    /// The page is navigating away/reloading; buffer until it drains again.
    func pageWillLoad() {
        ready = false
    }

    /// A push failed (page gone mid-delivery): keep the link for the next drain.
    func requeue(_ link: String) {
        ready = false
        enqueue(link)
    }

    private func enqueue(_ link: String) {
        pending.append(link)
        if pending.count > Self.capacity { pending.removeFirst(pending.count - Self.capacity) }
    }
}
