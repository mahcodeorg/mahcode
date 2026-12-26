import Foundation

// Plain-executable test harness (Command Line Tools ship no XCTest runner).
// Built and run by `scripts/macos-app.sh --test` together with the pure
// sources: WebAssets, BridgeRequest, DeepLinkQueue, Keychain.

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

print("\(passed) passed, \(failures) failed")
exit(failures == 0 ? 0 : 1)
