// @exact/device-key on Apple: one P-256 signing key per account, made in the
// Secure Enclave, whose private part never leaves it. The key is kept as the
// Enclave's opaque `dataRepresentation` in the Keychain (this device only,
// after first unlock, never synced or backed up), so a restore to another
// device brings no key and the server's binding fails closed.
//
// - `deviceKey` answers the public key as a JWK (RFC 7517: `kty` EC, `crv`
//   P-256, base64url `x`, `y`), making the key on first use, and the device's
//   clock (`now`, epoch milliseconds): a data module reads no clock, and a
//   proof of possession needs one (DPoP's `iat`).
// - `deviceSign` signs the UTF-8 bytes of `data` with ES256 and answers the
//   signature raw (`r || s`, 64 bytes, base64url), as a JWS wants it.
// - `forgetDeviceKey` deletes it (sign-out, re-enrollment).
// - Where there is no Enclave (a simulator, a Mac without one) the key is a
//   software key in the same Keychain item and `enclave` answers false: the
//   server decides, by the attestation it requires, whether that is enough.
// - Under the agent the key is a software key held in memory for the session.
import CryptoKit
import ExactPackage
import Foundation
import Security

public final class DeviceKeyModule: ExactPackage {
    let context: ExactPackageContext
    private var agentKeys: [String: P256.Signing.PrivateKey] = [:]

    public init(context: ExactPackageContext) { self.context = context }

    public func later(_ name: String, _ args: [String: Any], preferred: Any?, reply: @escaping ([String: Any]) -> Void) {
        let account = args["account"] as? String ?? ""
        do {
            switch name {
            case "deviceKey":
                let key = try signer(account)
                reply(Self.jwk(key.publicKey, enclave: key.enclave))
            case "deviceSign":
                guard let data = args["data"] as? String else { return reply(["error": "TypeError", "message": "data is a string"]) }
                let key = try signer(account)
                reply(["signature": Self.base64url(try key.sign(Data(data.utf8)))])
            case "forgetDeviceKey":
                if context.agent { agentKeys[account] = nil } else { Keychain.delete(account) }
                reply([:])
            default: reply(["error": "NotSupportedError"])
            }
        } catch {
            reply(["error": "OperationError", "message": error.localizedDescription])
        }
    }

    public func call(_ name: String, _ args: [String: Any]) throws -> [String: Any] { ["error": "NotSupportedError"] }

    struct Signer {
        let publicKey: P256.Signing.PublicKey
        let enclave: Bool
        let sign: (Data) throws -> Data
    }

    private func signer(_ account: String) throws -> Signer {
        if context.agent {
            let key = agentKeys[account] ?? P256.Signing.PrivateKey()
            agentKeys[account] = key
            return Signer(publicKey: key.publicKey, enclave: false) { try key.signature(for: $0).rawRepresentation }
        }
        if let stored = Keychain.read(account) {
            if stored.enclave, let key = try? SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: stored.data) {
                return Signer(publicKey: key.publicKey, enclave: true) { try key.signature(for: $0).rawRepresentation }
            }
            if !stored.enclave, let key = try? P256.Signing.PrivateKey(rawRepresentation: stored.data) {
                return Signer(publicKey: key.publicKey, enclave: false) { try key.signature(for: $0).rawRepresentation }
            }
            // The Enclave no longer opens it (a restore, a reset): a new key.
            Keychain.delete(account)
        }
        if SecureEnclave.isAvailable {
            let key = try SecureEnclave.P256.Signing.PrivateKey()
            try Keychain.write(account, Keychain.Stored(data: key.dataRepresentation, enclave: true))
            context.log("device-key: a new Secure Enclave key")
            return Signer(publicKey: key.publicKey, enclave: true) { try key.signature(for: $0).rawRepresentation }
        }
        let key = P256.Signing.PrivateKey()
        try Keychain.write(account, Keychain.Stored(data: key.rawRepresentation, enclave: false))
        context.log("device-key: no Secure Enclave, a software key")
        return Signer(publicKey: key.publicKey, enclave: false) { try key.signature(for: $0).rawRepresentation }
    }

    static func jwk(_ key: P256.Signing.PublicKey, enclave: Bool) -> [String: Any] {
        // x963: 0x04 || x (32) || y (32)
        let point = key.x963Representation
        return ["kty": "EC", "crv": "P-256", "x": base64url(point.subdata(in: 1..<33)), "y": base64url(point.subdata(in: 33..<65)), "enclave": enclave,
                "now": (Date().timeIntervalSince1970 * 1000).rounded()]
    }

    static func base64url(_ data: Data) -> String {
        data.base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}

/// The key's Keychain item: a generic password per account, this device only.
enum Keychain {
    struct Stored { let data: Data; let enclave: Bool }
    static let service = "exact.device-key"

    static func query(_ account: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account,
         kSecUseDataProtectionKeychain as String: true]
    }

    static func read(_ account: String) -> Stored? {
        var q = query(account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data, let tag = data.first else { return nil }
        return Stored(data: data.dropFirst(), enclave: tag == 1)
    }

    static func write(_ account: String, _ stored: Stored) throws {
        delete(account)
        var q = query(account)
        q[kSecValueData as String] = Data([stored.enclave ? 1 : 0]) + stored.data
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        q[kSecAttrSynchronizable as String] = false
        let status = SecItemAdd(q as CFDictionary, nil)
        guard status == errSecSuccess else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
    }

    static func delete(_ account: String) {
        SecItemDelete(query(account) as CFDictionary)
    }
}
