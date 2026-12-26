import CryptoKit
import Foundation
import Security

/// Generic-password Keychain store for tokens and relay secrets.
///
/// Items use service `dev.mahcode.app`, one account per key, and are only
/// accessible after first unlock on this device. The data-protection keychain
/// is preferred; a build without a keychain-access-group entitlement falls
/// back to the login (file-based) keychain, where the item ACL and partition
/// list trust the app that *created* the item.
///
/// Items created by older (ad-hoc signed) builds do not trust the current
/// signature, so macOS asks for the login password on every launch and
/// "Always Allow" does not stick (it updates the ACL but not the partition
/// list). After the first successful read under a new signing identity the
/// item is therefore deleted and re-added with default access, making this
/// app its creator. Migration is tracked per account in UserDefaults
/// (`keychainMigratedFor`, account -> signing fingerprint) so it runs once
/// per identity/build. Values are cached in memory for the lifetime of the
/// process so each item is read from the keychain at most once per launch.
final class Keychain {
    static let defaultService = "dev.mahcode.app"
    static let migratedKey = "keychainMigratedFor"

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
    private let defaults: UserDefaults
    private let identity: String
    private var dataProtection: Bool?
    private var memo: [String: String?] = [:]
    private let lock = NSLock()
    /// Number of delete + re-add migrations performed (tests).
    private(set) var migrations = 0

    init(service: String = Keychain.defaultService, defaults: UserDefaults = .standard, identity: String? = nil) {
        self.service = service
        self.defaults = defaults
        self.identity = identity ?? Keychain.signingFingerprint()
    }

    func get(_ key: String) throws -> String? {
        try withMode { useDP in
            if let cached = memo[key] { return cached }
            var query = baseQuery(key, useDP)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            if status == errSecItemNotFound {
                memo[key] = .some(nil)
                return nil
            }
            guard status == errSecSuccess else { throw Failure.status(status) }
            guard let data = result as? Data, let value = String(data: data, encoding: .utf8) else { return nil }
            memo[key] = .some(value)
            if !useDP { migrateIfNeeded(key, data) }
            return value
        }
    }

    func set(_ key: String, _ value: String) throws {
        try withMode { useDP in
            let data = Data(value.utf8)
            let update = [kSecValueData as String: data] as CFDictionary
            var status = SecItemUpdate(baseQuery(key, useDP) as CFDictionary, update)
            if status == errSecItemNotFound {
                status = add(key, data, useDP)
                if status == errSecSuccess && !useDP { markMigrated(key) }
            }
            guard status == errSecSuccess else { throw Failure.status(status) }
            memo[key] = .some(value)
        }
    }

    func remove(_ key: String) throws {
        try withMode { useDP in
            let status = SecItemDelete(baseQuery(key, useDP) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw Failure.status(status) }
            memo[key] = .some(nil)
        }
    }

    // MARK: Migration

    private func migrated() -> [String: String] {
        defaults.dictionary(forKey: Keychain.migratedKey) as? [String: String] ?? [:]
    }

    private func migrationKey(_ key: String) -> String { "\(service)/\(key)" }

    private func markMigrated(_ key: String) {
        var map = migrated()
        map[migrationKey(key)] = identity
        defaults.set(map, forKey: Keychain.migratedKey)
    }

    /// Re-create a login-keychain item so the current app becomes its creator
    /// (default access: trusted app = this app, partition = this signature).
    /// Adds the new item before deleting the old one so a failed SecItemAdd
    /// never loses the secret.
    private func migrateIfNeeded(_ key: String, _ data: Data) {
        guard migrated()[migrationKey(key)] != identity else { return }
        let initialAdd = add(key, data, false)
        if initialAdd == errSecSuccess {
            migrations += 1
            markMigrated(key)
            return
        }
        guard initialAdd == errSecDuplicateItem else {
            NSLog("mahcode: keychain migration of %@ failed (%d); existing item kept", key, initialAdd)
            return
        }
        // Existing item occupies (service, key); stage a new item under a backup
        // account first so the secret stays in the keychain if re-adding fails.
        let backupKey = "\(key).__migrating__"
        let backupStatus = add(backupKey, data, false)
        guard backupStatus == errSecSuccess || backupStatus == errSecDuplicateItem else {
            NSLog("mahcode: keychain migration backup of %@ failed (%d); existing item kept", key, backupStatus)
            return
        }
        let deleted = SecItemDelete(baseQuery(key, false) as CFDictionary)
        guard deleted == errSecSuccess || deleted == errSecItemNotFound else {
            SecItemDelete(baseQuery(backupKey, false) as CFDictionary)
            return
        }
        let readd = add(key, data, false)
        if readd == errSecSuccess {
            SecItemDelete(baseQuery(backupKey, false) as CFDictionary)
            migrations += 1
            markMigrated(key)
        } else {
            NSLog("mahcode: keychain migration of %@ failed (%d); backup kept in %@", key, readd, backupKey)
        }
    }

    /// SecItemAdd with default access (no custom `kSecAttrAccess`): the
    /// creating app is the only trusted application.
    private func add(_ key: String, _ data: Data, _ useDP: Bool) -> OSStatus {
        var add = baseQuery(key, useDP)
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        add[kSecAttrLabel as String] = "mahcode (\(key))"
        return SecItemAdd(add as CFDictionary, nil)
    }

    /// SHA-256 of the leaf signing certificate plus the code directory hash
    /// (`cdhash`) of the running app. Ad-hoc builds have no certificate.
    static func signingFingerprint() -> String {
        var code: SecCode?
        var staticCode: SecStaticCode?
        var info: CFDictionary?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code,
              SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode,
              SecCodeCopySigningInformation(staticCode, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let dict = info as? [String: Any]
        else { return "unsigned" }
        var parts: [String] = []
        if let certs = dict[kSecCodeInfoCertificates as String] as? [SecCertificate], let leaf = certs.first {
            let der = SecCertificateCopyData(leaf) as Data
            parts.append("cert:" + SHA256.hash(data: der).map { String(format: "%02x", $0) }.joined())
        } else {
            parts.append("adhoc")
        }
        if let unique = dict[kSecCodeInfoUnique as String] as? Data {
            parts.append("cdhash:" + unique.map { String(format: "%02x", $0) }.joined())
        }
        return parts.joined(separator: ";")
    }

    // MARK: Plumbing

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
