import Foundation
import Security

struct WorkspaceDevice: Codable {
    let privateKey: String
    let publicKey: String

    enum CodingKeys: String, CodingKey {
        case privateKey = "private_key"
        case publicKey = "public_key"
    }

    var isValid: Bool {
        Self.isKey(privateKey, prefix: "privkey:") && Self.isKey(publicKey, prefix: "nodekey:")
    }

    private static func isKey(_ value: String, prefix: String) -> Bool {
        guard value.hasPrefix(prefix), value.utf8.count == prefix.utf8.count + 64 else { return false }
        return value.utf8.dropFirst(prefix.utf8.count).allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }
}

enum WorkspaceKey {
    private enum KeychainError: Error {
        case unavailable
    }

    static func device(create: () throws -> WorkspaceDevice) throws -> WorkspaceDevice {
        if let existing = try load("device") {
            return try decodeDevice(existing)
        }
        let device = try create()
        guard device.isValid else { throw KeychainError.unavailable }
        var item = query("device")
        item[kSecValueData as String] = try JSONEncoder().encode(device)
        switch SecItemAdd(item as CFDictionary, nil) {
        case errSecSuccess:
            return device
        case errSecDuplicateItem:
            if let existing = try load("device") {
                return try decodeDevice(existing)
            }
            throw KeychainError.unavailable
        default:
            throw KeychainError.unavailable
        }
    }

    private static func decodeDevice(_ data: Data) throws -> WorkspaceDevice {
        let device = try JSONDecoder().decode(WorkspaceDevice.self, from: data)
        guard device.isValid else { throw KeychainError.unavailable }
        return device
    }

    static func loadActivation() throws -> String? {
        try load("activation").flatMap { String(data: $0, encoding: .utf8) }
    }

    static func saveActivation(_ activation: String) -> Bool {
        let data = Data(activation.utf8)
        let query = query("activation")
        let changes = [kSecValueData as String: data]
        let status = SecItemUpdate(query as CFDictionary, changes as CFDictionary)
        if status == errSecItemNotFound {
            var item = query
            item[kSecValueData as String] = data
            return SecItemAdd(item as CFDictionary, nil) == errSecSuccess
        }
        return status == errSecSuccess
    }

    private static func load(_ account: String) throws -> Data? {
        var request = query(account)
        request[kSecReturnData as String] = true
        var result: CFTypeRef?
        switch SecItemCopyMatching(request as CFDictionary, &result) {
        case errSecSuccess:
            guard let data = result as? Data else { throw KeychainError.unavailable }
            return data
        case errSecItemNotFound:
            return nil
        default:
            throw KeychainError.unavailable
        }
    }

    private static func query(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Bundle.main.bundleIdentifier ?? "com.subtractos.workspace.tailcat.device",
            kSecAttrAccount as String: account,
            kSecAttrSynchronizable as String: false,
        ]
    }
}
