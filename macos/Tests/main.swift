import AppKit

// Plain-executable test harness (Command Line Tools ship no XCTest runner).
// Built and run by `scripts/macos-app.sh --test` together with the pure
// sources: WebAssets, BridgeRequest, DeepLinkQueue, PushSupport, WindowFocus,
// Keychain.

var failures = 0
var passed = 0

func check(_ condition: @autoclosure () -> Bool, _ name: String, line: Int = #line) {
    if condition() {
        passed += 1
    } else {
        failures += 1
        print("FAIL [line \(line)]: \(name)")
    }
}

// MARK: WebAssets

let root = FileManager.default.temporaryDirectory.appendingPathComponent("mahcode-web-\(UUID().uuidString)")
try FileManager.default.createDirectory(at: root.appendingPathComponent("assets"), withIntermediateDirectories: true)
try Data("<html></html>".utf8).write(to: root.appendingPathComponent("index.html"))
try Data("console.log(1)".utf8).write(to: root.appendingPathComponent("assets/app.js"))
try Data("secret".utf8).write(to: root.deletingLastPathComponent().appendingPathComponent("outside-\(root.lastPathComponent).txt"))
defer { try? FileManager.default.removeItem(at: root) }

let assets = WebAssets(root: root)
func resolved(_ raw: String) -> WebAssets.Resolution { assets.resolve(URL(string: raw)!) }
func mime(_ resolution: WebAssets.Resolution) -> String? {
    if case let .file(_, mime) = resolution { return mime }
    return nil
}
func file(_ resolution: WebAssets.Resolution) -> String? {
    if case let .file(url, _) = resolution { return url.lastPathComponent }
    return nil
}

check(file(resolved("mahcode-app://app/")) == "index.html", "root serves index.html")
check(mime(resolved("mahcode-app://app/index.html"))?.hasPrefix("text/html") == true, "html mime")
check(mime(resolved("mahcode-app://app/assets/app.js"))?.hasPrefix("text/javascript") == true, "js mime")
check(file(resolved("mahcode-app://app/settings/servers")) == "index.html", "SPA fallback for extension-less paths")
check(resolved("mahcode-app://app/assets/missing.js") == .notFound, "missing asset is 404")
check(resolved("mahcode-app://app/../outside-\(root.lastPathComponent).txt") == .forbidden
    || resolved("mahcode-app://app/../outside-\(root.lastPathComponent).txt") == .notFound, "dot-dot is not served")
check(resolved("mahcode-app://app/assets/%2e%2e/%2e%2e/outside-\(root.lastPathComponent).txt") == .forbidden, "encoded dot-dot forbidden")
check(resolved("mahcode-app://app/assets/..%2f..%2fetc%2fpasswd") == .forbidden, "encoded slash traversal forbidden")
check(resolved("mahcode-app://evil/index.html") == .forbidden, "other host forbidden")
check(resolved("https://app/index.html") == .forbidden, "other scheme forbidden")
check(WebAssets.mimeType(for: "woff2") == "font/woff2", "woff2 mime")
check(WebAssets.mimeType(for: "unknown") == "application/octet-stream", "default mime")

// MARK: BridgeRequest

check(BridgeRequest.parse(["op": "storage.get", "key": "mahcode.token.v1.a"]) == .success(.storageGet(key: "mahcode.token.v1.a")), "get parses")
check(BridgeRequest.parse(["op": "storage.set", "key": "mahcode.relay.v1.a", "value": "v"]) == .success(.storageSet(key: "mahcode.relay.v1.a", value: "v")), "set parses")
check(BridgeRequest.parse(["op": "storage.remove", "key": "mahcode.x"]) == .success(.storageRemove(key: "mahcode.x")), "remove parses")
check(BridgeRequest.parse(["op": "storage.get", "key": "other.key"]) == .failure(.invalidKey), "foreign key prefix rejected")
check(BridgeRequest.parse(["op": "storage.get", "key": "mahcode.a b"]) == .failure(.invalidKey), "whitespace key rejected")
check(BridgeRequest.parse(["op": "storage.set", "key": "mahcode.a"]) == .failure(.invalidValue), "set without value rejected")
check(BridgeRequest.parse(["op": "storage.set", "key": "mahcode.a", "value": String(repeating: "x", count: 70_000)]) == .failure(.invalidValue), "oversized value rejected")
check(BridgeRequest.parse(["op": "openExternal", "url": "https://example.com/x"]) == .success(.openExternal(URL(string: "https://example.com/x")!)), "https opens")
check(BridgeRequest.parse(["op": "openExternal", "url": "file:///etc/passwd"]) == .failure(.invalidURL), "file URL rejected")
check(BridgeRequest.parse(["op": "openExternal", "url": "javascript:alert(1)"]) == .failure(.invalidURL), "javascript URL rejected")
check(BridgeRequest.parse(["op": "openExternal", "url": "mahcode://pair?x"]) == .failure(.invalidURL), "custom scheme rejected")
check(BridgeRequest.parse(["op": "links.drain"]) == .success(.drainLinks), "drain parses")
check(BridgeRequest.parse(["op": "eval"]) == .failure(.unknownOp("eval")), "unknown op rejected")
check(BridgeRequest.parse("nope") == .failure(.malformed), "non-object rejected")

check(BridgeRequest.isPairingURL(URL(string: "mahcode://pair?relay=x")!), "pair link accepted")
check(BridgeRequest.isPairingURL(URL(string: "MAHCODE://pair/")!), "pair link case-insensitive")
check(!BridgeRequest.isPairingURL(URL(string: "mahcode://pairing")!), "pairing prefix lookalike rejected")
check(!BridgeRequest.isPairingURL(URL(string: "mahcode://open?x")!), "other mahcode link rejected")

check(BridgeRequest.openableExternalURL("https://example.com/x")?.absoluteString == "https://example.com/x", "openable https")
check(BridgeRequest.openableExternalURL("mailto:user@example.com")?.scheme == "mailto", "openable mailto")
check(BridgeRequest.openableExternalURL("tel:+1234567890")?.scheme == "tel", "openable tel")
check(BridgeRequest.openableExternalURL("mailto:") == nil, "empty mailto rejected")
check(BridgeRequest.openableExternalURL("file:///etc/passwd") == nil, "openable file rejected")
check(BridgeRequest.openableExternalURL("javascript:alert(1)") == nil, "openable javascript rejected")
check(BridgeRequest.openableExternalURL("mahcode://pair?x") == nil, "openable custom scheme rejected")

// MARK: DeepLinkQueue

let queue = DeepLinkQueue()
var delivered: [String] = []
queue.deliver = { delivered.append($0) }
check(queue.receive(URL(string: "mahcode://pair?a=1")!), "buffers before ready")
check(!queue.receive(URL(string: "mahcode://other")!), "ignores non-pair links")
check(delivered.isEmpty, "nothing pushed before drain")
check(queue.drain() == ["mahcode://pair?a=1"], "drain returns buffered")
check(queue.drain().isEmpty, "drain clears")
queue.receive(URL(string: "mahcode://pair?b=2")!)
check(delivered == ["mahcode://pair?b=2"], "pushes when ready")
queue.pageWillLoad()
queue.receive(URL(string: "mahcode://pair?c=3")!)
check(delivered.count == 1, "buffers again after reload")
check(queue.drain() == ["mahcode://pair?c=3"], "drain after reload")
queue.pageWillLoad()
for index in 0..<20 { queue.receive(URL(string: "mahcode://pair?n=\(index)")!) }
check(queue.drain().count == DeepLinkQueue.capacity, "buffer is bounded")

for index in 0..<20 { queue.requeue("mahcode://pair?r=\(index)") }
let requeued = queue.drain()
check(requeued.count == DeepLinkQueue.capacity, "requeue is bounded by capacity")
check(requeued.first == "mahcode://pair?r=\(20 - DeepLinkQueue.capacity)" && requeued.last == "mahcode://pair?r=19", "requeue keeps newest links")

// MARK: Push bridge calls

check(BridgeRequest.parse(["op": "push.info"]) == .success(.pushInfo), "push.info parses")
check(BridgeRequest.parse(["op": "push.permission"]) == .success(.pushPermission), "push.permission parses")
check(BridgeRequest.parse(["op": "push.requestPermission"]) == .success(.pushRequestPermission), "push.requestPermission parses")
check(BridgeRequest.parse(["op": "push.register"]) == .success(.pushRegister), "push.register parses")
check(BridgeRequest.parse(["op": "push.unregister"]) == .success(.pushUnregister), "push.unregister parses")
check(BridgeRequest.parse(["op": "push.drain"]) == .success(.drainPush), "push.drain parses")
let sessionId = "0b9e2a52-6a77-4f7e-9a57-2f7f0c1d9a11"
check(BridgeRequest.parse(["op": "push.setOpenSession", "sessionId": sessionId]) == .success(.pushSetOpenSession(sessionId: sessionId)), "open session parses")
check(BridgeRequest.parse(["op": "push.setOpenSession", "sessionId": NSNull()]) == .success(.pushSetOpenSession(sessionId: nil)), "no open session parses")
check(BridgeRequest.parse(["op": "push.setOpenSession"]) == .success(.pushSetOpenSession(sessionId: nil)), "absent session parses")
check(BridgeRequest.parse(["op": "push.setOpenSession", "sessionId": "x'); alert(1)"]) == .failure(.invalidSession), "junk session rejected")
check(BridgeRequest.parse(["op": "push.setOpenSession", "sessionId": 7]) == .failure(.invalidSession), "numeric session rejected")

// MARK: Push environment, token and fields

check(PushSupport.environment(entitlementValue: "production") == "production", "production entitlement")
check(PushSupport.environment(entitlementValue: "development") == "sandbox", "development is the sandbox")
check(PushSupport.environment(entitlementValue: nil) == nil, "no entitlement, no push")
check(PushSupport.environment(entitlementValue: "beta") == nil, "unknown value, no push")
check(PushSupport.environment(entitlementValue: true) == nil, "non-string value, no push")
check(PushSupport.hexToken(Data([0x00, 0x0f, 0xa0, 0xff])) == "000fa0ff", "token as hex")
check(
    PushSupport.fields(["session_id": "s", "kind": "test", "machine_id": "m", "aps": ["alert": "x"], "other": "y"])
        == ["session_id": "s", "kind": "test", "machine_id": "m"], "only the custom fields")
check(PushSupport.fields(["session_id": 1, "machine_id": String(repeating: "m", count: 200)]).isEmpty, "bad fields dropped")
check(!PushSupport.showsBanner(sessionId: "AB", openSession: "ab", appActive: true, windowVisible: true), "no banner for the session on screen")
check(PushSupport.showsBanner(sessionId: "ab", openSession: "ab", appActive: false, windowVisible: true), "banner while another app is in front")
check(PushSupport.showsBanner(sessionId: "ab", openSession: "ab", appActive: true, windowVisible: false), "banner with the window closed")
check(PushSupport.showsBanner(sessionId: "cd", openSession: "ab", appActive: true, windowVisible: true), "banner for another session")
check(PushSupport.showsBanner(sessionId: nil, openSession: nil, appActive: true, windowVisible: true), "banner without a session")

// MARK: PushQueue

let pushQueue = PushQueue()
var events: [PushEvent] = []
pushQueue.deliver = { events.append($0) }
pushQueue.receive(.tap(["session_id": "cold"]))
pushQueue.receive(.error("old"))
pushQueue.receive(.token("t1"))
check(events.isEmpty, "nothing delivered before the page drains")
var drained = pushQueue.drain()
check(drained["taps"] as? [[String: String]] == [["session_id": "cold"]], "a tap that started the app is kept")
check(drained["token"] as? String == "t1" && drained["error"] == nil, "a token clears an earlier error")
drained = pushQueue.drain()
check((drained["taps"] as? [[String: String]])?.isEmpty == true && drained["token"] == nil, "drain clears")
pushQueue.receive(.token("t2"))
check(events == [.token("t2")], "delivers when ready")
pushQueue.pageWillLoad()
pushQueue.receive(.error("offline"))
check(events.count == 1 && pushQueue.drain()["error"] as? String == "offline", "buffers again after reload")
pushQueue.requeue(.tap(["session_id": "again"]))
pushQueue.receive(.tap(["session_id": "after"]))
check(events.count == 1, "a failed delivery stops delivering")
check((pushQueue.drain()["taps"] as? [[String: String]])?.count == 2, "requeued tap is returned")
pushQueue.pageWillLoad()
for index in 0..<20 { pushQueue.receive(.tap(["session_id": "\(index)"])) }
let kept = pushQueue.drain()["taps"] as? [[String: String]] ?? []
check(kept.count == PushQueue.capacity && kept.last == ["session_id": "19"], "taps are bounded, newest kept")

// MARK: WindowFocus (a window that is never shown)

final class FocusableView: NSView {
    override var acceptsFirstResponder: Bool { true }
}

_ = NSApplication.shared
let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled], backing: .buffered, defer: true)
window.isReleasedWhenClosed = false
let page = FocusableView(frame: window.contentLayoutRect)
window.contentView = page
check(window.firstResponder === window, "a window starts as its own first responder")
WindowFocus.give(to: page, in: window)
check(window.firstResponder === page, "the page gets the keyboard")
let field = FocusableView(frame: .zero)
page.addSubview(field)
window.makeFirstResponder(field)
WindowFocus.give(to: page, in: window)
check(window.firstResponder === field, "what already has the keyboard keeps it")

// MARK: Keychain (real login keychain, isolated test service)

let keychain = Keychain(service: "dev.mahcode.app.tests.\(UUID().uuidString)")
do {
    let missing = try keychain.get("mahcode.k")
    check(missing == nil, "missing key is nil")
    try keychain.set("mahcode.k", "one")
    let first = try keychain.get("mahcode.k")
    check(first == "one", "set then get")
    try keychain.set("mahcode.k", "two")
    let second = try keychain.get("mahcode.k")
    check(second == "two", "set overwrites")
    try keychain.remove("mahcode.k")
    let removed = try keychain.get("mahcode.k")
    check(removed == nil, "remove deletes")
    try keychain.remove("mahcode.k")
    passed += 1
} catch {
    failures += 1
    print("FAIL: keychain threw \(error)")
}

// MARK: Keychain migration + per-launch memo

let suiteName = "dev.mahcode.app.tests.\(UUID().uuidString)"
let testDefaults = UserDefaults(suiteName: suiteName)!
defer { testDefaults.removePersistentDomain(forName: suiteName) }
let migrationService = "dev.mahcode.app.tests.\(UUID().uuidString)"
do {
    let writer = Keychain(service: migrationService, defaults: UserDefaults(suiteName: suiteName + ".writer")!, identity: "old")
    try writer.set("mahcode.m", "secret-value")

    let launch1 = Keychain(service: migrationService, defaults: testDefaults, identity: "id-A")
    check((try? launch1.get("mahcode.m")) == "secret-value", "value readable before migration")
    check(launch1.migrations == 1, "first read under a new identity re-creates the item")
    let map = testDefaults.dictionary(forKey: Keychain.migratedKey) as? [String: String]
    check(map?["\(migrationService)/mahcode.m"] == "id-A", "migration recorded per identity")
    check((try? launch1.get("mahcode.m")) == "secret-value", "memoised read")
    check(launch1.migrations == 1, "no second migration in one launch")

    let launch2 = Keychain(service: migrationService, defaults: testDefaults, identity: "id-A")
    check((try? launch2.get("mahcode.m")) == "secret-value", "value survives migration")
    check(launch2.migrations == 0, "same identity does not migrate again")

    let launch3 = Keychain(service: migrationService, defaults: testDefaults, identity: "id-B")
    check((try? launch3.get("mahcode.m")) == "secret-value", "value readable under a new identity")
    check(launch3.migrations == 1, "new identity migrates once")
    try launch3.remove("mahcode.m")
    check((try? launch3.get("mahcode.m")) == .some(nil), "remove clears the memo")
    check(!Keychain.signingFingerprint().isEmpty, "fingerprint is non-empty")
} catch {
    failures += 1
    print("FAIL: keychain migration threw \(error)")
}
UserDefaults().removePersistentDomain(forName: suiteName + ".writer")

// MARK: Keychain after a build gains the entitlement (stand-in keychains)

/// The login and the data-protection keychain; the latter refuses writes without the entitlement.
final class FakeSecItems: SecItems {
    var entitled = false
    var login: [String: Data] = [:]
    var protected: [String: Data] = [:]

    private func isProtected(_ query: [String: Any]) -> Bool { query[kSecUseDataProtectionKeychain as String] as? Bool == true }
    private func account(_ query: [String: Any]) -> String { query[kSecAttrAccount as String] as! String }

    func add(_ attributes: [String: Any]) -> OSStatus {
        let data = attributes[kSecValueData as String] as! Data
        if isProtected(attributes) {
            guard entitled else { return errSecMissingEntitlement }
            guard protected[account(attributes)] == nil else { return errSecDuplicateItem }
            protected[account(attributes)] = data
        } else {
            guard login[account(attributes)] == nil else { return errSecDuplicateItem }
            login[account(attributes)] = data
        }
        return errSecSuccess
    }
    func copy(_ query: [String: Any], _ result: inout CFTypeRef?) -> OSStatus {
        guard let data = (isProtected(query) ? protected : login)[account(query)] else { return errSecItemNotFound }
        result = data as CFData
        return errSecSuccess
    }
    func update(_ query: [String: Any], _ attributes: [String: Any]) -> OSStatus {
        let data = attributes[kSecValueData as String] as! Data
        if isProtected(query) {
            guard protected[account(query)] != nil else { return errSecItemNotFound }
            protected[account(query)] = data
        } else {
            guard login[account(query)] != nil else { return errSecItemNotFound }
            login[account(query)] = data
        }
        return errSecSuccess
    }
    func delete(_ query: [String: Any]) -> OSStatus {
        let removed = isProtected(query)
            ? protected.removeValue(forKey: account(query)) : login.removeValue(forKey: account(query))
        return removed == nil ? errSecItemNotFound : errSecSuccess
    }
}

do {
    let fake = FakeSecItems()
    func app(sandboxed: Bool = false) -> Keychain {
        Keychain(service: "s", defaults: testDefaults, identity: "i", items: fake, readsLoginKeychain: !sandboxed)
    }
    try app().set("mahcode.t", "token")
    try app().set("mahcode.u", "other")
    check(fake.login.count == 2 && fake.protected.isEmpty, "an app without the entitlement uses the login keychain")

    fake.entitled = true
    check((try? app(sandboxed: true).get("mahcode.t")) == .some(nil), "a sandboxed app does not look in the login keychain")
    check((try? app().get("mahcode.t")) == "token", "the token of the version before stays readable")
    check(fake.protected["mahcode.t"] != nil && fake.login["mahcode.t"] != nil, "copied over, the old copy kept")
    try app().set("mahcode.t", "new")
    check(fake.login["mahcode.t"] == nil, "a replaced value leaves no stale copy")
    check((try? app().get("mahcode.t")) == "new", "new value read back")
    try app().remove("mahcode.u")
    check((try? app().get("mahcode.u")) == .some(nil) && fake.login["mahcode.u"] == nil, "a removed token does not come back")
} catch {
    failures += 1
    print("FAIL: keychain move threw \(error)")
}

print("\(passed) passed, \(failures) failed")
exit(failures == 0 ? 0 : 1)
