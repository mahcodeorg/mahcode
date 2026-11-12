import Foundation
import Security

/// Generic-password Keychain store for tokens and relay secrets.
///
/// Items use service `dev.mahcode.app`, one account per key, and are only
/// accessible after first unlock on this device. The data-protection keychain
/// is preferred; an ad-hoc signed build has no keychain-access-group
/// entitlement, so it falls back to the login (file-based) keychain, where the
/// item ACL trusts this app's code signature.
final class Keychain {
    static let defaultService = "dev.mahcode.app"

    enum Failure: Error, CustomStringConvertible {
        case status(OSStatus)
        var description: String {
            if case let .status(code) = self {
                let message = SecCopyErrorMessageString(code, nil) as String? ?? "unknown"
                return "keychain error \(code): \(message)"
            }
            return "keychain error"
        }
    }

    private let service: String
    private var dataProtection: Bool?
    private let lock = NSLock()

    init(service: String = Keychain.defaultService) {
        self.service = service
    }

    func get(_ key: String) throws -> String? {
        try withMode { useDP in
            var query = baseQuery(key, useDP)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            if status == errSecItemNotFound { return nil }
            guard status == errSecSuccess else { throw Failure.status(status) }
            guard let data = result as? Data else { return nil }
            return String(data: data, encoding: .utf8)
        }
    }

    func set(_ key: String, _ value: String) throws {
        try withMode { useDP in
            let data = Data(value.utf8)
            let update = [kSecValueData as String: data] as CFDictionary
            var status = SecItemUpdate(baseQuery(key, useDP) as CFDictionary, update)
            if status == errSecItemNotFound {
                var add = baseQuery(key, useDP)
                add[kSecValueData as String] = data
                add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
                add[kSecAttrLabel as String] = "mahcode (\(key))"
                status = SecItemAdd(add as CFDictionary, nil)
            }
            guard status == errSecSuccess else { throw Failure.status(status) }
        }
    }

    func remove(_ key: String) throws {
        try withMode { useDP in
            let status = SecItemDelete(baseQuery(key, useDP) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure.status(status) }
        }
    }

    private func baseQuery(_ key: String, _ useDP: Bool) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
        if useDP { query[kSecUseDataProtectionKeychain as String] = true }
        return query
    }

    /// Runs `body` against the keychain chosen by a one-time probe.
    private func withMode<T>(_ body: (Bool) throws -> T) throws -> T {
        lock.lock()
        defer { lock.unlock() }
        let mode = dataProtection ?? probeDataProtection()
        dataProtection = mode
        return try body(mode)
    }

    /// Reads succeed (as "not found") without the entitlement, so only a
    /// write tells whether the data-protection keychain is usable.
    private func probeDataProtection() -> Bool {
        var probe = baseQuery("mahcode.__probe__", true)
        probe[kSecValueData as String] = Data()
        probe[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(probe as CFDictionary, nil)
        guard status == errSecSuccess || status == errSecDuplicateItem else { return false }
        SecItemDelete(baseQuery("mahcode.__probe__", true) as CFDictionary)
        return true
    }
}
