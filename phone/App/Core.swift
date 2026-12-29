import Foundation
import Observation
#if os(iOS)
import os

private let startup = OSSignposter(subsystem: "app.nova.phone", category: "Startup")
#endif
#if canImport(Security)
import Security
#endif
import NovaCore

// The Rust worker serializes store access. The fixture never touches the user's keychain.
private final class Record {
    private let service: String?
    private var memory: Data?
    init(service: String?) { self.service = service }

    #if canImport(Security)
    private func item(_ service: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: service,
         kSecAttrAccount as String: "phone"]
    }

    #endif

    func read(_ buffer: UnsafeMutablePointer<UInt8>, capacity: Int) -> Int32 {
        #if os(iOS)
        let interval = startup.beginInterval("Read identity")
        defer { startup.endInterval("Read identity", interval) }
        #endif
        var data = memory
        if let service {
            #if canImport(Security)
            var query = item(service)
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
        guard let service else { memory = data; return true }
        #if canImport(Security)
        let item = item(service)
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
    init(service: String?, deliver: @escaping @MainActor @Sendable (DeskFrame?) -> Void) {
        record = Record(service: service)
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

@MainActor @Observable
final class Core {
    private(set) var previewing = true
    private var handle: Handle?
    private var recovering = false
    private var serial: UInt64 = 0
    @ObservationIgnored lazy var desk = PhoneDesk { [weak self] text in
        guard let self, let handle = self.handle, nova_press(handle.pointer, self.serial + 1, text) else { return nil }
        self.serial += 1
        return self.serial
    }

    #if os(iOS)
    @ObservationIgnored private var previewScheduled = false

    // Hold Rust's read-only projection until a real row has had a display
    // opportunity. Decoding a frame does not mean SwiftUI has drawn it.
    func savedRowAppeared() {
        guard previewing, !previewScheduled, let handle else { return }
        previewScheduled = true
        Startup.mark("SavedRowAppeared")
        #if NOVA_WALK && targetEnvironment(simulator)
        FrameProbe.visible()
        #endif
        DisplayAck.once(afterAppearance: true) { [weak handle] in
            Startup.mark("PreviewAcknowledged")
            if let handle { nova_drawn(handle.pointer) }
        }
    }
    #endif

    func start(relay: String?) throws {
        guard handle == nil else { return }
        var service: String? = relay == nil ? "app.nova.road" : nil
        #if os(iOS)
        var folder = relay == nil ? "Desk" : UUID().uuidString
        #if NOVA_WALK && targetEnvironment(simulator)
        // Only the cold-start walk reuses its own protected directory and isolated
        // simulator Keychain item. The profile name carries no identity material.
        if relay != nil, let name = ProcessInfo.processInfo.environment["NOVA_WALK_PROFILE"],
           let profile = UUID(uuidString: name) {
            folder = "Walk-" + profile.uuidString
            service = "app.nova.walk." + profile.uuidString
        }
        #endif
        let base = service == nil ? URL.temporaryDirectory : URL.applicationSupportDirectory
        var root = base.appending(path: folder, directoryHint: .isDirectory)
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
        let receiver = Receiver(service: service) { [weak self] frame in
            guard let self, let handle = self.handle else { return }
            do {
                guard let frame else { throw CocoaError(.coderReadCorrupt) }
                if self.recovering && frame.full != true { throw CocoaError(.coderReadCorrupt) }
                let starting = self.previewing
                try self.desk.apply(frame)
                self.previewing = frame.preview == true
                #if os(iOS)
                if starting {
                    let stage: StaticString = self.previewing ? "PreviewLoaded" : "FirstCoreResponse"
                    startup.emitEvent(stage)
                    #if NOVA_WALK && targetEnvironment(simulator)
                    FrameProbe.stage(stage)
                    #endif
                }
                #endif
                self.recovering = false
                #if os(iOS)
                if self.previewing { return }
                if frame.view.rows?.fresh.contains(where: { $0.live == true }) == true {
                    DisplayAck.once { [weak handle] in
                        if let handle { nova_drawn(handle.pointer) }
                    }
                } else {
                    nova_drawn(handle.pointer)
                }
                #else
                nova_drawn(handle.pointer)
                #endif
            } catch {
                // Never acknowledge a splice we could not apply. Request one clean
                // snapshot, with no replay of the action that produced the bad frame.
                if !self.recovering, nova_press(handle.pointer, self.serial + 1, #"{"action":"resync"}"#) {
                    self.serial += 1
                    self.recovering = true
                    return
                }
                self.previewing = false
                self.desk.note = "Couldn’t read the desk. Reopen Nova."
            }
        }
        handle = Handle(root, relay: relay, receiver: receiver)
        if handle == nil { throw CocoaError(.fileReadUnknown) }
    }
}
