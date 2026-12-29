import Foundation
#if canImport(Security)
import Security
#endif
import NovaCore

// The Rust worker serializes store access. The fixture never touches the user's keychain.
private final class Record {
    let temporary: Bool
    private var memory: Data?
    init(temporary: Bool) { self.temporary = temporary }

    #if canImport(Security)
    private var item: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: "app.nova.road",
         kSecAttrAccount as String: "phone"]
    }

    #endif

    func read(_ buffer: UnsafeMutablePointer<UInt8>, capacity: Int) -> Int32 {
        var data = memory
        if !temporary {
            #if canImport(Security)
            var query = item
            query[kSecReturnData as String] = true
            var result: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &result)
            if status == errSecItemNotFound { return 0 }
            guard status == errSecSuccess, let value = result as? Data else { return -1 }
            data = value
            #else
            return -1
            #endif
        }
        guard let data else { return 0 }
        guard !data.isEmpty, data.count <= capacity else { return -1 }
        data.copyBytes(to: buffer, count: data.count)
        return Int32(data.count)
    }

    func replace(_ data: Data) -> Bool {
        if temporary { memory = data; return true }
        #if canImport(Security)
        let fields: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        ]
        let status = SecItemUpdate(item as CFDictionary, fields as CFDictionary)
        if status == errSecItemNotFound {
            return SecItemAdd(item.merging(fields) { _, new in new } as CFDictionary, nil) == errSecSuccess
        }
        return status == errSecSuccess
        #else
        return false
        #endif
    }
}

private final class Receiver {
    let record: Record
    let deliver: @MainActor @Sendable (DeskFrame?) -> Void
    init(temporary: Bool, deliver: @escaping @MainActor @Sendable (DeskFrame?) -> Void) {
        record = Record(temporary: temporary)
        self.deliver = deliver
    }

    static func from(_ pointer: UnsafeMutableRawPointer) -> Receiver {
        Unmanaged<Receiver>.fromOpaque(pointer).takeUnretainedValue()
    }
}

// Only the main actor presses and acknowledges frames. The worker holds a borrowed
// receiver until close returns, including any callbacks in flight at shutdown.
private final class Handle: @unchecked Sendable {
    let pointer: UnsafeMutableRawPointer
    let receiver: Receiver
    init?(_ root: URL, relay: String?, receiver: Receiver) {
        self.receiver = receiver
        let context = Unmanaged.passUnretained(receiver).toOpaque()
        guard let result = nova_open(root.path, relay, context, { context, text in
            guard let context, let text else { return }
            let deliver = Receiver.from(context).deliver
            let frame = try? JSONDecoder().decode(DeskFrame.self, from: Data(bytes: text, count: strlen(text)))
            DispatchQueue.main.async { deliver(frame) }
        }, { context, buffer, capacity in
            guard let context, let buffer else { return -1 }
            return Receiver.from(context).record.read(buffer, capacity: capacity)
        }, { context, bytes, count in
            guard let context, let bytes else { return false }
            return Receiver.from(context).record.replace(Data(bytes: bytes, count: count))
        }) else { return nil }
        pointer = result
    }
    deinit { nova_close(pointer) }
}

@MainActor
final class Core {
    private var handle: Handle?
    private var recovering = false
    private var serial: UInt64 = 0
    lazy var desk = PhoneDesk { [weak self] text in
        guard let self, let handle = self.handle, nova_press(handle.pointer, self.serial + 1, text) else { return nil }
        self.serial += 1
        return self.serial
    }

    func start(relay: String?) throws {
        guard handle == nil else { return }
        #if os(iOS)
        let base = relay == nil ? URL.applicationSupportDirectory : URL.temporaryDirectory
        var root = base.appending(path: relay == nil ? "Desk" : UUID().uuidString, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true,
                                               attributes: [.protectionKey: FileProtectionType.complete])
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try root.setResourceValues(values)
        #else
        // A host walk may only use a throwaway profile and an in-memory record.
        guard relay != nil else { throw CocoaError(.fileReadNoPermission) }
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false,
                                               attributes: [.posixPermissions: 0o700])
        #endif
        let receiver = Receiver(temporary: relay != nil) { [weak self] frame in
            guard let self, let handle = self.handle else { return }
            do {
                guard let frame else { throw CocoaError(.coderReadCorrupt) }
                if self.recovering && frame.full != true { throw CocoaError(.coderReadCorrupt) }
                try self.desk.apply(frame)
                self.recovering = false
                nova_drawn(handle.pointer)
            } catch {
                // Never acknowledge a splice we could not apply. Request one clean
                // snapshot, with no replay of the action that produced the bad frame.
                if !self.recovering, nova_press(handle.pointer, self.serial + 1, #"{"action":"resync"}"#) {
                    self.serial += 1
                    self.recovering = true
                    return
                }
                self.desk.note = "Couldn’t read the desk. Reopen Nova."
            }
        }
        handle = Handle(root, relay: relay, receiver: receiver)
        if handle == nil { throw CocoaError(.fileReadUnknown) }
    }
}
